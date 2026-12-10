//! Pip's morning update: a short summary sent as a desktop notification.

use crate::problems::Problem;
use crate::system::Status;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Digest {
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Settings {
    pub enabled: bool,
    /// Local time as "HH:MM", 24-hour.
    pub time: String,
    /// The local date ("YYYY-MM-DD") of the last update sent, so it goes once a day.
    #[serde(default)]
    pub last_sent: Option<String>,
    /// What the user likes to be called, as Pip learned it.
    #[serde(default)]
    pub name: Option<String>,
    /// Tell the user about new downloads. Nothing is moved either way.
    #[serde(default = "yes")]
    pub watch_downloads: bool,
    /// No notifications between these times, except the morning update the user scheduled.
    #[serde(default = "yes")]
    pub quiet_enabled: bool,
    #[serde(default = "quiet_start")]
    pub quiet_start: String,
    #[serde(default = "quiet_end")]
    pub quiet_end: String,
}

fn yes() -> bool {
    true
}
fn quiet_start() -> String {
    "22:00".into()
}
fn quiet_end() -> String {
    "08:00".into()
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            enabled: true,
            time: "08:00".into(),
            last_sent: None,
            name: None,
            watch_downloads: true,
            quiet_enabled: true,
            quiet_start: quiet_start(),
            quiet_end: quiet_end(),
        }
    }
}

/// True during quiet hours. The range can cross midnight ("22:00" to "08:00").
/// Equal start and end means no quiet hours.
pub fn quiet_now(settings: &Settings, now_minutes: u32) -> bool {
    let (Some(start), Some(end)) = (parse_time(&settings.quiet_start), parse_time(&settings.quiet_end)) else {
        return false;
    };
    settings.quiet_enabled
        && if start <= end { (start..end).contains(&now_minutes) } else { now_minutes >= start || now_minutes < end }
}

/// Parses "HH:MM" into minutes after midnight.
pub fn parse_time(s: &str) -> Option<u32> {
    let (h, m) = s.trim().split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// True when the update should go out now: enabled, the time has passed today,
/// and none was sent today. If the computer was off at 8:00, it goes when it wakes.
pub fn due(settings: &Settings, today: &str, now_minutes: u32) -> bool {
    let Some(at) = parse_time(&settings.time) else { return false };
    settings.enabled && now_minutes >= at && settings.last_sent.as_deref() != Some(today)
}

/// Minutes to wait after a failed attempt before trying again.
pub const RETRY_AFTER_MINUTES: u32 = 30;

/// The last failed attempt: the local date and minutes after midnight.
pub type Failure = (String, u32);

/// True if enough time has passed since a failed attempt today. A failure on
/// an earlier day doesn't block today's update.
pub fn may_retry(last_failure: Option<&Failure>, today: &str, now_minutes: u32) -> bool {
    match last_failure {
        Some((day, at)) if day == today => now_minutes >= at + RETRY_AFTER_MINUTES,
        _ => true,
    }
}

pub fn compose(name: Option<&str>, status: &Status, problems: &[Problem], files_waiting: usize) -> Digest {
    let hello = match name {
        Some(n) if !n.is_empty() => format!("Good morning, {n}!"),
        _ => "Good morning!".to_string(),
    };
    let mut lines = Vec::new();
    if files_waiting > 0 {
        lines.push(format!("{files_waiting} new file{} in Downloads to sort.", plural(files_waiting)));
    }
    if let Some(d) = status.disks.iter().min_by(|a, b| (a.free_gb / a.total_gb).total_cmp(&(b.free_gb / b.total_gb))) {
        lines.push(format!("{} GB free on {}.", d.free_gb, if d.name.is_empty() { &d.mount } else { &d.name }));
    }
    match problems.len() {
        0 => lines.push("No problems found.".into()),
        n => lines.push(format!("{n} thing{} to look at: {}.", plural(n), problems[0].title.to_lowercase())),
    }
    Digest { title: format!("{hello} Health score {}", status.health_score), body: lines.join(" ") }
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_hours_cross_midnight() {
        let s = Settings::default();
        assert!(quiet_now(&s, 23 * 60));
        assert!(quiet_now(&s, 2 * 60));
        assert!(!quiet_now(&s, 8 * 60));
        assert!(!quiet_now(&s, 12 * 60));
        let day = Settings { quiet_start: "13:00".into(), quiet_end: "14:00".into(), ..Settings::default() };
        assert!(quiet_now(&day, 13 * 60 + 30));
        assert!(!quiet_now(&day, 14 * 60));
        assert!(!quiet_now(&Settings { quiet_enabled: false, ..Settings::default() }, 23 * 60));
    }

    #[test]
    fn old_settings_files_get_the_new_defaults() {
        let s: Settings = serde_json::from_str(r#"{"enabled":true,"time":"07:30"}"#).unwrap();
        assert!(s.watch_downloads && s.quiet_enabled);
        assert_eq!((s.quiet_start.as_str(), s.quiet_end.as_str()), ("22:00", "08:00"));
    }
    use crate::system::DiskInfo;

    fn status() -> Status {
        Status {
            disks: vec![
                DiskInfo { name: "Main".into(), mount: "/".into(), total_gb: 500.0, free_gb: 40.0 },
                DiskInfo { name: "Backup".into(), mount: "/b".into(), total_gb: 1000.0, free_gb: 900.0 },
            ],
            memory_used_pct: 50.0,
            cpu_used_pct: 5.0,
            top_apps: vec![],
            health_score: 88,
        }
    }

    #[test]
    fn parses_times() {
        assert_eq!(parse_time("08:00"), Some(480));
        assert_eq!(parse_time("23:59"), Some(1439));
        assert_eq!(parse_time("24:00"), None);
        assert_eq!(parse_time("8"), None);
    }

    #[test]
    fn sends_once_a_day_after_the_time() {
        let mut s = Settings::default();
        assert!(!due(&s, "2026-12-10", 479));
        assert!(due(&s, "2026-12-10", 480));
        assert!(due(&s, "2026-12-10", 900)); // computer was asleep at 8:00
        s.last_sent = Some("2026-12-10".into());
        assert!(!due(&s, "2026-12-10", 900));
        assert!(due(&s, "2026-12-11", 481));
        s.enabled = false;
        assert!(!due(&s, "2026-12-11", 481));
    }

    #[test]
    fn waits_after_a_failure() {
        let fail: Failure = ("2026-12-10".into(), 480);
        assert!(may_retry(None, "2026-12-10", 481));
        assert!(!may_retry(Some(&fail), "2026-12-10", 481));
        assert!(!may_retry(Some(&fail), "2026-12-10", 509));
        assert!(may_retry(Some(&fail), "2026-12-10", 510));
        assert!(may_retry(Some(&fail), "2026-12-11", 481));
    }

    #[test]
    fn composes_a_short_update() {
        let p = vec![Problem { id: "x".into(), title: "Memory is nearly full".into(), why: String::new(), fix: None }];
        let d = compose(Some("Vijay"), &status(), &p, 3);
        assert_eq!(d.title, "Good morning, Vijay! Health score 88");
        assert_eq!(d.body, "3 new files in Downloads to sort. 40 GB free on Main. 1 thing to look at: memory is nearly full.");
        let quiet = compose(None, &status(), &[], 0);
        assert_eq!(quiet.body, "40 GB free on Main. No problems found.");
    }
}
