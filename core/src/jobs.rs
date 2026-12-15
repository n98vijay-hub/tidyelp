//! The fixed list of jobs Pip can do, each with the most it may ever do alone.
//!
//! Adding a job is a code change with tests. Nothing at run time (not the
//! interface, not the AI) can add a job or raise a job above its ceiling.

use serde::Serialize;

/// How much Pip may do alone. Lower is more independent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    /// Only reads and measures.
    Watch,
    /// May act alone with a standing yes, logs it, can be undone.
    DoAndTell,
    /// Builds an exact list and waits for one tap.
    PrepareAndAsk,
    /// Asks every time, item by item.
    NeverAlone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Job {
    /// File a new download into Documents by a rule the user set to automatic.
    FileByRule,
    /// Move installers the user is done with to the Trash.
    TrashOldInstallers,
    /// Move extra copies of the same file to the Trash, keeping one.
    TrashDuplicates,
    /// Move old temporary files to the Trash.
    ClearOldTemp,
    /// Empty the Trash: can't be undone.
    EmptyTrash,
    /// Stop an app opening at login.
    DisableStartupItem,
    /// Move a document that looks private.
    MovePrivate,
}

pub const ALL: [Job; 7] = [
    Job::FileByRule,
    Job::TrashOldInstallers,
    Job::TrashDuplicates,
    Job::ClearOldTemp,
    Job::EmptyTrash,
    Job::DisableStartupItem,
    Job::MovePrivate,
];

impl Job {
    /// The name used in the activity log and settings.
    pub fn name(self) -> &'static str {
        match self {
            Job::FileByRule => "file-by-rule",
            Job::TrashOldInstallers => "trash-old-installers",
            Job::TrashDuplicates => "trash-duplicates",
            Job::ClearOldTemp => "clear-temp",
            Job::EmptyTrash => "empty-trash",
            Job::DisableStartupItem => "disable-startup-item",
            Job::MovePrivate => "move-private",
        }
    }

    pub fn parse(s: &str) -> Option<Job> {
        ALL.into_iter().find(|j| j.name() == s)
    }

    /// The most Pip may ever do alone for this job.
    pub fn ceiling(self) -> Tier {
        match self {
            Job::FileByRule | Job::TrashOldInstallers => Tier::DoAndTell,
            Job::TrashDuplicates | Job::ClearOldTemp => Tier::PrepareAndAsk,
            Job::EmptyTrash | Job::DisableStartupItem | Job::MovePrivate => Tier::NeverAlone,
        }
    }

    /// True if the job's changes can be fully put back from Tidyelp.
    pub fn undoable(self) -> bool {
        !matches!(self, Job::EmptyTrash)
    }

    pub fn describe(self) -> &'static str {
        match self {
            Job::FileByRule => "File new downloads into Documents by your rules",
            Job::TrashOldInstallers => "Move installers you're done with to the Trash",
            Job::TrashDuplicates => "Move extra copies of the same file to the Trash",
            Job::ClearOldTemp => "Move old temporary files to the Trash",
            Job::EmptyTrash => "Empty the Trash",
            Job::DisableStartupItem => "Stop an app opening when you log in",
            Job::MovePrivate => "Move a private document",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for j in ALL {
            assert_eq!(Job::parse(j.name()), Some(j));
        }
        assert_eq!(Job::parse("rm -rf"), None);
    }

    #[test]
    fn nothing_irreversible_can_run_alone() {
        for j in ALL {
            if !j.undoable() {
                assert_eq!(j.ceiling(), Tier::NeverAlone, "{j:?}");
            }
        }
        assert_eq!(Job::MovePrivate.ceiling(), Tier::NeverAlone);
        assert_eq!(Job::EmptyTrash.ceiling(), Tier::NeverAlone);
    }
}
