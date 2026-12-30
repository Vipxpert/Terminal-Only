// /llm_harness/rust/crates/harness-mcp/src/layers.rs
//! The layered content of one run: `layer_triggers`, `layer_open`, `layer_close` and `brief` (docs/specs/mcp-worker.md, 3.4 and 3.5).
//!
//! The rules folder belongs to its project and is only read. Its three kinds of files (the PLA skill, stack packs and
//! stack knowledge) are turned into layered items on the run's first layer call and kept in `run.state`, with what is open.

use crate::Run;
use layered_content::{check_rule, truthy, RuleSchema};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const SETTINGS_FILE: &str = "run.json";
const ITEMS_FILE: &str = "layers.json";
const OPEN_FILE: &str = "layers_open.json";
const SKILL_FILE: &str = "HALA_PLA_SKILL.md";
const SKILL_ID: &str = "skill";
const CATALOG_FILE: &str = "builtin_catalog.json";
const KNOWLEDGE_SCHEMA: &str = "stack-knowledge/1";

type Pack = Map<String, Value>;

pub fn tools() -> Vec<Value> {
    vec![
        json!({
            "name": "layer_triggers",
            "description": "Lists this run's layers by their conditions only, which of them are open, and any rule file that is broken and left out. Open a layer whose condition holds with layer_open.",
            "inputSchema": object_schema(json!({}), &[]),
        }),
        json!({
            "name": "layer_open",
            "description": "Gives a layer's full text and keeps it open for this run, so brief gives it back after a compaction.",
            "inputSchema": object_schema(json!({
                "id": {"type": "string", "description": "the layer's id, as layer_triggers lists it"},
                "why": {"type": "string", "description": "which of its conditions holds now"}
            }), &["id", "why"]),
        }),
        json!({
            "name": "layer_close",
            "description": "Puts an open layer back, once its condition no longer holds.",
            "inputSchema": object_schema(json!({
                "id": {"type": "string", "description": "the id of an open layer"}
            }), &["id"]),
        }),
        json!({
            "name": "brief",
            "description": "Gives the run's goal, its open layers in full, edit_scope and adjustment_prompt. Call it first, and again whenever the text of the open layers is no longer in your context.",
            "inputSchema": object_schema(json!({}), &[]),
        }),
    ]
}

pub fn call(run: &Run, tool: &str, args: &Value) -> Option<Result<Value, String>> {
    if !matches!(tool, "layer_triggers" | "layer_open" | "layer_close" | "brief") {
        return None;
    }
    // Comment (invariant): every layer call holds the run's layers lock from its first read to its last write, so two
    // calls at once can neither drop a layer the other opened nor both build the run's first snapshot.
    let _lock = match run.lock_for_call("layers") {
        Ok(l) => l,
        Err(e) => return Some(Err(e)),
    };
    let out = match tool {
        "layer_triggers" => triggers(run),
        "layer_open" => open(run, args),
        "layer_close" => close(run, args),
        "brief" => brief(run),
        _ => return None,
    };
    Some(out)
}

fn object_schema(props: Value, required: &[&str]) -> Value {
    json!({"type": "object", "properties": props, "required": required, "additionalProperties": false})
}

struct Settings {
    goal: Value,
    edit_scope: Value,
    adjustment_prompt: Value,
    layers_dir: Option<PathBuf>,
    stack: Option<String>,
    with_repo: bool,
}

// Comment (decision): goal, edit_scope, adjustment_prompt and layers_dir come from RunConfig; "stack" and "repo" are
// not in RunConfig yet (asked of mcpserver-developer), so they are read from the same run.json until they are.
// "repo" says the run has a game repository, which picks guidanceWithRepo over guidanceNoRepo (the spec does not
// say how a run is known to have one); a relative layers_dir is taken from run.state.
fn load_settings(run: &Run) -> Result<Settings, String> {
    let cfg = run.load_config()?;
    let extra: Value = match fs::read_to_string(run.state.join(SETTINGS_FILE)) {
        Ok(text) => serde_json::from_str(&text)
            .map_err(|e| format!("this run's {SETTINGS_FILE} is not valid JSON: {e}"))?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Value::Null,
        Err(e) => return Err(format!("cannot read this run's {SETTINGS_FILE}: {e}")),
    };
    let opt = |s: Option<String>| {
        s.filter(|t| !t.trim().is_empty())
            .map(Value::String)
            .unwrap_or(Value::Null)
    };
    Ok(Settings {
        goal: opt(cfg.goal),
        edit_scope: opt(cfg.edit_scope),
        adjustment_prompt: opt(cfg.adjustment_prompt),
        layers_dir: cfg
            .layers_dir
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| if p.is_absolute() { p } else { run.state.join(p) }),
        stack: extra
            .get("stack")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string),
        with_repo: extra.get("repo").map(truthy).unwrap_or(false),
    })
}

// Comment (invariant): a run keeps what it started with: the folder is read once, on the run's first layer call, and
// every later call is served from run.state, so stacks and knowledge approved meanwhile reach only later runs.
// The open list is written before the items, so saved items always come with an open list.
fn snapshot(run: &Run, s: &Settings) -> Result<Value, String> {
    let path = run.state.join(ITEMS_FILE);
    match fs::read_to_string(&path) {
        Ok(text) => {
            return serde_json::from_str(&text)
                .map_err(|e| format!("this run's saved layers are damaged: {e}"))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("cannot read this run's saved layers: {e}")),
    }
    let (items, broken, left_out) = match &s.layers_dir {
        Some(dir) => read_folder(dir, s),
        None => (Vec::new(), Vec::new(), Vec::new()),
    };
    let open: Vec<String> = items
        .iter()
        .filter(|i| i["kind"] == "skill")
        .filter_map(|i| i["id"].as_str().map(str::to_string))
        .collect();
    let snap = json!({"items": items, "broken": broken, "left_out": left_out});
    write_atomic(&run.state.join(OPEN_FILE), &json!(open))?;
    write_atomic(&path, &snap)?;
    Ok(snap)
}

fn read_folder(dir: &Path, s: &Settings) -> (Vec<Value>, Vec<String>, Vec<String>) {
    let mut items = Vec::new();
    let mut broken = Vec::new();
    let mut left_out = Vec::new();
    if !dir.is_dir() {
        broken.push(format!("the rules folder {} is not there", dir.display()));
        return (items, broken, left_out);
    }
    // Comment (constraint): pla keeps these in its project as src/skills/ and src/stacks/, not in one folder, so the folder given may be the rules folder itself, that project's src/ or the project
    let places = |sub: &str| [dir.to_path_buf(), dir.join(sub), dir.join("src").join(sub)];
    let skill_dir = places("skills").into_iter().find(|p| p.join(SKILL_FILE).is_file());
    let stacks_dir = places("stacks").into_iter().find(|p| p.join(CATALOG_FILE).is_file() || p.join("store").is_dir());
    if skill_dir.is_none() && stacks_dir.is_none() {
        broken.push(format!("the rules folder {} holds no {SKILL_FILE}, {CATALOG_FILE} or store/", dir.display()));
        return (items, broken, left_out);
    }
    let stacks_dir = stacks_dir.unwrap_or_else(|| dir.to_path_buf());
    match read_skill(skill_dir.as_deref().unwrap_or(dir)) {
        Ok(Some(item)) => items.push(item),
        Ok(None) => {}
        Err(e) => {
            broken.push(e);
            left_out.push(SKILL_ID.to_string());
        }
    }
    let mut packs: BTreeMap<String, Pack> = BTreeMap::new();
    let mut knowledge: BTreeMap<String, Pack> = BTreeMap::new();
    read_catalog(&stacks_dir.join(CATALOG_FILE), &mut packs, &mut broken, &mut left_out);
    // Comment (decision): a pack in store/stacks is a newer approval than the built-in one, so it takes its place.
    for f in json_files(&stacks_dir.join("store").join("stacks"), dir, &mut broken) {
        match read_json(&f).and_then(|v| check_pack(&v)) {
            Ok((id, m)) => {
                packs.insert(id, m);
            }
            Err(e) => {
                broken.push(format!("{}: {e}", rel(dir, &f)));
                left_out.push(format!("stack:{}", id_of(&f, "id")));
            }
        }
    }
    for f in json_files(&stacks_dir.join("store").join("knowledge"), dir, &mut broken) {
        match read_json(&f).and_then(|v| check_knowledge(&v)) {
            Ok((id, m)) => {
                if knowledge.contains_key(&id) {
                    broken.push(format!("{}: a second knowledge file of the stack '{id}', left out", rel(dir, &f)));
                } else {
                    knowledge.insert(id, m);
                }
            }
            Err(e) => {
                broken.push(format!("{}: {e}", rel(dir, &f)));
                left_out.push(format!("stack:{}", id_of(&f, "stackId")));
            }
        }
    }
    let ids: BTreeSet<String> = packs.keys().chain(knowledge.keys()).cloned().collect();
    for id in ids {
        items.push(stack_item(&id, packs.get(&id), knowledge.get(&id), s));
    }
    let schema = RuleSchema::unrestricted();
    items.retain(|i| {
        let id = i["id"].as_str().unwrap_or("?");
        let problems = check_rule(&i["rule"], id, &schema);
        if problems.is_empty() {
            true
        } else {
            broken.push(problems.join("; "));
            left_out.push(id.to_string());
            false
        }
    });
    (items, broken, left_out)
}

// Comment (decision): a file that names no id is known by its file name, as store/stacks/<id>.json suggests.
fn id_of(f: &Path, key: &str) -> String {
    read_json(f)
        .ok()
        .and_then(|v| v.get(key).and_then(Value::as_str).map(str::to_string))
        .unwrap_or_else(|| f.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default())
}

fn item(id: &str, kind: &str, when: &str, applies: bool, text: &str) -> Value {
    json!({
        "id": id,
        "kind": kind,
        "when": when,
        "applies": applies,
        "rule": {"layers": [{"id": "when", "text": when}, {"id": "full", "text": text}]}
    })
}

// Comment (decision): the skill shows no description line, so its condition is set here (spec 3.4); its first two
// sections hold for every run, so it applies to every run and starts open.
fn read_skill(dir: &Path) -> Result<Option<Value>, String> {
    let text = match fs::read_to_string(dir.join(SKILL_FILE)) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{SKILL_FILE}: cannot be read: {e}")),
    };
    if text.trim().is_empty() {
        return Err(format!("{SKILL_FILE}: is empty"));
    }
    let heading = text
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with('#'))
        .map(|l| l.trim_start_matches('#').trim().to_string())
        .filter(|h| !h.is_empty());
    let when = match heading {
        Some(h) => format!("every run: {h}"),
        None => "every run".to_string(),
    };
    Ok(Some(item(SKILL_ID, "skill", &when, true, &text)))
}

// Comment (decision): the spec does not give builtin_catalog.json's outer shape, so a list of packs, an object whose
// "stacks" or "packs" list holds them, and an object of packs by id are all taken.
fn read_catalog(path: &Path, packs: &mut BTreeMap<String, Pack>, broken: &mut Vec<String>, left_out: &mut Vec<String>) {
    let v = match fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str::<Value>(&text) {
            Ok(v) => v,
            Err(e) => return broken.push(format!("{CATALOG_FILE}: is not valid JSON: {e}")),
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => return,
        Err(e) => return broken.push(format!("{CATALOG_FILE}: cannot be read: {e}")),
    };
    let list: Vec<Value> = match &v {
        Value::Array(a) => a.clone(),
        Value::Object(m) => match m.get("stacks").or_else(|| m.get("packs")) {
            Some(Value::Array(a)) => a.clone(),
            Some(_) => return broken.push(format!("{CATALOG_FILE}: its stacks are not a list")),
            None => m
                .iter()
                .map(|(k, p)| {
                    let mut p = p.clone();
                    if let Some(o) = p.as_object_mut() {
                        o.entry("id").or_insert_with(|| Value::String(k.clone()));
                    }
                    p
                })
                .collect(),
        },
        _ => return broken.push(format!("{CATALOG_FILE}: is neither a list nor an object of stack packs")),
    };
    for (n, p) in list.iter().enumerate() {
        match check_pack(p) {
            Ok((id, m)) => {
                if packs.contains_key(&id) {
                    broken.push(format!("{CATALOG_FILE}: the stack '{id}' is there twice, the second left out"));
                } else {
                    packs.insert(id, m);
                }
            }
            Err(e) => {
                broken.push(format!("{CATALOG_FILE}, pack {}: {e}", n + 1));
                if let Some(id) = p.get("id").and_then(Value::as_str) {
                    left_out.push(format!("stack:{id}"));
                }
            }
        }
    }
}

fn json_files(dir: &Path, base: &Path, broken: &mut Vec<String>) -> Vec<PathBuf> {
    if !dir.exists() {
        return Vec::new();
    }
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) => {
            broken.push(format!("{}: cannot be listed: {e}", rel(base, dir)));
            return Vec::new();
        }
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    files
}

fn read_json(path: &Path) -> Result<Value, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("cannot be read: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("is not valid JSON: {e}"))
}

fn rel(base: &Path, p: &Path) -> String {
    p.strip_prefix(base).unwrap_or(p).display().to_string().replace('\\', "/")
}

fn need_text(m: &Pack, k: &str) -> Result<String, String> {
    m.get(k)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| format!("needs a non-empty text '{k}'"))
}

fn opt_text(m: &Pack, k: &str) -> Result<(), String> {
    match m.get(k) {
        None | Some(Value::Null) | Some(Value::String(_)) => Ok(()),
        Some(_) => Err(format!("'{k}' must be a text")),
    }
}

fn opt_list(m: &Pack, k: &str) -> Result<(), String> {
    match m.get(k) {
        None | Some(Value::Null) | Some(Value::Array(_)) => Ok(()),
        Some(_) => Err(format!("'{k}' must be a list")),
    }
}

fn opt_text_or_list(m: &Pack, k: &str) -> Result<(), String> {
    match m.get(k) {
        None | Some(Value::Null) | Some(Value::String(_)) | Some(Value::Array(_)) => Ok(()),
        Some(_) => Err(format!("'{k}' must be a text or a list")),
    }
}

fn check_pack(v: &Value) -> Result<(String, Pack), String> {
    let m = v.as_object().ok_or_else(|| "a stack pack must be a JSON object".to_string())?;
    let id = need_text(m, "id")?;
    for k in ["label", "description", "status"] {
        opt_text(m, k)?;
    }
    opt_list(m, "pitfalls")?;
    for k in ["guidanceNoRepo", "guidanceWithRepo"] {
        opt_text_or_list(m, k)?;
    }
    Ok((id, m.clone()))
}

// Comment (decision): the samples name the shape stack-knowledge/1 without saying which key holds it, so "schema" or
// "$schema" is checked when present and a file without either is taken by its fields.
fn check_knowledge(v: &Value) -> Result<(String, Pack), String> {
    let m = v.as_object().ok_or_else(|| "a knowledge file must be a JSON object".to_string())?;
    for k in ["schema", "$schema"] {
        if let Some(s) = m.get(k) {
            if s.as_str() != Some(KNOWLEDGE_SCHEMA) {
                return Err(format!("its {k} is {s}, not {KNOWLEDGE_SCHEMA}"));
            }
        }
    }
    let id = need_text(m, "stackId")?;
    opt_text(m, "updatedAt")?;
    for k in ["pitfalls", "guidanceRules", "appliedRevisionIds"] {
        opt_list(m, k)?;
    }
    Ok((id, m.clone()))
}

fn entry_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Object(m) => ["text", "rule", "title", "summary", "description"]
            .iter()
            .find_map(|k| m.get(*k).and_then(Value::as_str).map(str::to_string))
            .unwrap_or_else(|| v.to_string()),
        other => other.to_string(),
    }
}

fn push_list(parts: &mut Vec<String>, head: &str, v: Option<&Value>) {
    let lines: Vec<String> = match v {
        Some(Value::Array(a)) => a
            .iter()
            .map(entry_text)
            .filter(|t| !t.trim().is_empty())
            .map(|t| format!("- {t}"))
            .collect(),
        Some(Value::String(s)) if !s.trim().is_empty() => vec![s.clone()],
        _ => Vec::new(),
    };
    if !lines.is_empty() {
        parts.push(format!("{head}:\n{}", lines.join("\n")));
    }
}

// Comment (decision): a pack and a knowledge file of the same stack open together (spec 3.4), so they make one item.
fn stack_item(id: &str, pack: Option<&Pack>, know: Option<&Pack>, s: &Settings) -> Value {
    let mut when = format!("the run uses the stack '{id}'");
    let mut parts: Vec<String> = Vec::new();
    if let Some(p) = pack {
        let said: Vec<&str> = ["label", "description"]
            .iter()
            .filter_map(|k| p.get(*k).and_then(Value::as_str))
            .filter(|t| !t.trim().is_empty())
            .collect();
        if !said.is_empty() {
            when.push_str(&format!(" ({})", said.join(": ")));
        }
        push_list(&mut parts, "Pitfalls", p.get("pitfalls"));
        let (key, head) = if s.with_repo {
            ("guidanceWithRepo", "Guidance, with the game's repository")
        } else {
            ("guidanceNoRepo", "Guidance, without a repository")
        };
        push_list(&mut parts, head, p.get(key));
    }
    if let Some(k) = know {
        let head = match k.get("updatedAt").and_then(Value::as_str) {
            Some(u) => format!("Pitfalls from the stack's knowledge (updated {u})"),
            None => "Pitfalls from the stack's knowledge".to_string(),
        };
        push_list(&mut parts, &head, k.get("pitfalls"));
        push_list(&mut parts, "Guidance rules from the stack's knowledge", k.get("guidanceRules"));
    }
    let text = if parts.is_empty() {
        format!("The stack '{id}' has no pitfalls or guidance yet.")
    } else {
        parts.join("\n\n")
    };
    let applies = s.stack.as_deref() == Some(id);
    item(&format!("stack:{id}"), "stack", &when, applies, &text)
}

fn items(snap: &Value) -> &[Value] {
    snap["items"].as_array().map(Vec::as_slice).unwrap_or(&[])
}

fn find<'a>(snap: &'a Value, id: &str) -> Option<&'a Value> {
    items(snap).iter().find(|i| i["id"].as_str() == Some(id))
}

fn full_text(i: &Value) -> &str {
    i["rule"]["layers"][1]["text"].as_str().unwrap_or("")
}

fn load_open(run: &Run) -> Result<Vec<String>, String> {
    match fs::read_to_string(run.state.join(OPEN_FILE)) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("this run's open layers are damaged: {e}")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("cannot read this run's open layers: {e}")),
    }
}

fn write_atomic(path: &Path, v: &Value) -> Result<(), String> {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let text = serde_json::to_string_pretty(v).map_err(|e| format!("cannot save {name}: {e}"))?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("cannot save {name}: {e}"))?;
    }
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let tmp = path.with_file_name(format!("{name}.{}.{nanos}.tmp", std::process::id()));
    fs::write(&tmp, text).map_err(|e| format!("cannot save {name}: {e}"))?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("cannot save {name}: {e}")
    })
}

fn arg(args: &Value, tool: &str, k: &str) -> Result<String, String> {
    args.get(k)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| format!("{tool} needs '{k}'"))
}

fn missing(snap: &Value, id: &str) -> String {
    let left_out = snap["left_out"]
        .as_array()
        .is_some_and(|l| l.iter().any(|x| x.as_str() == Some(id)));
    if left_out {
        format!("there is no layer '{id}': its file is broken and was left out, as layer_triggers says")
    } else {
        format!("there is no layer '{id}'; layer_triggers lists them")
    }
}

fn triggers(run: &Run) -> Result<Value, String> {
    let s = load_settings(run)?;
    let snap = snapshot(run, &s)?;
    let open = load_open(run)?;
    let layers: Vec<Value> = items(&snap)
        .iter()
        .map(|i| {
            let is_open = open.iter().any(|o| i["id"].as_str() == Some(o.as_str()));
            json!({"id": i["id"], "kind": i["kind"], "when": i["when"], "applies": i["applies"], "open": is_open})
        })
        .collect();
    Ok(json!({"layers": layers, "broken": snap["broken"]}))
}

fn open(run: &Run, args: &Value) -> Result<Value, String> {
    let id = arg(args, "layer_open", "id")?;
    let why = arg(args, "layer_open", "why")?;
    let s = load_settings(run)?;
    let snap = snapshot(run, &s)?;
    let Some(item) = find(&snap, &id) else {
        return Err(missing(&snap, &id));
    };
    let mut open = load_open(run)?;
    if !open.contains(&id) {
        open.push(id.clone());
        write_atomic(&run.state.join(OPEN_FILE), &json!(open))?;
    }
    Ok(json!({"id": id, "when": item["when"], "why": why, "text": full_text(item), "open": open}))
}

fn close(run: &Run, args: &Value) -> Result<Value, String> {
    let id = arg(args, "layer_close", "id")?;
    let s = load_settings(run)?;
    snapshot(run, &s)?;
    let mut open = load_open(run)?;
    let Some(pos) = open.iter().position(|o| *o == id) else {
        return Err(format!("the layer '{id}' is not open"));
    };
    open.remove(pos);
    write_atomic(&run.state.join(OPEN_FILE), &json!(open))?;
    Ok(json!({"closed": id, "open": open}))
}

fn brief(run: &Run) -> Result<Value, String> {
    let s = load_settings(run)?;
    let snap = snapshot(run, &s)?;
    let open = load_open(run)?;
    let layers: Vec<Value> = open
        .iter()
        .filter_map(|id| find(&snap, id))
        .map(|i| json!({"id": i["id"], "when": i["when"], "text": full_text(i)}))
        .collect();
    Ok(json!({
        "goal": s.goal,
        "edit_scope": s.edit_scope,
        "adjustment_prompt": s.adjustment_prompt,
        "layers": layers,
        "broken": snap["broken"],
        "jobs": crate::jobs::brief_job_names(run)
    }))
}
