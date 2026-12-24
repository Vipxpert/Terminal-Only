// /llm_harness/rust/crates/harness-core/src/engine/r2/names.rs
//! Session names (docs/specs/team-and-roles.md 1c): the one place that cleans and checks a name, so `+` joins parts (`ui+backend-developer`) instead of each caller's copy of the old pattern turning it into `-`.

use regex::Regex;
use serde_json::Value;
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

/// One part of a name (an area word or a role): lowercase, with anything but letters and digits as '_', so '-' is left to split the area from the roles and '+' to join parts.
pub fn name_part(s: &str) -> String {
    static NON: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^a-z0-9]+").unwrap());
    NON.replace_all(&s.trim().to_lowercase(), "_").trim_matches('_').to_string()
}

fn texts(v: &Value) -> Vec<String> {
    match v {
        Value::String(s) => s.split([',', '+']).map(str::to_string).collect(),
        Value::Array(a) => a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect(),
        _ => vec![],
    }
}

fn dedup(parts: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for p in parts.into_iter().map(|p| name_part(&p)).filter(|p| !p.is_empty()) {
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

/// The roles a session record holds, in order: each job's role ('jobs', or an older 'job' as a list of one), else 'roles' without the bare privileges worker and advisor, which every session has and which say nothing of its work; 'worker' given as a role reads as 'developer'.
pub fn record_roles(rec: &Value) -> Vec<String> {
    let jobs: Vec<Value> = match (rec.get("jobs"), rec.get("job")) {
        (Some(Value::Array(a)), _) => a.clone(),
        (_, Some(j)) if j.is_object() => vec![j.clone()],
        _ => vec![],
    };
    // Comment (decision): docs/specs/team-and-roles.md 1: a privilege is never a role, and worker is pointed to developer; no role is refused or bent for being unknown
    let from_jobs = dedup(jobs.iter().flat_map(|j| texts(j.get("role").unwrap_or(&Value::Null))).map(|r| if name_part(&r) == "worker" { "developer".to_string() } else { r }));
    if !from_jobs.is_empty() {
        return from_jobs;
    }
    dedup(texts(rec.get("roles").unwrap_or(&Value::Null)).into_iter().filter(|r| !matches!(name_part(r).as_str(), "worker" | "advisor")))
}

/// The area a session record holds: free words, a list or a text split at ',' or '+'.
pub fn record_area(rec: &Value) -> Vec<String> {
    dedup(texts(rec.get("area").unwrap_or(&Value::Null)))
}

/// The name the record's area and roles give: '<area>-<role>', each side's parts joined with '+'; None while either is missing.
pub fn suggest_name(area: &[String], roles: &[String]) -> Option<String> {
    if area.is_empty() || roles.is_empty() {
        return None;
    }
    Some(format!("{}-{}", area.join("+"), roles.join("+")))
}

/// (area parts, role parts) of a name in the form '<area>-<role>': the roles follow its last '-'.
pub fn name_parts(name: &str) -> Option<(Vec<String>, Vec<String>)> {
    let (a, r) = name.rsplit_once('-')?;
    let split = |s: &str| dedup(s.split('+').map(str::to_string));
    let (a, r) = (split(a), split(r));
    if a.is_empty() || r.is_empty() { None } else { Some((a, r)) }
}

/// Whether a name says the recorded area and roles, in any order of their parts.
pub fn name_fits(name: &str, area: &[String], roles: &[String]) -> bool {
    let sorted = |v: &[String]| {
        let mut v = v.to_vec();
        v.sort();
        v
    };
    name_parts(name).map(|(a, r)| sorted(&a) == sorted(area) && sorted(&r) == sorted(roles)).unwrap_or(false)
}

/// What the owner's n was given against: the area and roles at that time, so the check speaks again only once they change.
pub fn name_check_key(area: &[String], roles: &[String]) -> String {
    let mut a = area.to_vec();
    let mut r = roles.to_vec();
    a.sort();
    r.sort();
    format!("{}|{}", a.join("+"), r.join("+"))
}

/// Records the owner's n on a session record: the check stays quiet until its roles or area change.
pub fn silence_name_check(rec: &mut Value) {
    let key = name_check_key(&record_area(rec), &record_roles(rec));
    if let Some(o) = rec.as_object_mut() {
        o.insert("name_check_off".into(), Value::String(key));
    }
}

/// The footer line telling a chat to propose a new name, or None: when the name fits, while roles or area are not recorded, after the owner's n for the same roles and area, and while `busy` (unmerged work or a run in progress, which a rename waits for).
pub fn name_check_line(name: &str, rec: &Value, busy: bool) -> Option<String> {
    let (area, roles) = (record_area(rec), record_roles(rec));
    let suggested = suggest_name(&area, &roles)?;
    if busy || name_fits(name, &area, &roles) || rec.get("name_check_off").and_then(|v| v.as_str()) == Some(name_check_key(&area, &roles).as_str()) {
        return None;
    }
    Some(format!(
        "NAME CHECK: the name '{name}' does not say this session's work (roles: {}; area: {}): propose '{suggested}' to the owner, or a better name of the form <area>-<role>; only the owner's y renames it, and an n keeps '{name}' until the roles or the area change",
        roles.join(", "),
        area.join(", ")
    ))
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
    fn roles_and_area_from_the_record() {
        let rec = serde_json::json!({"roles": ["worker", "advisor", "QA"], "area": "pbac, UX design"});
        assert_eq!(record_roles(&rec), vec!["qa"]);
        assert_eq!(record_area(&rec), vec!["pbac", "ux_design"]);
        let jobs = serde_json::json!({"roles": ["leader"], "jobs": [{"role": "worker"}, {"role": "Translator"}, {"role": "developer"}]});
        assert_eq!(record_roles(&jobs), vec!["developer", "translator"]);
        assert_eq!(record_roles(&serde_json::json!({"job": {"role": "UI advisor"}})), vec!["ui_advisor"]);
        assert!(record_roles(&serde_json::json!({"roles": ["worker", "advisor"]})).is_empty());
    }

    #[test]
    fn the_check_speaks_until_the_name_fits_or_the_owner_says_n() {
        let mut rec = serde_json::json!({"jobs": [{"role": "developer"}, {"role": "qa"}], "area": ["ui", "backend"]});
        let line = name_check_line("ui-developer", &rec, false).unwrap();
        assert!(line.contains("propose 'ui+backend-developer+qa'"), "{line}");
        assert!(name_check_line("backend+ui-qa+developer", &rec, false).is_none());
        assert!(name_check_line("ui-developer", &rec, true).is_none());
        silence_name_check(&mut rec);
        assert!(name_check_line("ui-developer", &rec, false).is_none());
        rec["jobs"] = serde_json::json!([{"role": "developer"}]);
        assert!(name_check_line("ui-developer", &rec, false).unwrap().contains("'ui+backend-developer'"));
        assert!(name_check_line("anything", &serde_json::json!({"roles": ["worker"]}), false).is_none());
        assert_eq!(name_parts("msg-redirect"), Some((vec!["msg".into()], vec!["redirect".into()])));
        assert_eq!(name_parts("solo"), None);
    }

    #[test]
    fn check_refuses_empty_and_long() {
        assert_eq!(check_session_name(" Ops Lead "), Ok("Ops-Lead".into()));
        assert!(check_session_name("!!! +").is_err());
        assert!(check_session_name(&"a".repeat(NAME_MAX + 1)).is_err());
        assert!(check_session_name(&"a".repeat(NAME_MAX)).is_ok());
    }
}
