//! Filing rules the user can see and edit, such as "files ending in .stl go
//! to Documents/3D prints". Pip can suggest a rule after the user picks the
//! same folder for a type of file a few times, but a rule only exists if the
//! user accepts it, and every rule is listed where the user can change or
//! delete it. Nothing is learned silently.

use serde::{Deserialize, Serialize};

/// After this many filings of one file type into the same folder (that Pip
/// didn't suggest), Pip offers to make a rule.
pub const LEARN_AFTER: usize = 2;
const MAX_VALUE_CHARS: usize = 40;
const MAX_FOLDER_DEPTH: usize = 4;
const MAX_FOLDER_PART_CHARS: usize = 60;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Match {
    /// The file type, without the dot: "stl".
    Extension,
    /// Part of the file name, any case: "invoice".
    NameContains,
}

impl Match {
    pub fn as_str(self) -> &'static str {
        match self {
            Match::Extension => "extension",
            Match::NameContains => "name_contains",
        }
    }

    pub fn parse(s: &str) -> Option<Match> {
        match s {
            "extension" => Some(Match::Extension),
            "name_contains" => Some(Match::NameContains),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Rule {
    pub id: i64,
    pub kind: Match,
    pub value: String,
    /// Folder inside Documents, "/"-separated: "Hobbies/3D prints".
    pub folder: String,
    pub created_at: i64,
    /// The user let this rule file matching downloads on its own (Autopilot).
    pub auto: bool,
}

/// A rule Pip offers to make. Accepting stores it; declining stops the offer.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Proposal {
    pub kind: Match,
    pub value: String,
    pub folder: String,
    pub times: usize,
}

/// One time the user filed a file: its type, the folder Pip suggested and the folder used.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub ext: String,
    pub suggested: String,
    pub chosen: String,
}

pub fn ext_of(name: &str) -> String {
    std::path::Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// Cleans what the user typed for a rule. Extensions lose a leading dot and
/// must be letters and digits. Returns None if it can't be used.
pub fn clean_value(kind: Match, value: &str) -> Option<String> {
    let v = value.trim();
    let v = match kind {
        Match::Extension => v.trim_start_matches('.').to_ascii_lowercase(),
        Match::NameContains => v.to_lowercase(),
    };
    let ok = match kind {
        Match::Extension => !v.is_empty() && v.len() <= 10 && v.chars().all(|c| c.is_ascii_alphanumeric()),
        Match::NameContains => {
            v.chars().count() >= 2 && v.chars().count() <= MAX_VALUE_CHARS && !v.chars().any(char::is_control)
        }
    };
    ok.then_some(v)
}

/// Cleans a folder inside Documents: "/"-separated, no "..", no empty parts,
/// at most four levels. Returns None if it could point outside Documents.
pub fn clean_folder(folder: &str) -> Option<String> {
    let parts: Vec<&str> = folder.trim().trim_matches('/').split('/').map(str::trim).collect();
    let ok = !parts.is_empty()
        && parts.len() <= MAX_FOLDER_DEPTH
        && parts.iter().all(|p| {
            crate::safefs::safe_file_name(p)
                && !p.contains(['\\', ':', '*', '?', '"', '<', '>', '|'])
                && !p.chars().any(char::is_control)
                && p.chars().count() <= MAX_FOLDER_PART_CHARS
                && !p.starts_with('.')
                && !p.ends_with('.')
        });
    ok.then(|| parts.join("/"))
}

/// The first rule that matches a file name. Extension rules are checked first,
/// then name rules, each in the order they were made.
pub fn matching<'a>(rules: &'a [Rule], file_name: &str) -> Option<&'a Rule> {
    let ext = ext_of(file_name);
    let lower = file_name.to_lowercase();
    rules
        .iter()
        .find(|r| r.kind == Match::Extension && r.value == ext)
        .or_else(|| {
            rules
                .iter()
                .find(|r| r.kind == Match::NameContains && lower.contains(&r.value))
        })
}

/// Looks at recent filings (newest first) for a file type the user keeps
/// putting in the same folder, different from what Pip suggested. Skips types
/// that already have a rule and offers the user declined.
pub fn propose(recent: &[Choice], rules: &[Rule], declined: &[(Match, String, String)]) -> Option<Proposal> {
    let mut seen = std::collections::HashSet::new();
    for c in recent {
        if c.ext.is_empty() || !seen.insert(c.ext.clone()) {
            continue;
        }
        let same: Vec<&Choice> = recent.iter().filter(|x| x.ext == c.ext).take(LEARN_AFTER).collect();
        let consistent =
            same.len() == LEARN_AFTER && same.iter().all(|x| x.chosen == c.chosen && x.chosen != x.suggested);
        let has_rule = rules.iter().any(|r| r.kind == Match::Extension && r.value == c.ext);
        let was_declined = declined
            .iter()
            .any(|(k, v, f)| *k == Match::Extension && *v == c.ext && *f == c.chosen);
        if consistent && !has_rule && !was_declined {
            return Some(Proposal {
                kind: Match::Extension,
                value: c.ext.clone(),
                folder: c.chosen.clone(),
                times: LEARN_AFTER,
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(kind: Match, value: &str, folder: &str) -> Rule {
        Rule {
            id: 1,
            kind,
            value: value.into(),
            folder: folder.into(),
            created_at: 0,
            auto: false,
        }
    }

    fn choice(ext: &str, suggested: &str, chosen: &str) -> Choice {
        Choice {
            ext: ext.into(),
            suggested: suggested.into(),
            chosen: chosen.into(),
        }
    }

    #[test]
    fn cleans_values_and_folders() {
        assert_eq!(clean_value(Match::Extension, " .STL "), Some("stl".into()));
        assert_eq!(clean_value(Match::Extension, "tar.gz"), None);
        assert_eq!(clean_value(Match::NameContains, "Invoice"), Some("invoice".into()));
        assert_eq!(clean_value(Match::NameContains, "a"), None);
        assert_eq!(clean_folder("/Hobbies/ 3D prints /"), Some("Hobbies/3D prints".into()));
        assert_eq!(clean_folder("../Desktop"), None);
        assert_eq!(clean_folder("a/../../b"), None);
        assert_eq!(clean_folder("a//b"), None);
        assert_eq!(clean_folder(".ssh"), None);
        assert_eq!(clean_folder("C:\\Windows"), None);
        assert_eq!(clean_folder("a/b/c/d/e"), None);
        assert_eq!(clean_folder(""), None);
    }

    #[test]
    fn extension_rules_win_over_name_rules() {
        let rules = vec![
            rule(Match::NameContains, "bill", "Bills"),
            rule(Match::Extension, "stl", "3D"),
        ];
        assert_eq!(matching(&rules, "phone bill.STL").unwrap().folder, "3D");
        assert_eq!(matching(&rules, "Water Bill.pdf").unwrap().folder, "Bills");
        assert!(matching(&rules, "photo.jpg").is_none());
    }

    #[test]
    fn proposes_after_repeated_choices() {
        let one = vec![choice("stl", "Other", "Hobbies/3D")];
        assert_eq!(propose(&one, &[], &[]), None);
        let two = vec![
            choice("stl", "Other", "Hobbies/3D"),
            choice("stl", "Other", "Hobbies/3D"),
        ];
        let p = propose(&two, &[], &[]).unwrap();
        assert_eq!((p.value.as_str(), p.folder.as_str()), ("stl", "Hobbies/3D"));
    }

    #[test]
    fn no_proposal_when_mixed_already_a_rule_or_declined() {
        let mixed = vec![choice("stl", "Other", "Hobbies/3D"), choice("stl", "Other", "Work")];
        assert_eq!(propose(&mixed, &[], &[]), None);
        let agreed = vec![
            choice("pdf", "Documents", "Documents"),
            choice("pdf", "Documents", "Documents"),
        ];
        assert_eq!(propose(&agreed, &[], &[]), None, "the user just accepted Pip's folder");
        let two = vec![choice("stl", "Other", "3D"), choice("stl", "Other", "3D")];
        assert_eq!(propose(&two, &[rule(Match::Extension, "stl", "X")], &[]), None);
        assert_eq!(
            propose(&two, &[], &[(Match::Extension, "stl".into(), "3D".into())]),
            None
        );
    }

    #[test]
    fn newest_choices_count() {
        // Older choices pointed elsewhere; the two newest agree.
        let recent = vec![
            choice("stl", "Other", "3D"),
            choice("stl", "Other", "3D"),
            choice("stl", "Other", "Old"),
        ];
        assert_eq!(propose(&recent, &[], &[]).unwrap().folder, "3D");
    }
}
