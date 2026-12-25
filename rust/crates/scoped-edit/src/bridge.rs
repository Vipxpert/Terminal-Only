// /llm_harness/rust/crates/scoped-edit/src/bridge.rs
//! Stateless JSON stdio bridge so any host language (Python, Go, TypeScript, C#, ...)
//! can embed `scoped-edit` via one-shot stdin or persistent `--stream` JSONL.

use crate::{difflib, hunk, matching, scope};
use serde_json::{json, Value};

fn err(msg: impl Into<String>) -> Value {
    json!({ "ok": false, "error": msg.into() })
}

fn str_field<'a>(req: &'a Value, key: &str) -> Result<&'a str, Value> {
    req.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| err(format!("missing string field '{key}'")))
}

fn str_vec_field(req: &Value, key: &str) -> Result<Vec<String>, Value> {
    let arr = req
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| err(format!("missing string array field '{key}'")))?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let s = item
            .as_str()
            .ok_or_else(|| err(format!("non-string element in '{key}'")))?;
        out.push(s.to_string());
    }
    Ok(out)
}

/// Dispatch one stateless JSON request and return a JSON response.
pub fn dispatch(req: &Value) -> Value {
    let Some(op) = req.get("op").and_then(Value::as_str) else {
        return err("missing string field 'op'");
    };
    match op {
        "resolve_scope" => {
            let path = req.get("path").and_then(Value::as_str).unwrap_or("");
            let content = match str_field(req, "content") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let sc = req.get("scope").and_then(Value::as_str);
            let lines: Vec<String> = content.split('\n').map(String::from).collect();
            let (lo, hi, note) = scope::resolve_scope(path, &lines, sc);
            json!({ "ok": true, "lo": lo, "hi": hi, "note": note })
        }
        "apply_match" => {
            let path = req.get("path").and_then(Value::as_str).unwrap_or("");
            let content = match str_field(req, "content") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let sc = req.get("scope").and_then(Value::as_str);
            let old = match str_field(req, "old") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let new = match str_field(req, "new") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let (out, status, detail) = matching::apply_match(path, content, sc, old, new);
            json!({
                "ok": status == "OK" || status == "ALREADY APPLIED",
                "status": status,
                "content": out,
                "detail": detail,
            })
        }
        "apply_elided" => {
            let content = match str_field(req, "content") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let old = match str_field(req, "old") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let new = match str_field(req, "new") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let (out, status, detail) = matching::apply_elided(content, old, new);
            json!({
                "ok": status == "OK",
                "status": status,
                "content": out,
                "detail": detail,
            })
        }
        "apply_whole_line_hunk" => {
            let content = match str_field(req, "content") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let old = match str_field(req, "old") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let new = match str_field(req, "new") {
                Ok(v) => v,
                Err(e) => return e,
            };
            match hunk::apply_whole_line_hunk(content, old, new) {
                Ok(out) => json!({ "ok": true, "content": out }),
                Err(e) => err(e),
            }
        }
        "apply_line_edits" => {
            let old_lines = match str_vec_field(req, "old_lines") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let instructions = match str_vec_field(req, "instructions") {
                Ok(v) => v,
                Err(e) => return e,
            };
            match hunk::apply_line_edits(&old_lines, &instructions) {
                Ok(lines) => json!({ "ok": true, "lines": lines }),
                Err(e) => err(e),
            }
        }
        "apply_text_replace" => {
            let content = match str_field(req, "content") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let old = match str_field(req, "old") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let new = match str_field(req, "new") {
                Ok(v) => v,
                Err(e) => return e,
            };
            match hunk::apply_text_replace(content, old, new) {
                Ok(out) => json!({ "ok": true, "content": out }),
                Err(e) => err(e),
            }
        }
        "copy_range" => {
            let content = match str_field(req, "content") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let first = match str_field(req, "first") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let stop = req.get("stop").and_then(Value::as_str);
            let (text, span, error) = matching::copy_range(content, first, stop);
            match error {
                Some(e) => err(e),
                None => json!({ "ok": true, "text": text, "span": span }),
            }
        }
        "diff_opcodes" => {
            let a = match str_vec_field(req, "a") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let b = match str_vec_field(req, "b") {
                Ok(v) => v,
                Err(e) => return e,
            };
            let a_ref: Vec<&str> = a.iter().map(String::as_str).collect();
            let b_ref: Vec<&str> = b.iter().map(String::as_str).collect();
            let ops: Vec<Value> = difflib::get_opcodes(&a_ref, &b_ref)
                .into_iter()
                .map(|(tag, i1, i2, j1, j2)| json!([tag, i1, i2, j1, j2]))
                .collect();
            json!({ "ok": true, "opcodes": ops })
        }
        other => err(format!("unknown op '{other}'")),
    }
}

/// Dispatch one raw JSON string and return a compact JSON string response.
pub fn dispatch_str(raw: &str) -> String {
    let resp = match serde_json::from_str::<Value>(raw) {
        Ok(v) => dispatch(&v),
        Err(e) => err(format!("invalid JSON: {e}")),
    };
    serde_json::to_string(&resp).unwrap_or_else(|e| format!("{{\"ok\":false,\"error\":\"{e}\"}}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bridge_resolves_scope_and_applies_scoped_match() {
        let src = "class A:\n    def f(self):\n        return 1\n\nclass B:\n    def f(self):\n        return 1\n";
        let sc = dispatch(&json!({
            "op": "resolve_scope",
            "path": "mod.py",
            "content": src,
            "scope": "B.f"
        }));
        assert_eq!(sc["ok"], true);
        assert_eq!(sc["lo"], 5);
        assert_eq!(sc["hi"], 7);

        let ed = dispatch(&json!({
            "op": "apply_match",
            "path": "mod.py",
            "content": src,
            "scope": "B.f",
            "old": "        return 1",
            "new": "        return 2"
        }));
        assert_eq!(ed["ok"], true);
        assert_eq!(ed["status"], "OK");
        assert!(ed["content"].as_str().unwrap().contains("class A:\n    def f(self):\n        return 1"));
        assert!(ed["content"].as_str().unwrap().contains("class B:\n    def f(self):\n        return 2"));
    }

    #[test]
    fn bridge_line_edits_and_text_replace_and_diff() {
        let le = dispatch(&json!({
            "op": "apply_line_edits",
            "old_lines": ["a", "b", "c"],
            "instructions": ["2: B", "3-"]
        }));
        assert_eq!(le["ok"], true);
        assert_eq!(le["lines"], json!(["a", "B"]));

        let tr = dispatch(&json!({
            "op": "apply_text_replace",
            "content": "hello world",
            "old": "world",
            "new": "rust"
        }));
        assert_eq!(tr["ok"], true);
        assert_eq!(tr["content"], "hello rust");

        let df = dispatch(&json!({
            "op": "diff_opcodes",
            "a": ["x", "y"],
            "b": ["x", "z"]
        }));
        assert_eq!(df["ok"], true);
        assert_eq!(df["opcodes"], json!([["equal", 0, 1, 0, 1], ["replace", 1, 2, 1, 2]]));
    }
}
