// /port-r1/rust/crates/harness-core/src/engine/r1/git_ops.rs
//! harness.py L3921 on: the project's git policy (git.json), conventional commit messages and run_git_ops (@GIT_COMMIT, @GIT_FOLD).

use super::consts::*;
use super::git::COMMIT_TYPES;
use super::io::load_json;
use super::pyos::{os_path_isfile, os_path_join};
use super::stubs::print;
use regex::Regex;
use serde_json::{json, Value};
use std::sync::LazyLock;

/// The project's optional branch and commit policy, .llm_harness/git.json ({} when absent). A harness safety rule, not a security boundary: GitHub branch protection is the real enforcement.
pub fn git_policy() -> Value {
    let path = os_path_join(&[&gv(&WORKSPACE_NOTES_DIR), "git.json"]);
    if !os_path_isfile(&path) {
        return json!({});
    }
    let pol = load_json(&path, Value::Null);
    let v1 = pol.get("version").map_or(false, |v| v.as_f64() == Some(1.0) || *v == Value::Bool(true));
    if !pol.is_object() || !v1 {
        print("  [GIT POLICY] .llm_harness/git.json is not valid JSON with \"version\": 1, so it is ignored.");
        return json!({});
    }
    pol
}

static CONVENTIONAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\w+)(\([^()]+\))?(!)?: (\S.*)$").unwrap());

/// Why a commit message breaks the conventional-commit form type(scope): subject, or '' when it is fine; commitlint, where a project installs it, stays authoritative.
pub fn commit_message_problem(msg: &str, policy: &Value) -> String {
    let types: Vec<String> = match policy.get("commit_types").and_then(Value::as_array).filter(|a| !a.is_empty()) {
        Some(a) => a.iter().map(|x| x.as_str().map_or_else(|| x.to_string(), String::from)).collect(),
        None => COMMIT_TYPES.iter().map(|s| s.to_string()).collect(),
    };
    let head = msg.trim();
    let Some(m) = CONVENTIONAL.captures(head) else { return "it needs the form type(scope): subject, e.g. fix(api): handle empty payloads".to_string() };
    if !types.iter().any(|t| t == &m[1]) {
        return format!("type '{}' is not one of: {}", &m[1], types.join(", "));
    }
    if let Some(limit) = policy.get("header_max").and_then(Value::as_i64) {
        let n = head.chars().count() as i64;
        if n > limit {
            return format!("it is {} characters long; this project allows at most {}", n, limit);
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    #[test]
    fn commit_messages_match_python() {
        let cases = json!([
            ["feat(engine): port x", {}], ["fix: y", {}], ["bad message", {}], ["wip(x): y", {}], ["feat!: break", {}],
            ["chore(a): b", {"commit_types": ["chore"]}], ["feat(a): b", {"commit_types": ["chore"]}],
            ["feat(a): a long subject", {"header_max": 10}], ["feat(a): ok", {"header_max": 50}], ["  feat(a): trimmed  ", {}], ["feat(a):  x", {}]
        ]);
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let code = format!("import sys, json; sys.path.insert(0, {:?}); import harness as h\nprint(json.dumps([h.commit_message_problem(m, p) for m, p in json.load(sys.stdin)]))", root);
        let Ok(mut child) = Command::new("python3").arg("-c").arg(&code).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() else { return };
        child.stdin.take().unwrap().write_all(cases.to_string().as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        let got: Vec<String> = cases.as_array().unwrap().iter().map(|c| commit_message_problem(c[0].as_str().unwrap(), &c[1])).collect();
        assert_eq!(json!(got), want);
    }
}
