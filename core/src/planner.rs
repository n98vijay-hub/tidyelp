//! Action Planner: Pip proposes a plan for filing the files in Downloads, the
//! user previews every step, and only the steps they keep are carried out.
//!
//! The plan is typed data, never commands. The only step is "file this scanned
//! item into this folder inside Documents". The AI sees a short list of the
//! files (ID, name, type, Pip's category and suggested folder). It never sees
//! file contents, and private files are left out of the list completely: they
//! always go to the private folder by Pip's own rules.
//!
//! Every step the AI returns is checked here: the ID must be one it was shown,
//! each file appears once, and the folder must be a plain folder inside
//! Documents. Anything else is dropped and listed, so nothing is hidden.

use crate::rules;
use serde::{Deserialize, Serialize};
use std::time::Duration;

pub const MAX_STEPS: usize = 100;
const MAX_GOAL_CHARS: usize = 300;
const MAX_WHY_CHARS: usize = 120;
const MAX_SUMMARY_CHARS: usize = 200;

/// What the planner may know about one file.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PlanInput {
    pub id: i64,
    pub file_name: String,
    /// File type without the dot.
    #[serde(rename = "type")]
    pub kind: String,
    pub category: String,
    /// Pip's own suggestion, a folder inside Documents.
    pub suggested: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PlanStep {
    pub item_id: i64,
    pub file_name: String,
    /// Folder inside Documents (or the private folder), "/"-separated.
    pub folder: String,
    pub why: String,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// The local AI model on this computer.
    LocalAi,
    /// Pip's built-in suggestions and the user's rules.
    Rules,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Plan {
    pub source: Source,
    pub summary: String,
    pub steps: Vec<PlanStep>,
    /// Steps the AI proposed that Pip refused, with the reason.
    pub dropped: Vec<String>,
}

/// The shape the AI must answer in.
#[derive(Debug, Deserialize)]
pub struct RawPlan {
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub steps: Vec<RawStep>,
}

#[derive(Debug, Deserialize)]
pub struct RawStep {
    pub id: i64,
    pub folder: String,
    #[serde(default)]
    pub why: String,
}

fn one_line(s: &str, max: usize) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(max)
        .collect()
}

/// A plan straight from Pip's suggestions, for when no AI is available or the user wants it.
pub fn from_rules(items: &[PlanInput]) -> Plan {
    Plan {
        source: Source::Rules,
        summary: format!(
            "File {} item{} where Pip suggests.",
            items.len(),
            if items.len() == 1 { "" } else { "s" }
        ),
        steps: items
            .iter()
            .take(MAX_STEPS)
            .map(|i| PlanStep {
                item_id: i.id,
                file_name: i.file_name.clone(),
                folder: i.suggested.clone(),
                why: "Pip's suggestion".into(),
            })
            .collect(),
        dropped: Vec::new(),
    }
}

/// Checks every step against what the AI was shown. Returns the steps that
/// pass and a plain-language note for each one that didn't.
pub fn validate(raw: RawPlan, items: &[PlanInput]) -> Plan {
    let mut steps = Vec::new();
    let mut dropped = Vec::new();
    let mut used = std::collections::HashSet::new();
    for s in raw.steps.into_iter().take(MAX_STEPS * 2) {
        let Some(item) = items.iter().find(|i| i.id == s.id) else {
            dropped.push(format!("A step named a file Pip didn't show the AI (#{})", s.id));
            continue;
        };
        if used.contains(&s.id) {
            dropped.push(format!(
                "{} was in the plan twice; only the first step is kept",
                item.file_name
            ));
            continue;
        }
        let Some(folder) = rules::clean_folder(&s.folder) else {
            dropped.push(format!(
                "{}: \"{}\" isn't a folder Pip can use",
                item.file_name,
                one_line(&s.folder, 60)
            ));
            continue;
        };
        if steps.len() >= MAX_STEPS {
            dropped.push(format!("{}: plans are limited to {MAX_STEPS} steps", item.file_name));
            continue;
        }
        used.insert(s.id);
        let why = one_line(&s.why, MAX_WHY_CHARS);
        steps.push(PlanStep {
            item_id: s.id,
            file_name: item.file_name.clone(),
            folder,
            why: if why.is_empty() { "No reason given".into() } else { why },
        });
    }
    let summary = one_line(&raw.summary, MAX_SUMMARY_CHARS);
    Plan {
        source: Source::LocalAi,
        summary: if summary.is_empty() {
            "Pip's AI made a plan.".into()
        } else {
            summary
        },
        steps,
        dropped,
    }
}

pub fn system_prompt() -> String {
    "You help organize files from a Downloads folder into folders inside the user's Documents folder. \
You are given a JSON list of files with an id, name, type, category and Pip's suggested folder, and the user's goal. \
Reply ONLY with JSON: {\"summary\":\"one short sentence\",\"steps\":[{\"id\":<id from the list>,\"folder\":\"Folder/Subfolder\",\"why\":\"short reason\"}]}. \
Rules: use only ids from the list, at most one step per id; folders are relative paths inside Documents with at most 4 levels, \
no '..', no drive letters, no leading dots; you may leave files out; keep Pip's suggested folder when the goal says nothing about a file. \
You can only file files. You cannot delete, rename, open or run anything."
        .into()
}

pub fn user_prompt(goal: &str, items: &[PlanInput]) -> String {
    let goal = one_line(goal, MAX_GOAL_CHARS);
    let list = serde_json::to_string(&items.iter().take(MAX_STEPS).collect::<Vec<_>>()).unwrap_or_else(|_| "[]".into());
    format!("Goal: {goal}\nFiles: {list}")
}

#[derive(Deserialize)]
struct OllamaReply {
    message: OllamaMessage,
}
#[derive(Deserialize)]
struct OllamaMessage {
    content: String,
}

/// Reads the AI's answer. None if it isn't a plan.
pub fn parse(text: &str) -> Option<RawPlan> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    serde_json::from_str(&text[start..=end]).ok()
}

/// Asks the local model for a plan. None if Ollama isn't running or its answer isn't usable.
pub fn ask_local(model: &str, goal: &str, items: &[PlanInput]) -> Option<Plan> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(60)))
        .build()
        .into();
    let body = serde_json::json!({
        "model": model,
        "stream": false,
        "format": "json",
        "messages": [
            {"role": "system", "content": system_prompt()},
            {"role": "user", "content": user_prompt(goal, items)}
        ]
    });
    let reply: OllamaReply = agent
        .post(format!("{}/api/chat", crate::brain::OLLAMA_URL))
        .send_json(&body)
        .ok()?
        .body_mut()
        .read_json()
        .ok()?;
    Some(validate(parse(&reply.message.content)?, items))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items() -> Vec<PlanInput> {
        vec![
            PlanInput {
                id: 7,
                file_name: "trip.jpg".into(),
                kind: "jpg".into(),
                category: "Image".into(),
                suggested: "Pictures".into(),
            },
            PlanInput {
                id: 9,
                file_name: "W2.pdf".into(),
                kind: "pdf".into(),
                category: "Tax".into(),
                suggested: "Finance/Taxes".into(),
            },
        ]
    }

    #[test]
    fn keeps_valid_steps() {
        let raw = parse(r#"Here: {"summary":"Group trip files","steps":[{"id":7,"folder":"Trips/Goa 2026","why":"Holiday photo"}]}"#).unwrap();
        let plan = validate(raw, &items());
        assert_eq!(
            plan.steps,
            vec![PlanStep {
                item_id: 7,
                file_name: "trip.jpg".into(),
                folder: "Trips/Goa 2026".into(),
                why: "Holiday photo".into()
            }]
        );
        assert!(plan.dropped.is_empty());
        assert_eq!(plan.source, Source::LocalAi);
    }

    #[test]
    fn drops_unknown_ids_repeats_and_unsafe_folders() {
        let raw = parse(
            r#"{"summary":"x","steps":[
                {"id":99,"folder":"A","why":""},
                {"id":7,"folder":"../../Desktop","why":""},
                {"id":7,"folder":"Pictures","why":""},
                {"id":7,"folder":"Other","why":""},
                {"id":9,"folder":"C:\\Windows","why":""}
            ]}"#,
        )
        .unwrap();
        let plan = validate(raw, &items());
        assert_eq!(plan.steps.len(), 1);
        assert_eq!(plan.steps[0].folder, "Pictures");
        assert_eq!(plan.dropped.len(), 4, "{:?}", plan.dropped);
    }

    #[test]
    fn plans_are_capped() {
        let many: Vec<PlanInput> = (0..150)
            .map(|i| PlanInput {
                id: i,
                file_name: format!("{i}.txt"),
                kind: "txt".into(),
                category: "Document".into(),
                suggested: "Documents".into(),
            })
            .collect();
        let steps = (0..150)
            .map(|i| format!(r#"{{"id":{i},"folder":"Notes"}}"#))
            .collect::<Vec<_>>()
            .join(",");
        let plan = validate(parse(&format!(r#"{{"steps":[{steps}]}}"#)).unwrap(), &many);
        assert_eq!(plan.steps.len(), MAX_STEPS);
        assert_eq!(from_rules(&many).steps.len(), MAX_STEPS);
    }

    #[test]
    fn rejects_answers_that_are_not_plans() {
        assert!(parse("I can't do that").is_none());
        assert!(parse(r#"{"steps":[{"id":"rm -rf /","folder":"x"}]}"#).is_none());
    }

    #[test]
    fn prompt_lists_only_what_it_is_given() {
        let p = user_prompt("  sort   by trip ", &items());
        assert!(p.starts_with("Goal: sort by trip\nFiles: "));
        assert!(p.contains(r#""type":"jpg""#));
        assert!(!p.contains("path"));
    }
}
