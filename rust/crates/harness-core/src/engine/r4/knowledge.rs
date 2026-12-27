// /llm_harness/rust/crates/harness-core/src/engine/r4/knowledge.rs
//! harness.py L22632-22847: the @GIT_* card, @HELP LANGUAGES, and the knowledge library: where it lives, reading its files (cached per folder), linting and the format check after an edit.

use super::layered::py_str;
use super::stubs::{kb_inbox_dir, kb_project_dir, print, working_set_add};
use crate::engine::common::normcase;
use crate::engine::r1::checks::PreImage;
use crate::engine::r1::pyos::{os_path_abspath, os_path_basename, os_path_dirname, os_path_isfile, os_path_join, os_path_splitext};
use crate::engine::r1::{decode_bytes, read_bytes, CODE_EXTS, HDR_PREFIX, HDR_SUFFIX, SELF_PATH};
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

pub const GIT_CARD: &str = concat!(
    "  @GIT_STATUS\n",
    "  @GIT_COMMIT <type(scope): subject>  /<path> per line  @END_GIT_COMMIT   commits exactly those paths (list deleted and renamed-from paths too); the message must be type(scope): subject with a conventional type (feat fix docs refactor perf build test ci chore style revert); an optional .llm_harness/git.json ({\"version\": 1, \"protected\": [...], \"branches\": \"<regex>\", \"header_max\": 100, \"commit_types\": [...]}) refuses commits on protected branches\n",
    "  @GIT_FOLD <n>                                   first git line only: reopens the last n unpushed commits so the @GIT_COMMIT blocks after it re-slice them\n",
    "  @GIT_BRANCH <name> [from <base>]                switches to a branch, or creates it (from <base>, default the current one); refused with local changes, an unfinished git operation, or other chats active in this checkout\n",
    "  @GIT_WORKTREE add <branch> [from <base>] | list | remove <branch or path>   a separate folder per branch (../<project>.<branch>) so chats on different branches never share files; continue there with @WORKSPACE <path>\n",
    "  @GIT_TAG <vX.Y.Z> [| <message>]                 annotated release tag on a clean checkout; git.json may require \"tags_from\": \"main\" (commit must be in main's history) and \"tag_changelog\": true\n",
    "  @GIT_PUSH [<branch> | tag <name>]               publishes the current branch's commits to its upstream (origin the first time), the branch this folder's trust checkpoint started from by its name (such as main; it asks the user in the desk tab), or one tag; never forced, never a protected branch (git.json); a rejected push is reported, not overridden\n",
    "  @GIT_PULL [rebase | merge | --continue | --abort]  fast-forwards a clean checkout to its upstream by default; when diverged, refuses until the user chooses 'rebase' or 'merge', then applies that choice with a backup bookmark, tokens.json parking, and conflict recovery (--continue / --abort)\n",
    "  @GIT_MERGE [<ref> | --continue | --abort]       merges <ref> (default @{u}) into the current branch with a backup bookmark and tokens.json parking; stops cleanly on conflicts listing conflicted files so hunks can resolve them; --continue finishes the merge commit, --abort restores pre-merge state\n",
    "  @GIT_PICK <commit> [<commit> ...] onto <branch>  copies commits onto another branch (or the one checked out here) in a temporary worktree, runs the project's checks there, moves the branch and pushes it; commits it already has are skipped, a conflict changes nothing; onto a protected branch, and in auto-shell, it goes to the desk where the user picks and pushes with one key\n",
    "  @GIT_ACCOUNT [<account> | clear]                lists the accounts signed in for this remote's host (GitHub through Git Credential Manager, else the gh CLI, whose active account is then switched too) and, at a terminal, lets the user press a number to pin one for this project, or A to sign in another account first; '@GIT_ACCOUNT <account>' pins by name, 'clear' removes the pin (kept in this clone's git config, so git stops asking which account)\n",
    "  @GIT_REMOTE [<name> [<url>]]                    lists the remotes, shows one, or adds it / changes its address (an https:// or ssh address with no password or token in it; a remote is never removed or renamed); '@GIT_REMOTE origin <url>' prints the old and the new address, and @GIT_PUSH then publishes there\n",
);

/// @HELP LANGUAGES: what the harness does for each kind of file, generated from the tables the code itself uses so the two cannot disagree.
pub fn print_languages() {
    let mut exts: Vec<&(&str, &str)> = HDR_PREFIX.iter().collect();
    exts.sort_by(|a, b| a.0.cmp(b.0));
    let mut marks: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for (ext, pre) in exts {
        let suf = HDR_SUFFIX.iter().find(|s| s.0 == *ext).map_or(String::new(), |s| format!(" ... {}", s.1.trim()));
        marks.entry(format!("{}{}", pre.trim(), suf)).or_default().push(ext);
    }
    print("\n=== HELP: LANGUAGES ===");
    print("  every file: hunks, text replacements, line edits, scopes, undo and git work byte for byte (BOM and line endings kept)");
    print("  the marker for 'Comment' lines and the first-line header, by extension:");
    for (key, e) in &marks {
        print(&format!("    {:<12} {}", key, e.join(" ")));
    }
    print("  the header goes below a shebang, a Python coding line, an HTML doctype, an XML declaration or PHP's opening tag; other file types (json, md ...) get none");
    print(&format!("  symbols for @SCOPE file#Class.method, @XREF and @PROBE | Unused: {}", CODE_EXTS.join(" ")));
    print("  syntax check with rollback: Python (compile) and Go (gofmt); other languages are not compiled unless you set your own check command (the user's terminal command --check <.ext> <command>); otherwise build or test them with @RUN");
}

pub const KB_FIELDS: &[&str] = &["tags", "symptom", "trap", "fix", "observed", "variables", "verified", "versions", "replaces", "obsolete"];

/// The knowledge library: the 'knowledge' folder next to the running harness.py, the folder workflow_commands.txt was found in (LLM_HARNESS_KNOWLEDGE overrides it for tests).
pub fn knowledge_dir() -> String {
    std::env::var("LLM_HARNESS_KNOWLEDGE").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| os_path_join(&[&crate::engine::r1::consts::RULES_DIR, "knowledge"]))
}

type FolderSig = Vec<(String, u128, u64)>;

/// _KB_FOLDER_CACHE: folder -> (when read, the folder's .txt (name, mtime_ns, size) list, its entries).
pub static _KB_FOLDER_CACHE: LazyLock<Mutex<HashMap<String, (Instant, FolderSig, Vec<Value>)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Forget the knowledge files read in the last 2 seconds, after a write to one of them.
pub fn kb_forget_cache() {
    _KB_FOLDER_CACHE.lock().unwrap().clear();
}

fn folder_sig(folder: &str) -> FolderSig {
    let mut sig: FolderSig = Vec::new();
    if let Ok(rd) = std::fs::read_dir(folder) {
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().to_string();
            if !name.ends_with(".txt") {
                continue;
            }
            if let Ok(md) = ent.metadata() {
                let ns = md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
                sig.push((name, ns, md.len()));
            }
        }
    }
    sig.sort();
    sig
}

/// [{tech, id, file, detect, <fields>}] from the knowledge files. A file may start with '# tech: <name>' (default: the file name) and '# detect: <words>' (how to tell that a project uses the technology, see kb_active); an entry starts with '## <id>' and continues with 'key: value' lines (keys in KB_FIELDS); a line indented by two spaces continues the previous value. The default call adds the entries waiting in the inbox ('@KB add'), except those whose id the library already has.
pub fn kb_entries(folder: Option<&str>) -> Vec<Value> {
    // Comment (perf): owner 2026-12-16: print_footer_body calls kb_entries() up to 12 times per run; caching per folder by (name, mtime_ns, size) eliminates ~140 redundant open()+read() calls per script
    let lib = folder.is_none();
    let folder = folder.filter(|f| !f.is_empty()).map(String::from).unwrap_or_else(knowledge_dir);
    let abs_folder = os_path_abspath(&folder);
    let now_m = Instant::now();
    let cached = _KB_FOLDER_CACHE.lock().unwrap().get(&abs_folder).cloned();
    let mut out: Vec<Value> = match &cached {
        Some(c) if now_m.duration_since(c.0).as_secs_f64() < 2.0 => c.2.clone(),
        _ => {
            let sig = folder_sig(&abs_folder);
            if let Some(c) = cached.as_ref().filter(|c| c.1 == sig) {
                _KB_FOLDER_CACHE.lock().unwrap().insert(abs_folder.clone(), (now_m, sig, c.2.clone()));
                c.2.clone()
            } else {
                let mut out = Vec::new();
                for (name, _, _) in &sig {
                    let Ok(raw) = std::fs::read(os_path_join(&[&abs_folder, name])) else { continue };
                    let text = String::from_utf8_lossy(&raw).replace("\r\n", "\n").replace('\r', "\n");
                    out.extend(kb_parse_text(&text, name));
                }
                _KB_FOLDER_CACHE.lock().unwrap().insert(abs_folder.clone(), (now_m, sig, out.clone()));
                out
            }
        }
    };
    if lib {
        // Comment (invariant): global library lives in llm_harness/knowledge; project-specific knowledge lives tracked in .llm_harness/knowledge; an entry folded into global drops out of project/inbox copies instead of showing twice
        let mut have: HashSet<String> = out.iter().map(|e| py_str(&e["id"])).collect();
        for mut e in kb_entries(Some(&kb_project_dir())) {
            if have.insert(py_str(&e["id"])) {
                e["project"] = json!(true);
                out.push(e);
            }
        }
        for mut e in kb_entries(Some(&kb_inbox_dir())) {
            if !have.contains(&py_str(&e["id"])) {
                e["inbox"] = json!(true);
                out.push(e);
            }
        }
    }
    out
}

fn words(s: &str, lower: bool) -> Vec<String> {
    s.split(',').map(str::trim).filter(|w| !w.is_empty()).map(|w| if lower { w.to_lowercase() } else { w.to_string() }).collect()
}

/// The entries of one knowledge file's text (see kb_entries); name is the file name, the default technology.
pub fn kb_parse_text(text: &str, name: &str) -> Vec<Value> {
    static RES: LazyLock<[Regex; 5]> = LazyLock::new(|| [r"^#\s*tech:\s*(\S.*)$", r"^#\s*detect:\s*(\S.*)$", r"^#\s*(stack|area|workflow):\s*(\S.*)$", r"^##\s+(\S+)\s*$", r"^([a-z-]+):\s*(.*)$"].map(|p| Regex::new(p).unwrap()));
    let mut out: Vec<Value> = Vec::new();
    let mut tech = os_path_splitext(&os_path_basename(name)).0;
    let (mut detect, mut cls, mut cur, mut key): (Vec<String>, Map<String, Value>, Option<usize>, Option<String>) = (Vec::new(), Map::new(), None, None);
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if let Some(m) = RES[0].captures(line) {
            tech = m[1].trim().to_string();
            continue;
        }
        if let Some(m) = RES[1].captures(line) {
            detect = words(&m[1], true);
            continue;
        }
        if let Some(m) = RES[2].captures(line) {
            cls.insert(m[1].to_string(), json!(words(&m[2], false)));
            continue;
        }
        if let Some(m) = RES[3].captures(line) {
            out.push(json!({"tech": tech, "id": &m[1], "file": name, "detect": detect, "cls": cls.clone()}));
            (cur, key) = (Some(out.len() - 1), None);
            continue;
        }
        let Some(ci) = cur else { continue };
        let m = RES[4].captures(line);
        if let Some(m) = m.as_ref().filter(|m| KB_FIELDS.contains(&&m[1])) {
            key = Some(m[1].to_string());
            out[ci][&m[1]] = json!(m[2].trim());
        } else if let Some(k) = key.as_ref().filter(|_| line.starts_with("  ") && !line.trim().is_empty()) {
            let v = format!("{} {}", py_str(&out[ci][k.as_str()]), line.trim());
            out[ci][k.as_str()] = json!(v);
        }
    }
    out
}

/// Problems in a library: an entry without symptom, trap, fix or verified, a repeated id, a replaces or obsolete note that names an id that does not exist.
pub fn kb_lint(entries: &[Value]) -> Vec<String> {
    let mut ids: HashMap<String, usize> = HashMap::new();
    for e in entries {
        *ids.entry(py_str(&e["id"])).or_default() += 1;
    }
    let refs = Regex::new(r"[a-z0-9]+(?:-[a-z0-9]+)+").unwrap();
    let mut bad = Vec::new();
    for e in entries {
        let id = py_str(&e["id"]);
        let miss: Vec<&str> = ["tags", "symptom", "trap", "fix", "verified"].into_iter().filter(|k| !e.get(*k).map_or(false, crate::engine::r1::truthy)).collect();
        if !miss.is_empty() {
            bad.push(format!("{}: missing {}", id, miss.join(", ")));
        }
        if ids[&id] > 1 {
            bad.push(format!("{}: id used {} times", id, ids[&id]));
        }
        let conf = kb_confidence(e);
        if conf.len() > 1 || conf.iter().any(|t| !KB_CONFIDENCE.contains(&t.as_str())) {
            bad.push(format!("{}: confidence tags {} (keep one of {})", id, conf.join(", "), KB_CONFIDENCE.join(", ")));
        }
        for k in ["replaces", "obsolete"] {
            let v = e.get(k).filter(|v| crate::engine::r1::truthy(v)).map_or(String::new(), py_str);
            for r in refs.find_iter(&v) {
                if !ids.contains_key(r.as_str()) {
                    bad.push(format!("{}: {} names an unknown entry {}", id, k, r.as_str()));
                }
            }
        }
    }
    bad
}

pub const KB_CONFIDENCE: &[&str] = &["high-confidence", "medium-confidence", "low-confidence"];
// Comment (constraint): compact_mode_info reads 'host:' and 'mode:' lines from the compactor entries itself, so they are fields there even though @KB never prints them
pub const KB_EXTRA_KEYS: &[&str] = &["host", "mode"];

/// The confidence tags an entry carries (any tag naming confidence).
pub fn kb_confidence(e: &Value) -> Vec<String> {
    let tags = e.get("tags").filter(|v| crate::engine::r1::truthy(v)).map_or(String::new(), py_str);
    tags.split(',').filter(|t| t.to_lowercase().contains("confidence")).map(|t| t.trim().to_lowercase()).collect()
}

/// {id: the raw lines of that entry} of one knowledge file's text, to tell which entries an edit touched (in first-seen order).
pub fn kb_blocks(text: &str) -> Vec<(String, String)> {
    let re = Regex::new(r"^##\s+(\S+)\s*$").unwrap();
    let mut blocks: Vec<(String, String)> = Vec::new();
    let mut cur: Option<usize> = None;
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if let Some(m) = re.captures(line) {
            cur = Some(blocks.iter().position(|b| b.0 == m[1]).unwrap_or_else(|| {
                blocks.push((m[1].to_string(), String::new()));
                blocks.len() - 1
            }));
        } else if let Some(i) = cur {
            blocks[i].1.push_str(line);
            blocks[i].1.push('\n');
        }
    }
    blocks
}

/// Format problems in one knowledge file's text, as '<id>: <problems>': a line the parser drops without a word (an unknown or misspelt field name, a continuation not indented by two spaces), a missing field, and a confidence tag that is missing (strict), repeated or unknown; ids limits it to those entries, such as the ones an edit changed.
pub fn kb_format_problems(text: &str, ids: Option<&[String]>, strict: bool) -> Vec<String> {
    // Comment (decision): the owner asked for a guard against format drift (2026-12-06): kb_parse_text keeps only the KB_FIELDS keys and drops any other line silently, so 'observerd:' or an unindented second line vanished from the library with no sign
    let (head, field) = (Regex::new(r"^##\s+(\S+)\s*$").unwrap(), Regex::new(r"^([A-Za-z][\w -]*):").unwrap());
    let mut dropped: HashMap<String, Vec<String>> = HashMap::new();
    let mut cur: Option<String> = None;
    for (n, line) in text.split('\n').enumerate() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if let Some(m) = head.captures(line) {
            cur = Some(m[1].to_string());
            continue;
        }
        let Some(c) = cur.as_ref() else { continue };
        if line.trim().is_empty() || line.starts_with('#') || line.starts_with("  ") {
            continue;
        }
        let m = field.captures(line);
        if m.as_ref().map_or(false, |m| KB_FIELDS.contains(&&m[1]) || KB_EXTRA_KEYS.contains(&&m[1])) {
            continue;
        }
        let what = if m.is_some() { format!("an unknown field the library ignores (fields: {})", KB_FIELDS.join(", ")) } else { "no field and not indented by two spaces as a continuation, so the library drops it".to_string() };
        dropped.entry(c.clone()).or_default().push(format!("line {} '{}' is {}", n + 1, line.chars().take(40).collect::<String>(), what));
    }
    let need: &[&str] = if strict { &["tags", "symptom", "trap", "fix", "observed", "variables", "verified"] } else { &["tags", "symptom", "trap", "fix", "verified"] };
    let mut out = Vec::new();
    for e in kb_parse_text(text, "knowledge.txt") {
        let id = py_str(&e["id"]);
        if ids.map_or(false, |ids| !ids.contains(&id)) {
            continue;
        }
        let mut probs = dropped.get(&id).cloned().unwrap_or_default();
        let miss: Vec<&str> = need.iter().copied().filter(|k| !e.get(*k).map_or(false, crate::engine::r1::truthy)).collect();
        if !miss.is_empty() {
            probs.push(format!("missing {}", miss.join(", ")));
        }
        let conf = kb_confidence(&e);
        let odd: Vec<&String> = conf.iter().filter(|t| !KB_CONFIDENCE.contains(&t.as_str())).collect();
        if !odd.is_empty() {
            probs.push(format!("unknown confidence tag {} (one of {})", odd.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "), KB_CONFIDENCE.join(", ")));
        }
        if conf.len() > 1 {
            probs.push(format!("{} confidence tags ({}): keep one", conf.len(), conf.join(", ")));
        } else if strict && conf.is_empty() {
            probs.push(format!("no confidence tag (one of {})", KB_CONFIDENCE.join(", ")));
        }
        if !probs.is_empty() {
            out.push(format!("{}: {}", id, probs.join("; ")));
        }
    }
    out
}

/// A change to a knowledge file is checked at once, for the entries it touched, so a dropped line, a missing field or a confidence tag problem shows while the chat can still fix it; nothing is refused.
pub fn report_kb_format(changed: &[String], pre: &HashMap<String, PreImage>, rolled: &HashSet<String>) {
    let kdir = normcase(&os_path_abspath(&knowledge_dir()));
    for rel in changed {
        if rolled.contains(rel) || !rel.to_lowercase().ends_with(".txt") || !os_path_isfile(rel) {
            continue;
        }
        if !(rel.replace('\\', "/").trim_start_matches('/').starts_with("knowledge/") || normcase(&os_path_dirname(&os_path_abspath(rel))) == kdir) {
            continue;
        }
        let new = decode_bytes(&read_bytes(rel).unwrap_or_else(|e| panic!("OSError: {}", e))).0;
        let old: Vec<(String, String)> = pre.get(rel).and_then(|p| p.raw.as_ref()).map_or(Vec::new(), |raw| kb_blocks(&decode_bytes(raw).0));
        let mut ids: Vec<String> = kb_blocks(&new).into_iter().filter(|(k, v)| old.iter().find(|o| o.0 == *k).map(|o| &o.1) != Some(v)).map(|(k, _)| k).collect();
        ids.sort();
        ids.dedup();
        // Comment (decision): an entry this session wrote is knowledge it holds, like one it read with @KB; the owner (2026-12-08) wants both named again at the next full rules print, a refresh or a compaction, and dropped there unless reread
        let _ = working_set_add("kb", &ids);
        let probs = if ids.is_empty() { Vec::new() } else { kb_format_problems(&new, Some(&ids), true) };
        if !probs.is_empty() {
            print(&format!("  [KB FORMAT] /{}: {} -> fix them in this file: the library keeps only the fields {}, each value on its line or continued on lines indented by two spaces", rel, probs.iter().take(6).cloned().collect::<Vec<_>>().join(" | "), KB_FIELDS.join(", ")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn knowledge_parsing_matches_python() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        let kdir = format!("{}/knowledge", root);
        let extra = "# tech: demo\n# detect: Foo, bar\n# stack: rust, py\n## demo-one\ntags: a, high-confidence, Low-Confidence\nsymptom: s\n  more s\nobserverd: typo\nno field here\ntrap: t\nfix: f\nverified: v\nreplaces: demo-two, nope-gone\n## demo-one\ntags: x\n#   detect:   \n## demo-three\n";
        let tmp = std::env::temp_dir().join("r4_kb_extra.txt");
        std::fs::write(&tmp, extra).unwrap();
        let py = format!("import sys, json; sys.path.insert(0, {:?} + '/archive'); import harness as h\nes = h.kb_entries({:?})\nt = open({:?}, encoding='utf-8').read()\nx = h.kb_parse_text(t, 'demo.txt')\nprint(json.dumps([es, h.kb_lint(es + x), x, h.kb_lint(x), h.kb_format_problems(t), h.kb_format_problems(t, ids={{'demo-three'}}, strict=False), list(h.kb_blocks(t).items()), h.GIT_CARD]))", root, kdir, tmp.to_string_lossy());
        let Ok(out) = Command::new("python3").arg("-c").arg(&py).output() else { return };
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let want: Value = serde_json::from_slice(&out.stdout).unwrap();
        let es = kb_entries(Some(&kdir));
        assert_eq!(json!(es), want[0], "kb_entries");
        let x = kb_parse_text(extra, "demo.txt");
        let mut all = es.clone();
        all.extend(x.clone());
        assert_eq!(json!(kb_lint(&all)), want[1], "kb_lint library");
        assert_eq!(json!(x), want[2], "kb_parse_text");
        assert_eq!(json!(kb_lint(&x)), want[3], "kb_lint");
        assert_eq!(json!(kb_format_problems(extra, None, true)), want[4], "kb_format_problems strict");
        assert_eq!(json!(kb_format_problems(extra, Some(&["demo-three".to_string()]), false)), want[5]);
        assert_eq!(json!(kb_blocks(extra)), want[6], "kb_blocks");
        // Comment (decision): harness.py is frozen (N035) and pushes no branch by name, so the @GIT_PUSH line is checked on its own and left out of the parity check
        assert!(GIT_CARD.contains("  @GIT_PUSH [<branch> | tag <name>] "));
        let rest = |t: &str| t.lines().filter(|l| !l.starts_with("  @GIT_PUSH ")).map(String::from).collect::<Vec<_>>();
        assert_eq!(rest(GIT_CARD), rest(want[7].as_str().unwrap()), "GIT_CARD");
    }
}
