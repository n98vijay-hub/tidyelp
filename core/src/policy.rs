//! The one place that decides whether Pip may do a job on its own.
//!
//! `decide` is pure: callers gather the facts, this checks them in a fixed
//! order, and the answer is Do, Ask, or Hold with a reason the user can read.
//! Only a standing yes the user gave can lead to Do, and only for jobs whose
//! ceiling allows it.

use crate::db::Db;
use crate::jobs::{Job, Tier};
use serde::{Deserialize, Serialize};

/// The user's chosen autonomy level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// Pip asks before everything.
    HandsOn,
    /// Pip does the jobs the user switched on, one by one.
    #[default]
    Helper,
    /// As Helper, and Pip offers to take on jobs sooner.
    Autopilot,
}

impl Level {
    pub fn as_str(self) -> &'static str {
        match self {
            Level::HandsOn => "hands_on",
            Level::Helper => "helper",
            Level::Autopilot => "autopilot",
        }
    }

    pub fn parse(s: &str) -> Option<Level> {
        [Level::HandsOn, Level::Helper, Level::Autopilot].into_iter().find(|l| l.as_str() == s)
    }
}

pub const LEVEL_PREF: &str = "autonomy.level";
/// "1" = paused until turned back on; "until:<seconds>" = paused until then.
pub const PAUSE_PREF: &str = "autopilot.paused";
/// Most changes Pip makes on its own in any 24 hours.
pub const DAILY_LIMIT: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Pause {
    Running,
    Until { at: i64 },
    UntilResumed,
}

pub fn level(db: &Db) -> Level {
    db.pref(LEVEL_PREF).ok().flatten().and_then(|s| Level::parse(&s)).unwrap_or_default()
}

pub fn set_level(db: &Db, level: Level) -> Result<(), String> {
    db.set_pref(LEVEL_PREF, Some(level.as_str())).map_err(|e| e.to_string())
}

pub fn pause_from(value: Option<&str>, now: i64) -> Pause {
    match value {
        Some("1") => Pause::UntilResumed,
        Some(v) => match v.strip_prefix("until:").and_then(|t| t.parse::<i64>().ok()) {
            Some(at) if at > now => Pause::Until { at },
            _ => Pause::Running,
        },
        None => Pause::Running,
    }
}

pub fn pause(db: &Db, now: i64) -> Pause {
    pause_from(db.pref(PAUSE_PREF).ok().flatten().as_deref(), now)
}

pub fn set_pause(db: &Db, p: Pause) -> Result<(), String> {
    let value = match p {
        Pause::Running => None,
        Pause::UntilResumed => Some("1".to_string()),
        Pause::Until { at } => Some(format!("until:{at}")),
    };
    db.set_pref(PAUSE_PREF, value.as_deref()).map_err(|e| e.to_string())
}

/// What `decide` needs to know about one proposed job.
#[derive(Debug, Clone, Copy)]
pub struct Facts {
    pub level: Level,
    pub paused: bool,
    /// The user said "do this automatically" for this exact kind of job.
    pub standing_yes: bool,
    /// Automatic changes still allowed in the last 24 hours.
    pub left_today: usize,
    pub private: bool,
    /// Download Guardian warning signs.
    pub flagged: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    Private,
    WarningSigns,
    /// The job's ceiling says always ask.
    AlwaysAsks,
    /// The user hasn't given a standing yes for this.
    NoStandingYes,
    HandsOn,
    Paused,
    DailyLimit,
}

impl Reason {
    pub fn words(self) -> &'static str {
        match self {
            Reason::Private => "Pip never moves private documents on its own",
            Reason::WarningSigns => "it has a warning sign (a program, script or disguised file)",
            Reason::AlwaysAsks => "Pip always asks before this",
            Reason::NoStandingYes => "you haven't asked Pip to do this on its own",
            Reason::HandsOn => "you chose Hands-on, so Pip asks first",
            Reason::Paused => "Pip is paused",
            Reason::DailyLimit => "Pip reached today's limit of automatic changes",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "decision", content = "reason", rename_all = "snake_case")]
pub enum Decision {
    /// Pip may do it now, on its own.
    Do,
    /// Pip may prepare it and ask the user.
    Ask(Reason),
    /// Pip must leave it alone.
    Hold(Reason),
}

/// Decides, in a fixed order: hard nevers, the job's ceiling, the user's yes,
/// their level, pause, and the daily limit.
pub fn decide(job: Job, f: Facts) -> Decision {
    if f.private && job != Job::MovePrivate {
        return Decision::Hold(Reason::Private);
    }
    if f.flagged {
        return Decision::Hold(Reason::WarningSigns);
    }
    if job.ceiling() >= Tier::PrepareAndAsk {
        return Decision::Ask(Reason::AlwaysAsks);
    }
    if !f.standing_yes {
        return Decision::Ask(Reason::NoStandingYes);
    }
    if f.level == Level::HandsOn {
        return Decision::Ask(Reason::HandsOn);
    }
    if f.paused {
        return Decision::Hold(Reason::Paused);
    }
    if f.left_today == 0 {
        return Decision::Hold(Reason::DailyLimit);
    }
    Decision::Do
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs::ALL;

    fn yes() -> Facts {
        Facts { level: Level::Helper, paused: false, standing_yes: true, left_today: 10, private: false, flagged: false }
    }

    #[test]
    fn only_a_standing_yes_on_an_allowed_job_runs_alone() {
        assert_eq!(decide(Job::FileByRule, yes()), Decision::Do);
        assert_eq!(decide(Job::FileByRule, Facts { standing_yes: false, ..yes() }), Decision::Ask(Reason::NoStandingYes));
        assert_eq!(decide(Job::TrashDuplicates, yes()), Decision::Ask(Reason::AlwaysAsks));
        assert_eq!(decide(Job::EmptyTrash, yes()), Decision::Ask(Reason::AlwaysAsks));
    }

    #[test]
    fn no_facts_let_a_job_above_its_ceiling_run_alone() {
        for job in ALL {
            for level in [Level::HandsOn, Level::Helper, Level::Autopilot] {
                let d = decide(job, Facts { level, ..yes() });
                if job.ceiling() >= Tier::PrepareAndAsk {
                    assert_ne!(d, Decision::Do, "{job:?} at {level:?}");
                }
            }
        }
    }

    #[test]
    fn hard_nevers_come_first() {
        assert_eq!(decide(Job::FileByRule, Facts { private: true, ..yes() }), Decision::Hold(Reason::Private));
        assert_eq!(decide(Job::FileByRule, Facts { flagged: true, ..yes() }), Decision::Hold(Reason::WarningSigns));
        assert_eq!(decide(Job::MovePrivate, Facts { private: true, ..yes() }), Decision::Ask(Reason::AlwaysAsks));
    }

    #[test]
    fn level_pause_and_limit() {
        assert_eq!(decide(Job::FileByRule, Facts { level: Level::HandsOn, ..yes() }), Decision::Ask(Reason::HandsOn));
        assert_eq!(decide(Job::FileByRule, Facts { paused: true, ..yes() }), Decision::Hold(Reason::Paused));
        assert_eq!(decide(Job::FileByRule, Facts { left_today: 0, ..yes() }), Decision::Hold(Reason::DailyLimit));
        assert_eq!(decide(Job::FileByRule, Facts { level: Level::Autopilot, ..yes() }), Decision::Do);
    }

    #[test]
    fn pause_values() {
        assert_eq!(pause_from(None, 100), Pause::Running);
        assert_eq!(pause_from(Some("1"), 100), Pause::UntilResumed);
        assert_eq!(pause_from(Some("until:200"), 100), Pause::Until { at: 200 });
        assert_eq!(pause_from(Some("until:50"), 100), Pause::Running, "a pause that ran out");
        assert_eq!(pause_from(Some("junk"), 100), Pause::Running);
    }

    #[test]
    fn level_and_pause_are_stored() {
        let db = Db::in_memory().unwrap();
        assert_eq!(level(&db), Level::Helper, "Helper by default");
        set_level(&db, Level::HandsOn).unwrap();
        assert_eq!(level(&db), Level::HandsOn);
        set_pause(&db, Pause::Until { at: 500 }).unwrap();
        assert_eq!(pause(&db, 100), Pause::Until { at: 500 });
        assert_eq!(pause(&db, 600), Pause::Running);
        set_pause(&db, Pause::Running).unwrap();
        assert_eq!(pause(&db, 100), Pause::Running);
    }
}
