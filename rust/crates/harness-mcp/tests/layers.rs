// /llm_harness/rust/crates/harness-mcp/tests/layers.rs
//! layer_triggers, layer_open, layer_close and brief over small made-up samples of the three kinds of rule files.

use harness_mcp::{layers, Run};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct Tmp(PathBuf);

impl Tmp {
    fn new(label: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("harness-mcp-layers-{label}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn rules_folder(base: &Path) -> PathBuf {
    let dir = base.join("rules");
    write(&dir.join("HALA_PLA_SKILL.md"), "# PLA skill\n\n## Contract\nSix methods.\n");
    write(
        &dir.join("builtin_catalog.json"),
        &json!([{
            "id": "phaser", "label": "Phaser 3", "description": "2D games", "status": "approved",
            "qaProfile": "default", "pitfalls": ["Never load assets from a CDN."],
            "guidanceNoRepo": "Write one HTML file.", "guidanceWithRepo": "Change only src/levels."
        }])
        .to_string(),
    );
    write(
        &dir.join("store/knowledge/phaser.json"),
        &json!({
            "schema": "stack-knowledge/1", "stackId": "phaser", "updatedAt": "2026-12-28",
            "pitfalls": [{"text": "Scale mode FIT breaks on resize."}],
            "guidanceRules": ["Keep 60 fps."], "appliedRevisionIds": []
        })
        .to_string(),
    );
    write(
        &dir.join("store/stacks/pixi.json"),
        &json!({"id": "pixi", "label": "PixiJS", "description": "a renderer", "pitfalls": ["Destroy textures."]}).to_string(),
    );
    dir
}

fn settings(repo: bool) -> Value {
    json!({
        "goal": "Revise level 3", "edit_scope": "level_data_only",
        "adjustment_prompt": "Make it easier", "stack": "phaser", "repo": repo
    })
}

fn make_run(base: &Path, id: &str, rules: &Path, mut s: Value) -> Run {
    let root = base.join(id).join("workspace");
    let state = base.join(id).join("state");
    fs::create_dir_all(&root).unwrap();
    s["layers_dir"] = json!(rules.to_str().unwrap());
    write(&state.join("run.json"), &s.to_string());
    Run { id: id.to_string(), root, state }
}

fn ok(run: &Run, tool: &str, args: Value) -> Value {
    layers::call(run, tool, &args).expect("a tool of layers").expect("an answer")
}

fn err(run: &Run, tool: &str, args: Value) -> String {
    layers::call(run, tool, &args).expect("a tool of layers").expect_err("a refusal")
}

fn ids(v: &Value) -> Vec<String> {
    v["layers"].as_array().unwrap().iter().map(|l| l["id"].as_str().unwrap().to_string()).collect()
}

fn listing(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            out.extend(listing(&p));
        } else {
            out.push((p.clone(), fs::read(&p).unwrap()));
        }
    }
    out.sort();
    out
}

#[test]
fn tools_are_the_four_and_others_are_not_ours() {
    let names: Vec<String> = layers::tools().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(names, ["layer_triggers", "layer_open", "layer_close", "brief"]);
    for t in layers::tools() {
        assert_eq!(t["inputSchema"]["type"], "object");
        assert!(t["description"].as_str().is_some_and(|d| !d.is_empty()));
    }
    let tmp = Tmp::new("names");
    let run = make_run(&tmp.0, "r", &rules_folder(&tmp.0), settings(false));
    assert!(layers::call(&run, "probe", &json!({})).is_none());
}

#[test]
fn the_three_kinds_become_items_and_the_folder_is_only_read() {
    let tmp = Tmp::new("kinds");
    let rules = rules_folder(&tmp.0);
    let before = listing(&rules);
    let run = make_run(&tmp.0, "r", &rules, settings(true));
    let t = ok(&run, "layer_triggers", json!({}));
    assert_eq!(ids(&t), ["skill", "stack:phaser", "stack:pixi"]);
    assert_eq!(t["broken"], json!([]));
    let layers = t["layers"].as_array().unwrap();
    assert_eq!(layers[0]["open"], true, "the skill starts open");
    assert_eq!(layers[0]["when"], "every run: PLA skill");
    assert_eq!(layers[1]["applies"], true);
    assert_eq!(layers[1]["open"], false);
    assert!(layers[1]["when"].as_str().unwrap().contains("Phaser 3: 2D games"));
    assert_eq!(layers[2]["applies"], false);
    assert!(layers.iter().all(|l| l.get("rule").is_none() && l.get("text").is_none()), "conditions only");
    assert_eq!(listing(&rules), before);
}

#[test]
fn open_gives_pack_and_knowledge_together_and_close_puts_it_back() {
    let tmp = Tmp::new("open");
    let run = make_run(&tmp.0, "r", &rules_folder(&tmp.0), settings(true));
    let o = ok(&run, "layer_open", json!({"id": "stack:phaser", "why": "the run builds a Phaser game"}));
    let text = o["text"].as_str().unwrap();
    assert!(text.contains("Never load assets from a CDN."));
    assert!(text.contains("Change only src/levels."));
    assert!(!text.contains("Write one HTML file."));
    assert!(text.contains("Scale mode FIT breaks on resize."));
    assert!(text.contains("Keep 60 fps."));
    assert_eq!(o["open"], json!(["skill", "stack:phaser"]));

    let b = ok(&run, "brief", json!({}));
    assert_eq!(b["goal"], "Revise level 3");
    assert_eq!(b["edit_scope"], "level_data_only");
    assert_eq!(b["adjustment_prompt"], "Make it easier");
    assert_eq!(ids(&b), ["skill", "stack:phaser"]);
    assert!(b["layers"][0]["text"].as_str().unwrap().contains("Six methods."));
    assert_eq!(b["layers"][1]["text"].as_str().unwrap(), text);

    let c = ok(&run, "layer_close", json!({"id": "stack:phaser"}));
    assert_eq!(c["open"], json!(["skill"]));
    assert_eq!(ids(&ok(&run, "brief", json!({}))), ["skill"]);
    assert!(err(&run, "layer_close", json!({"id": "stack:phaser"})).contains("not open"));
}

#[test]
fn guidance_without_a_repository() {
    let tmp = Tmp::new("norepo");
    let run = make_run(&tmp.0, "r", &rules_folder(&tmp.0), settings(false));
    let text = ok(&run, "layer_open", json!({"id": "stack:phaser", "why": "x"}))["text"].as_str().unwrap().to_string();
    assert!(text.contains("Write one HTML file."));
    assert!(!text.contains("Change only src/levels."));
}

#[test]
fn refusals_are_plain() {
    let tmp = Tmp::new("refuse");
    let run = make_run(&tmp.0, "r", &rules_folder(&tmp.0), settings(false));
    assert!(err(&run, "layer_open", json!({"id": "stack:phaser"})).contains("why"));
    assert!(err(&run, "layer_open", json!({"id": "stack:nope", "why": "x"})).contains("no layer"));
    assert!(err(&run, "layer_close", json!({})).contains("id"));
}

#[test]
fn a_broken_file_is_named_and_left_out() {
    let tmp = Tmp::new("broken");
    let rules = rules_folder(&tmp.0);
    write(&rules.join("store/knowledge/godot.json"), "{ not json");
    write(&rules.join("store/stacks/three.json"), &json!({"id": "three", "pitfalls": "one text, not a list"}).to_string());
    write(&rules.join("store/knowledge/old.json"), &json!({"schema": "stack-knowledge/0", "stackId": "old"}).to_string());
    let run = make_run(&tmp.0, "r", &rules, settings(false));
    let t = ok(&run, "layer_triggers", json!({}));
    assert_eq!(ids(&t), ["skill", "stack:phaser", "stack:pixi"]);
    let broken: Vec<String> = t["broken"].as_array().unwrap().iter().map(|b| b.as_str().unwrap().to_string()).collect();
    assert_eq!(broken.len(), 3, "{broken:?}");
    assert!(broken.iter().any(|b| b.starts_with("store/knowledge/godot.json: is not valid JSON")));
    assert!(broken.iter().any(|b| b.starts_with("store/stacks/three.json: 'pitfalls' must be a list")));
    assert!(broken.iter().any(|b| b.starts_with("store/knowledge/old.json: its schema")));
    assert!(err(&run, "layer_open", json!({"id": "stack:three", "why": "x"})).contains("broken"));
    assert!(err(&run, "layer_open", json!({"id": "stack:godot", "why": "x"})).contains("broken"));
    let near = err(&run, "layer_open", json!({"id": "stack:o", "why": "x"}));
    assert!(near.contains("no layer") && !near.contains("broken"), "{near}");
}

#[test]
fn layers_opened_at_once_are_all_kept() {
    let tmp = Tmp::new("parallel");
    let rules = rules_folder(&tmp.0);
    let names: Vec<String> = (0..8).map(|n| format!("s{n}")).collect();
    for n in &names {
        write(&rules.join(format!("store/stacks/{n}.json")), &json!({"id": n}).to_string());
    }
    let run = make_run(&tmp.0, "r", &rules, settings(false));
    let start = std::sync::Barrier::new(names.len());
    std::thread::scope(|s| {
        for n in &names {
            let (run, start) = (&run, &start);
            s.spawn(move || {
                start.wait();
                ok(run, "layer_open", json!({"id": format!("stack:{n}"), "why": "x"}));
            });
        }
    });
    let mut open = ids(&ok(&run, "brief", json!({})));
    open.sort();
    let mut want: Vec<String> = names.iter().map(|n| format!("stack:{n}")).collect();
    want.push("skill".to_string());
    want.sort();
    assert_eq!(open, want);
}

#[test]
fn a_run_keeps_what_it_started_with() {
    let tmp = Tmp::new("keep");
    let rules = rules_folder(&tmp.0);
    let run = make_run(&tmp.0, "a", &rules, settings(false));
    let first = ok(&run, "layer_triggers", json!({}));
    let skill_before = ok(&run, "brief", json!({}))["layers"][0]["text"].clone();

    write(&rules.join("HALA_PLA_SKILL.md"), "# PLA skill v2\n\nChanged.\n");
    write(&rules.join("store/stacks/godot.json"), &json!({"id": "godot"}).to_string());

    assert_eq!(ok(&run, "layer_triggers", json!({})), first);
    assert_eq!(ok(&run, "brief", json!({}))["layers"][0]["text"], skill_before);

    let later = make_run(&tmp.0, "b", &rules, settings(false));
    let t = ok(&later, "layer_triggers", json!({}));
    assert_eq!(ids(&t), ["skill", "stack:godot", "stack:phaser", "stack:pixi"]);
    assert!(ok(&later, "brief", json!({}))["layers"][0]["text"].as_str().unwrap().contains("Changed."));
}

#[test]
fn two_runs_keep_their_own_open_layers() {
    let tmp = Tmp::new("two");
    let rules = rules_folder(&tmp.0);
    let a = make_run(&tmp.0, "a", &rules, settings(false));
    let b = make_run(&tmp.0, "b", &rules, settings(false));
    ok(&a, "layer_open", json!({"id": "stack:pixi", "why": "x"}));
    ok(&b, "layer_close", json!({"id": "skill"}));
    assert_eq!(ids(&ok(&a, "brief", json!({}))), ["skill", "stack:pixi"]);
    assert_eq!(ids(&ok(&b, "brief", json!({}))), Vec::<String>::new());
    assert!(a.state.join("layers_open.json").is_file());
    assert!(!a.root.join("layers_open.json").exists(), "nothing is kept in the workspace");
}

#[test]
fn a_project_that_keeps_skills_and_stacks_apart_is_found_and_an_empty_folder_is_said() {
    let tmp = Tmp::new("project-layout");
    let flat = rules_folder(&tmp.0);
    let project = tmp.0.join("project");
    fs::create_dir_all(project.join("src/skills")).unwrap();
    fs::create_dir_all(project.join("src/stacks")).unwrap();
    fs::rename(flat.join("HALA_PLA_SKILL.md"), project.join("src/skills/HALA_PLA_SKILL.md")).unwrap();
    fs::rename(flat.join("builtin_catalog.json"), project.join("src/stacks/builtin_catalog.json")).unwrap();
    fs::rename(flat.join("store"), project.join("src/stacks/store")).unwrap();

    let whole = make_run(&tmp.0, "whole", &project, settings(true));
    let src = make_run(&tmp.0, "src", &project.join("src"), settings(true));
    let found = ids(&ok(&whole, "layer_triggers", json!({})));
    assert!(found.iter().any(|i| i == "skill"), "{found:?}");
    assert!(found.iter().any(|i| i.starts_with("stack:")), "{found:?}");
    assert_eq!(found, ids(&ok(&src, "layer_triggers", json!({}))));

    let nothing = make_run(&tmp.0, "nothing", &flat, settings(true));
    let said = ok(&nothing, "layer_triggers", json!({})).to_string();
    assert!(said.contains("holds no HALA_PLA_SKILL.md"), "{said}");
}

#[test]
fn a_catalog_as_an_object_of_packs() {
    let tmp = Tmp::new("catobj");
    let rules = tmp.0.join("rules");
    write(&rules.join("builtin_catalog.json"), &json!({"stacks": [{"id": "phaser"}, {"id": "phaser"}]}).to_string());
    let run = make_run(&tmp.0, "r", &rules, settings(false));
    let t = ok(&run, "layer_triggers", json!({}));
    assert_eq!(ids(&t), ["stack:phaser"]);
    assert_eq!(t["broken"].as_array().unwrap().len(), 1);
}
