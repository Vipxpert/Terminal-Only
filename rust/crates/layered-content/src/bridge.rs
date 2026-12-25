// /llm_harness/rust/crates/layered-content/src/bridge.rs
//! JSON-in / JSON-out stateless bridge so Go, Python, TypeScript, or C# apps can snap in
//! `layered-rules` with zero porting and identical semantics.

use crate::engine::{applies, check_rule, move_to, pos_new, step, view, RuleSchema};
use crate::when::{when_eval, when_open, when_parse, when_text};
use serde_json::{json, Value};

/// Execute one stateless JSON request and return a JSON response.
///
/// Supported `op` values: `pos_new`, `view`, `move`, `step`, `eval`, `parse_when`, `applies`, `check`.
pub fn handle_request(req: &Value) -> Value {
    let op = req.get("op").and_then(Value::as_str).unwrap_or("");
    match op {
        "pos_new" => {
            let rule = req.get("rule").unwrap_or(&Value::Null);
            json!({"ok": true, "pos": pos_new(rule)})
        }
        "view" => {
            let rule = req.get("rule").unwrap_or(&Value::Null);
            let pos = req.get("pos").filter(|v| !v.is_null());
            let (texts, words) = view(rule, pos);
            json!({"ok": true, "texts": texts, "words": words})
        }
        "move" => {
            let rule = req.get("rule").unwrap_or(&Value::Null);
            let pos = req.get("pos").unwrap_or(&Value::Null);
            let go = req.get("go").unwrap_or(&Value::Null);
            json!({"ok": true, "pos": move_to(rule, pos, go)})
        }
        "step" => {
            let rule = req.get("rule").unwrap_or(&Value::Null);
            let pos = req.get("pos").filter(|v| !v.is_null());
            let signals: Vec<String> = req
                .get("signals")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
                .unwrap_or_default();
            let report = req.get("report").filter(|v| !v.is_null());
            let (new_pos, fired) = step(rule, pos, &signals, report);
            let (texts, words) = view(rule, Some(&new_pos));
            json!({"ok": true, "pos": new_pos, "fired": fired, "texts": texts, "words": words})
        }
        "parse_when" => {
            let expr = req.get("expr").and_then(Value::as_str).unwrap_or("");
            match when_parse(expr) {
                Ok(ast) => json!({"ok": true, "when": ast, "text": when_text(&ast)}),
                Err(e) => json!({"ok": false, "error": e}),
            }
        }
        "eval" => {
            let parsed_opt = match req.get("expr").and_then(Value::as_str) {
                Some(expr) => match when_parse(expr) {
                    Ok(ast) => Some(ast),
                    Err(e) => return json!({"ok": false, "error": e}),
                },
                None => None,
            };
            let w = parsed_opt.as_ref().unwrap_or_else(|| req.get("when").unwrap_or(&Value::Null));
            let sig_map = req.get("signals").and_then(Value::as_object);
            let said: Vec<String> = req
                .get("said")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
                .unwrap_or_default();
            let want = req.get("want").and_then(Value::as_bool).unwrap_or(true);
            let sig_fn = |s: &str| sig_map.and_then(|m| m.get(s)).and_then(Value::as_bool);
            let res = when_eval(w, &sig_fn, &said);
            let open = when_open(w, want, &sig_fn, &said);
            json!({"ok": true, "result": res, "open": open, "text": when_text(w)})
        }
        "applies" => {
            let rule = req.get("rule").unwrap_or(&Value::Null);
            let audiences: Vec<String> = req
                .get("audiences")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
                .unwrap_or_default();
            let signals: Vec<String> = req
                .get("signals")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
                .unwrap_or_default();
            let ok = applies(rule, &audiences, &|s| signals.iter().any(|x| x == s));
            json!({"ok": true, "applies": ok})
        }
        "check" => {
            let rule = req.get("rule").unwrap_or(&Value::Null);
            let mut schema = RuleSchema::unrestricted();
            if let Some(arr) = req.get("signals").and_then(Value::as_array) {
                schema.known_signals = Some(arr.iter().filter_map(|v| v.as_str().map(String::from)).collect());
            }
            let label = req.get("where").and_then(Value::as_str).unwrap_or("rule");
            let problems = check_rule(rule, label, &schema);
            json!({"ok": problems.is_empty(), "problems": problems})
        }
        other => json!({"ok": false, "error": format!("unknown op '{other}' (expected pos_new, view, move, step, eval, parse_when, applies, check)")}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bridge_step_eval_and_check_roundtrip() {
        let rule = json!({
            "id": "deploy-gate",
            "layers": [
                {
                    "id": "ready",
                    "text": "Check tests before deploying.",
                    "exits": [{
                        "when": {"all": [{"words": "ready to deploy"}, {"not": "dirty"}]},
                        "go": "deploy"
                    }]
                },
                {"id": "deploy", "text": "Run the deploy pipeline."}
            ]
        });
        let chk = handle_request(&json!({"op": "check", "rule": rule, "signals": ["dirty"]}));
        assert_eq!(chk["ok"], json!(true));
        let s1 = handle_request(&json!({"op": "step", "rule": rule, "pos": null, "signals": ["dirty"], "report": 1}));
        assert!(s1["fired"].is_null(), "still dirty so compound exit waits");
        assert_eq!(s1["pos"]["at"], json!("ready"));
        let s2 = handle_request(&json!({"op": "step", "rule": rule, "pos": s1["pos"], "signals": [], "report": null}));
        assert_eq!(s2["pos"]["at"], json!("deploy"), "clean signal + latched report fires exit");
        assert_eq!(s2["texts"], json!(["Run the deploy pipeline."]));
    }
}

#[cfg(test)]
mod parse_bridge_tests {
    use super::*;

    #[test]
    fn bridge_parse_when_and_eval_expr_roundtrip() {
        let p = handle_request(&json!({
            "op": "parse_when",
            "expr": r#"not dirty and not (failed or "bug")"#,
        }));
        assert_eq!(p["ok"], true);
        assert_eq!(
            p["when"],
            json!({"all": [{"not": "dirty"}, {"not": {"any": ["failed", {"words": "bug"}]}}]})
        );

        let ev = handle_request(&json!({
            "op": "eval",
            "expr": r#"not dirty and not (failed or "bug")"#,
            "signals": {"dirty": false, "failed": false},
            "said": []
        }));
        assert_eq!(ev["ok"], true);
        assert_eq!(ev["result"], true);
    }
}
