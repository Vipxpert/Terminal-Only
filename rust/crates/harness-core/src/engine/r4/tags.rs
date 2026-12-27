// /llm_harness/rust/crates/harness-core/src/engine/r4/tags.rs
//! harness.py L23090-23119: tag kinds, the official tag list (knowledge/tags.list) and how a tag word is written.

use super::knowledge::knowledge_dir;
use crate::engine::r1::pyos::os_path_join;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::sync::Mutex;

pub const TAG_KINDS: &[&str] = &["stack", "area", "workflow"];
/// _TAG_REGISTRY: empty, or ({official: kind}, {other: official}, {official: [file patterns]}), read once per run.
pub static _TAG_REGISTRY: Mutex<Vec<(Map<String, Value>, Map<String, Value>, Map<String, Value>)>> = Mutex::new(Vec::new());
pub static TAG_LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// A tag word as the tag list writes it: lower case, spaces and underscores as hyphens, surrounding quotes and punctuation dropped (# + and . stay, for c#, c++ and .net).
pub fn tag_norm(word: &str) -> String {
    let w = word.trim().trim_matches(|c| " ,;:!?'\"()[]{}".contains(c)).to_lowercase();
    let w = Regex::new(r"[\s_]+").unwrap().replace_all(&w, "-").to_string();
    Regex::new(r"-{2,}").unwrap().replace_all(&w, "-").trim_matches('-').to_string()
}

/// The official tag list (knowledge/tags.list), read once per run: ({official name: kind}, {other name: official name}); both empty when the file is missing. A line's file patterns, after a '|', are kept for tag_files.
pub fn tag_registry() -> (Map<String, Value>, Map<String, Value>) {
    let mut reg = _TAG_REGISTRY.lock().unwrap();
    if reg.is_empty() {
        let (mut kinds, mut other, mut files) = (Map::new(), Map::new(), Map::new());
        let text = std::fs::read_to_string(os_path_join(&[&knowledge_dir(), "tags.list"])).unwrap_or_default().replace("\r\n", "\n").replace('\r', "\n");
        let line_re = Regex::new(r"^\s*(stack|area|workflow)\s+([^\s=]+)\s*(?:=\s*(.*))?$").unwrap();
        for line in text.split('\n').filter(|_| !text.is_empty()) {
            let (body, pats) = line.split_once('|').unwrap_or((line, ""));
            let Some(m) = line_re.captures(body.trim_end()) else { continue };
            let name = tag_norm(&m[2]);
            kinds.insert(name.clone(), json!(&m[1]));
            for a in m.get(3).map_or("", |x| x.as_str()).split(',') {
                let a = tag_norm(a);
                if !a.is_empty() && a != name {
                    other.insert(a, json!(name));
                }
            }
            files.insert(name, json!(pats.split(',').map(str::trim).filter(|p| !p.is_empty()).map(|p| p.replace('\\', "/").to_lowercase()).collect::<Vec<_>>()));
        }
        reg.push((kinds, other, files));
    }
    (reg[0].0.clone(), reg[0].1.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::r4::kb_ops::kb_active;
    use std::process::Command;

    #[test]
    fn tags_and_detection_match_python() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let kdir = format!("{}/knowledge", root);
        #[allow(unused_unsafe)]
        unsafe {
            std::env::set_var("LLM_HARNESS_KNOWLEDGE", &kdir)
        };
        let words = json!(["  C# ", "Unity_Engine", "\"node js\"", "--a__b--", "(x)", "Vue.js"]);
        let entries = json!([{"tech": "py", "detect": ["*.py", "flask"]}, {"tech": "web", "detect": ["react", "zz"]}, {"tech": "any", "detect": ["*"]}, {"tech": "mk", "detect": ["makefile"]}, {"tech": "proj", "project": true, "detect": []}, {"tech": "rs", "detect": ["serde", "*.rs"]}, {"tech": "none", "detect": ["re", "*.zig", "x-y"]}, {"tech": "py", "detect": ["aaa"]}]);
        let facts = json!([[".py", ".json"], ["makefile", "a.py"], [["package.json", "{\"react-dom\": 1, \"react\": 2}"], ["req.txt", "flask==1"]], [["a.rs", "use serde_json;"], ["b.rs", "use serde;"], ["c.py", "import x_y, x-y2"]]]);
        let py = format!("import sys, json; sys.path.insert(0, {:?} + '/archive'); import harness as h\nw = json.loads({:?}); es = json.loads({:?}); f = json.loads({:?})\nft = (set(f[0]), set(f[1]), [tuple(x) for x in f[2]], [tuple(x) for x in f[3]])\nk, o = h.tag_registry()\nprint(json.dumps([[h.tag_norm(x) for x in w], k, o, list(h.kb_active(es, ft).items())]))", root, words.to_string(), entries.to_string(), facts.to_string());
        let Ok(out) = Command::new("python3").arg("-c").arg(&py).env("LLM_HARNESS_KNOWLEDGE", &kdir).output() else { return };
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        // Comment (decision): harness.py is frozen and names .llm_harness in the project-knowledge reason; the Rust text names no folder, since the folder has two names now
        let want: Value = serde_json::from_str(&String::from_utf8_lossy(&out.stdout).replace("project knowledge (.llm_harness/knowledge)", "project knowledge (knowledge/ in the memory folder)")).unwrap();
        assert_eq!(json!(words.as_array().unwrap().iter().map(|w| tag_norm(w.as_str().unwrap())).collect::<Vec<_>>()), want[0], "tag_norm");
        _TAG_REGISTRY.lock().unwrap().clear();
        let (k, o) = tag_registry();
        assert_eq!(Value::Object(k), want[1], "tag kinds");
        assert_eq!(Value::Object(o), want[2], "tag aliases");
        let f = facts.as_array().unwrap();
        let s = |v: &Value| v.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
        let p = |v: &Value| v.as_array().unwrap().iter().map(|x| (x[0].as_str().unwrap().to_string(), x[1].as_str().unwrap().to_string())).collect();
        let kf = (s(&f[0]), s(&f[1]), p(&f[2]), p(&f[3]));
        assert_eq!(json!(kb_active(entries.as_array().unwrap(), Some(&kf))), want[3], "kb_active");
    }
}
