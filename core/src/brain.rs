//! Pip's AI brain. Talks to a local model through Ollama (on this computer,
//! nothing leaves it). Cloud AI will come through the user's Tidyelp account.
//! If no model answers, the app falls back to its simple built-in rules.

use crate::sensitive;
use serde::{Deserialize, Serialize};
use std::time::Duration;

pub const JOBS: &[&str] = &["files", "storage", "speed", "scan", "fixes"];
pub const OLLAMA_URL: &str = "http://127.0.0.1:11434";
/// The local model Pip asks. Fixed in Rust so the interface can't pick another.
pub const DEFAULT_MODEL: &str = "llama3.2";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Intent {
    /// Run one of Pip's jobs.
    Job { job: String, reply: String },
    /// Remember a preference about the user.
    Learn { fact: String, reply: String },
    /// The user told Pip their name.
    Name { name: String, reply: String },
    /// Just talk.
    Chat { reply: String },
}

pub fn system_prompt(name: Option<&str>, facts: &[String]) -> String {
    let who = name.map(|n| format!("The user's name is {n}. ")).unwrap_or_default();
    let known = if facts.is_empty() { String::new() } else { format!("You know this about them: {}. ", facts.join("; ")) };
    format!(
        "You are Pip, a friendly elephant who looks after the user's computer in the Tidyelp app. {who}{known}\
Answer in one or two short, warm sentences. Reply ONLY with JSON in one of these shapes:\n\
{{\"kind\":\"job\",\"job\":\"files|storage|speed|scan|fixes\",\"reply\":\"...\"}} when they want you to do something: \
files = sort downloads, storage = free up space, speed = check how the computer is doing, scan = virus scan, fixes = find and fix problems.\n\
{{\"kind\":\"learn\",\"fact\":\"...\",\"reply\":\"...\"}} when they tell you a preference worth remembering.\n\
{{\"kind\":\"name\",\"name\":\"...\",\"reply\":\"...\"}} when they tell you what to call them.\n\
{{\"kind\":\"chat\",\"reply\":\"...\"}} for anything else. Never invent commands, files or numbers."
    )
}

/// Reads the model's answer and rejects anything outside Pip's jobs.
pub fn parse(text: &str) -> Option<Intent> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    let intent: Intent = serde_json::from_str(&text[start..=end]).ok()?;
    let ok = match &intent {
        Intent::Job { job, reply } => JOBS.contains(&job.as_str()) && !reply.trim().is_empty(),
        Intent::Learn { fact, reply } => !fact.trim().is_empty() && fact.len() <= 120 && !reply.trim().is_empty(),
        Intent::Name { name, reply } => !name.trim().is_empty() && name.len() <= 40 && !reply.trim().is_empty(),
        Intent::Chat { reply } => !reply.trim().is_empty(),
    };
    ok.then_some(intent)
}

static EMAIL: std::sync::LazyLock<regex::Regex> =
    std::sync::LazyLock::new(|| regex::Regex::new(r"[^\s@]+@[^\s@]+\.[^\s@]+").expect("valid regex"));
static LONG_NUMBER: std::sync::LazyLock<regex::Regex> =
    std::sync::LazyLock::new(|| regex::Regex::new(r"\d[\d\s-]{5,}\d").expect("valid regex"));
static SECRET_WORDS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r"(?i)password|passcode|\bpin\b|account number|routing|credit card|\bcvv\b|api key|secret").expect("valid regex")
});

/// Facts that look like private data are never stored: identity numbers,
/// email addresses, long numbers (accounts, cards, phones) and passwords.
pub fn safe_to_remember(fact: &str) -> bool {
    sensitive::detect(fact).is_none() && !EMAIL.is_match(fact) && !LONG_NUMBER.is_match(fact) && !SECRET_WORDS.is_match(fact)
}

/// Cleans up a fact before storing it: one line, at most 120 characters.
/// Returns None if it's empty or private.
pub fn clean_fact(fact: &str) -> Option<String> {
    let one_line: String = fact.split_whitespace().collect::<Vec<_>>().join(" ");
    let t: String = one_line.chars().take(120).collect();
    (!t.is_empty() && safe_to_remember(&t)).then_some(t)
}

/// Cleans up a name: one line, at most 40 characters, letters and simple punctuation.
pub fn clean_name(name: &str) -> Option<String> {
    let n: String = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(40).collect();
    let ok = !n.is_empty() && n.chars().all(|c| c.is_alphabetic() || matches!(c, ' ' | '-' | '\'' | '.'));
    ok.then_some(n)
}

#[derive(Deserialize)]
struct OllamaReply {
    message: OllamaMessage,
}
#[derive(Deserialize)]
struct OllamaMessage {
    content: String,
}

/// Asks the local Ollama model. Returns None if Ollama isn't running or the
/// answer isn't usable, so the caller can fall back to the built-in rules.
pub fn ask_local(model: &str, text: &str, name: Option<&str>, facts: &[String]) -> Option<Intent> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(30))).build().into();
    let body = serde_json::json!({
        "model": model,
        "stream": false,
        "format": "json",
        "messages": [
            {"role": "system", "content": system_prompt(name, facts)},
            {"role": "user", "content": text}
        ]
    });
    let reply: OllamaReply = agent.post(format!("{OLLAMA_URL}/api/chat")).send_json(&body).ok()?.body_mut().read_json().ok()?;
    let intent = parse(&reply.message.content)?;
    match &intent {
        Intent::Learn { fact, .. } if !safe_to_remember(fact) => None,
        _ => Some(intent),
    }
}

/// True if Ollama answers on this computer.
pub fn local_available() -> bool {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(2))).build().into();
    agent.get(format!("{OLLAMA_URL}/api/tags")).call().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_each_kind() {
        assert_eq!(
            parse(r#"{"kind":"job","job":"storage","reply":"On it!"}"#),
            Some(Intent::Job { job: "storage".into(), reply: "On it!".into() })
        );
        assert!(matches!(parse(r#"{"kind":"name","name":"Vijay","reply":"Hi Vijay!"}"#), Some(Intent::Name { .. })));
        assert!(matches!(parse(r#"{"kind":"learn","fact":"Likes dark mode","reply":"Noted"}"#), Some(Intent::Learn { .. })));
        assert!(matches!(parse(r#"Sure! {"kind":"chat","reply":"Hello"} "#), Some(Intent::Chat { .. })));
    }

    #[test]
    fn rejects_unknown_jobs_and_junk() {
        assert_eq!(parse(r#"{"kind":"job","job":"format_disk","reply":"ok"}"#), None);
        assert_eq!(parse(r#"{"kind":"chat","reply":"  "}"#), None);
        assert_eq!(parse("no json here"), None);
        assert_eq!(parse(r#"{"kind":"delete","reply":"x"}"#), None);
    }

    #[test]
    fn never_remembers_identity_numbers() {
        assert!(!safe_to_remember("My SSN is 123-45-6789"));
        assert!(safe_to_remember("Prefers fewer pop-ups"));
    }

    #[test]
    fn never_remembers_other_private_data() {
        assert!(!safe_to_remember("Email is sam@example.com"));
        assert!(!safe_to_remember("Card 4111 1111 1111 1111"));
        assert!(!safe_to_remember("Phone 555-123-4567"));
        assert!(!safe_to_remember("My password is hunter2"));
        assert!(safe_to_remember("Works on the Q3 report"));
        assert_eq!(clean_fact("  Likes   tidy\nfolders "), Some("Likes tidy folders".into()));
        assert_eq!(clean_name("Sam"), Some("Sam".into()));
        assert_eq!(clean_name("Robert'); DROP"), None);
    }

    #[test]
    fn prompt_includes_what_pip_knows() {
        let p = system_prompt(Some("Vijay"), &["Prefers fewer pop-ups".into()]);
        assert!(p.contains("Vijay") && p.contains("fewer pop-ups") && p.contains("\"kind\":\"job\""));
    }
}
