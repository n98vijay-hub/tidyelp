//! Detects sensitive personal data (like US Social Security numbers) in text.
//! Files flagged here are never sent to cloud AI and go to the encrypted vault.

use regex::Regex;
use std::sync::LazyLock;

static SSN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(\d{3})-(\d{2})-(\d{4})\b").expect("valid regex"));

static SSN_WORDS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)social\s+security|\bssn\b|passport|driver'?s?\s+licen[cs]e").expect("valid regex")
});

/// Returns a short reason if the text looks like it holds sensitive identity data.
pub fn detect(text: &str) -> Option<String> {
    for c in SSN.captures_iter(text) {
        let (a, b, d) = (&c[1], &c[2], &c[3]);
        // Rules the SSA never issues: 000, 666 or 9xx area; 00 group; 0000 serial.
        if a != "000" && a != "666" && !a.starts_with('9') && b != "00" && d != "0000" {
            return Some("Found a Social Security number pattern".into());
        }
    }
    if SSN_WORDS.is_match(text) {
        return Some("Mentions an identity document".into());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_valid_ssn() {
        assert!(detect("My number is 123-45-6789.").is_some());
    }

    #[test]
    fn ignores_invalid_ssn_ranges() {
        assert!(detect("Order 666-12-3456 and 900-12-3456").is_none());
        assert!(detect("ref 123-00-4567").is_none());
    }

    #[test]
    fn finds_identity_words() {
        assert!(detect("Copy of PASSPORT page").is_some());
        assert!(detect("Social Security Administration letter").is_some());
    }

    #[test]
    fn plain_text_is_fine() {
        assert!(detect("Grocery list: eggs, milk").is_none());
    }
}
