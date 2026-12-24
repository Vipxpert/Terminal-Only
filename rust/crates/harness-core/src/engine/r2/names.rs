// /llm_harness/rust/crates/harness-core/src/engine/r2/names.rs
//! Session names (docs/specs/team-and-roles.md 1c): the one place that cleans and checks a name, so `+` joins parts (`ui+backend-developer`) instead of each caller's copy of the old pattern turning it into `-`.

use regex::Regex;
use std::sync::LazyLock;

/// The longest name kept; longer ones are refused, never cut, so two long names cannot end up the same.
pub const NAME_MAX: usize = 64;

/// A session name as the harness keeps it: each run of characters other than letters, digits, '_', '.', '-' and '+' becomes one '-', a '+' with '-' around it becomes a bare '+', a run of '+' becomes one, and '-' or '+' at either end go.
pub fn clean_session_name(s: &str) -> String {
    static BAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^A-Za-z0-9_.+-]+").unwrap());
    static JOIN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[-+]*\+[-+]*").unwrap());
    let s = BAD.replace_all(s.trim(), "-");
    let s = JOIN.replace_all(&s, "+");
    s.trim_matches(|c| c == '-' || c == '+').to_string()
}

/// The cleaned name, or why it cannot be a session's name.
pub fn check_session_name(s: &str) -> Result<String, String> {
    let n = clean_session_name(s);
    if n.is_empty() {
        return Err(format!("'{}' has no letter or digit to make a session name from", s.trim()));
    }
    if n.chars().count() > NAME_MAX {
        return Err(format!("'{n}' is longer than {NAME_MAX} characters; a shorter name says the same"));
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plus_joins_parts() {
        assert_eq!(clean_session_name("ui+backend-developer"), "ui+backend-developer");
        assert_eq!(clean_session_name("pbac + ux-advisor"), "pbac+ux-advisor");
        assert_eq!(clean_session_name("cli-leader++developer"), "cli-leader+developer");
        assert_eq!(clean_session_name("a-+-b"), "a+b");
    }

    #[test]
    fn old_cleaning_kept_for_everything_else() {
        assert_eq!(clean_session_name(" my sess! "), "my-sess");
        assert_eq!(clean_session_name("msg-redirect"), "msg-redirect");
        assert_eq!(clean_session_name("v1.2_x"), "v1.2_x");
        assert_eq!(clean_session_name("+ui-"), "ui");
        assert_eq!(clean_session_name("--a  b--"), "a-b");
    }

    #[test]
    fn check_refuses_empty_and_long() {
        assert_eq!(check_session_name(" Ops Lead "), Ok("Ops-Lead".into()));
        assert!(check_session_name("!!! +").is_err());
        assert!(check_session_name(&"a".repeat(NAME_MAX + 1)).is_err());
        assert!(check_session_name(&"a".repeat(NAME_MAX)).is_ok());
    }
}
