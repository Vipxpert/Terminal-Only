// /llm_harness/rust/crates/harness-core/src/engine/suite_ports_skills.rs
//! Rust unit-test ports of the M-014 suites (skills, skill_install, antigravity_shared_allow,
//! chat_link, ci_wait, menu_reach, agent_allow_match, checkpoint_guard).
//! Shares `super::suite_ports::SERIAL` and always chdirs into temp folders under RAII guards
//! so no `.llm_harness` artifacts ever leak into `rust/crates/harness-core`.

use super::suite_ports::SERIAL;
use crate::engine::common::{load_json, now, pop_capture, push_capture, save_json};
use crate::engine::r1::journal::TEST_ASK_CONSOLE;
use crate::engine::r1::tee::{tee_text, with_output_tee};
use crate::engine::r2::sessions::{ask_chat_link, sessions_path};
use crate::engine::r2::state::file_lock;
use crate::engine::r3::agentrun::{agent_run_args, allow_match};
use crate::engine::r3::trustbits::{checkpoint_commit_refusal, save_trust, trust_key};
use crate::engine::r4::skills::{skills_approve, TEST_SKILL_ANSWER};
use crate::engine::r4::skills_ui::{skill_source_parse, skills_install};
use crate::engine::r4::workspace::enter_workspace;
use crate::engine::r4b::home::{TEST_ASK_LINE_FN, TEST_IS_DIR, UNREACHABLE};
use crate::engine::r4b::install::{install_shipped, push_after_keep, JUST_INSTALLED};
use crate::engine::r4b::mainrun::TRUSTED;
use crate::engine::r4b::menus::menu_projects;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

fn fresh_dir(prefix: &str) -> PathBuf {
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("lh-skills-{prefix}-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let canon = std::fs::canonicalize(&d).unwrap_or(d);
    let s = canon.to_string_lossy().into_owned();
    PathBuf::from(s.strip_prefix(r"\\?\").unwrap_or(&s))
}

struct CwdGuard(PathBuf);
impl CwdGuard {
    fn enter(dir: &Path) -> Self {
        let prev = std::env::current_dir().unwrap();
        std::env::set_current_dir(dir).unwrap();
        Self(prev)
    }
}
impl Drop for CwdGuard {
    fn drop(&mut self) {
        let _ = std::env::set_current_dir(&self.0);
    }
}

struct EnvGuard {
    key: &'static str,
    prev: Option<String>,
}
impl EnvGuard {
    fn set(key: &'static str, val: &str) -> Self {
        let prev = std::env::var(key).ok();
        std::env::set_var(key, val);
        Self { key, prev }
    }
    fn remove(key: &'static str) -> Self {
        let prev = std::env::var(key).ok();
        std::env::remove_var(key);
        Self { key, prev }
    }
}
impl Drop for EnvGuard {
    fn drop(&mut self) {
        match &self.prev {
            Some(v) => std::env::set_var(self.key, v),
            None => std::env::remove_var(self.key),
        }
    }
}

struct HooksGuard;
impl Drop for HooksGuard {
    fn drop(&mut self) {
        *TEST_SKILL_ANSWER.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *TEST_ASK_CONSOLE.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *TEST_ASK_LINE_FN.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *TEST_IS_DIR.lock().unwrap_or_else(|e| e.into_inner()) = None;
        JUST_INSTALLED.lock().unwrap_or_else(|e| e.into_inner()).clear();
        UNREACHABLE.lock().unwrap_or_else(|e| e.into_inner()).clear();
        *TRUSTED.lock().unwrap_or_else(|e| e.into_inner()) = json!({});
    }
}

fn git_run(cwd: &Path, args: &[&str]) -> (i32, String) {
    let mut c = Command::new("git");
    c.args(args).current_dir(cwd);
    for k in ["GIT_AUTHOR_NAME", "GIT_AUTHOR_EMAIL", "GIT_COMMITTER_NAME", "GIT_COMMITTER_EMAIL"] {
        c.env_remove(k);
    }
    let out = c.output().expect("git failed");
    (out.status.code().unwrap_or(1), String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn write_file(path: &Path, text: &str) {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).unwrap();
    }
    std::fs::write(path, text).unwrap();
}

/// tests/skills_test.py (in-process skills_approve checks; subprocess @PLAYBOOK checks stay active in skills_test.py)
#[test]
fn skills_suite() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let _hg = HooksGuard;
    let base = fresh_dir("skills");
    let kdir = base.join("knowledge");
    let ws = base.join("ws");
    let home = base.join("home");
    let hdir = base.join("hskills");
    let pdir = base.join("pskills");
    for d in [&kdir, &ws, &home, &hdir, &pdir] {
        std::fs::create_dir_all(d).unwrap();
    }
    write_file(&kdir.join("tags.list"), "stack python = py | *.py\nworkflow debugging = debug\n");
    assert_eq!(git_run(&ws, &["init", "-q"]).0, 0);

    write_file(&hdir.join("py-debug").join("SKILL.md"), "---\nname: py-debug\ndescription: Use when testing.\nmetadata:\n  terminal-only-tags: python, debug\n---\nDo the thing.\n");
    write_file(&pdir.join("bad-skill").join("SKILL.md"), "---\nname: other\n---\nSee [the guide](references/missing.md).\n");
    write_file(&ws.join(".agents").join("skills").join("proj-flow").join("SKILL.md"), "---\nname: proj-flow\ndescription: Use when testing.\nmetadata:\n  terminal-only-tags: python\n---\nFollow `references/guide.md`.\n");
    write_file(&ws.join(".agents").join("skills").join("proj-flow").join("references").join("guide.md"), "GUIDE TEXT\n");
    write_file(&ws.join(".agents").join("skills").join("proj-flow").join("scripts").join("go.py"), "print(1)\n");

    let _e1 = EnvGuard::set("LLM_HARNESS_HOME", &home.to_string_lossy());
    let _e2 = EnvGuard::set("LLM_HARNESS_KNOWLEDGE", &kdir.to_string_lossy());
    let _e3 = EnvGuard::set("LLM_HARNESS_SKILLS", &hdir.to_string_lossy());
    let _e4 = EnvGuard::set("LLM_HARNESS_PERSONAL_SKILLS", &pdir.to_string_lossy());
    let _cwd = CwdGuard::enter(&ws);
    enter_workspace(Some(&ws.to_string_lossy()));

    let approve = |what: &str, ans: &str| -> (i32, String) {
        let a = ans.to_string();
        *TEST_SKILL_ANSWER.lock().unwrap() = Some(Box::new(move |_| a.clone()));
        push_capture();
        let rc = skills_approve("approve", what);
        (rc, pop_capture())
    };

    let (rc, txt) = approve("proj-flow", "n");
    assert!(rc == 3 && txt.contains("[NOT APPROVED]") && txt.contains("scripts: scripts/go.py"), "no approves nothing: rc={rc} {txt}");

    let (rc, txt) = approve("project", "y");
    assert!(rc == 0 && txt.contains("[APPROVED] proj-flow") && !txt.contains("py-debug"), "project approves only project skills: rc={rc} {txt}");

    let (rc, txt) = approve("all", "y");
    assert!(rc == 0 && !txt.contains("proj-flow (") && txt.contains("py-debug") && txt.contains("bad-skill"), "all asks only unapproved: rc={rc} {txt}");

    // Modify py-debug and verify re-approval reports CHANGED
    let mut cur = std::fs::read_to_string(hdir.join("py-debug").join("SKILL.md")).unwrap();
    cur.push_str("One more step.\n");
    std::fs::write(hdir.join("py-debug").join("SKILL.md"), cur).unwrap();
    let (rc, txt) = approve("py-debug", "y");
    assert!(rc == 0 && txt.contains("CHANGED since you approved it") && txt.contains("changed SKILL.md"), "re-approve names change: rc={rc} {txt}");

    drop(_cwd);
    let _ = std::fs::remove_dir_all(&base);
}

/// tests/skill_install_test.py
#[test]
fn skill_install_suite() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let _hg = HooksGuard;
    let base = fresh_dir("skill-install");
    let src = base.join("src");
    let ws = base.join("ws");
    let home = base.join("home");
    let hdir = base.join("hskills");
    for d in [&src, &ws, &home] {
        std::fs::create_dir_all(d).unwrap();
    }
    assert_eq!(git_run(&src, &["init", "-q"]).0, 0);
    assert_eq!(git_run(&ws, &["init", "-q"]).0, 0);
    write_file(&src.join("LICENSE"), "MIT License\n\nCopyright\n");
    write_file(&src.join("skills").join("alpha").join("SKILL.md"), "---\nname: alpha\ndescription: Alpha steps.\nlicense: Apache-2.0\nmetadata:\n  author: Ann\n---\nALPHA ONE\n");
    write_file(&src.join("skills").join("alpha").join("scripts").join("run.py"), "print(1)\n");
    write_file(&src.join("skills").join("beta").join("SKILL.md"), "---\nname: beta\ndescription: Beta steps.\n---\nBETA\n");
    write_file(&src.join("skills").join("gamma").join("SKILL.md"), "---\nname: gamma\ndescription: Gamma.\n---\nGAMMA FROM SOURCE\n");
    assert_eq!(git_run(&src, &["-c", "user.name=tester", "-c", "user.email=t@x", "add", "-A"]).0, 0);
    assert_eq!(git_run(&src, &["-c", "user.name=tester", "-c", "user.email=t@x", "commit", "-qm", "one"]).0, 0);
    let first = git_run(&src, &["rev-parse", "HEAD"]).1;
    write_file(&src.join("skills").join("alpha").join("SKILL.md"), "---\nname: alpha\ndescription: Alpha steps.\nlicense: Apache-2.0\nmetadata:\n  author: Ann\n---\nALPHA TWO\n");
    assert_eq!(git_run(&src, &["-c", "user.name=tester", "-c", "user.email=t@x", "commit", "-qam", "two"]).0, 0);
    let second = git_run(&src, &["rev-parse", "HEAD"]).1;
    write_file(&hdir.join("gamma").join("SKILL.md"), "---\nname: gamma\ndescription: Mine.\n---\nMY GAMMA\n");

    let _e1 = EnvGuard::set("LLM_HARNESS_HOME", &home.to_string_lossy());
    let _e2 = EnvGuard::set("LLM_HARNESS_SKILLS", &hdir.to_string_lossy());
    let _e3 = EnvGuard::set("LLM_HARNESS_PERSONAL_SKILLS", &base.join("none").to_string_lossy());
    let _e4 = EnvGuard::set("LLM_HARNESS_KNOWLEDGE", &base.join("kb").to_string_lossy());
    let _cwd = CwdGuard::enter(&ws);
    enter_workspace(Some(&ws.to_string_lossy()));

    let install = |source: &str, sub: &str, to: &str, ans: &str| -> (i32, String) {
        let a = ans.to_string();
        *TEST_SKILL_ANSWER.lock().unwrap() = Some(Box::new(move |_| a.clone()));
        push_capture();
        let rc = skills_install(source, sub, to);
        (rc, pop_capture())
    };
    let src_s = src.to_string_lossy().into_owned();

    let (rc, out) = install(&src_s, "", "harness", "n");
    assert!(
        rc == 3 && out.contains("[NOT INSTALLED] nothing changed") && !hdir.join("alpha").exists()
            && out.contains("by Ann") && out.contains("license: Apache-2.0") && out.contains("license: MIT License")
            && out.contains("scripts: scripts/run.py") && out.contains(&format!("at {}", &second[..10])),
        "no installs nothing after showing details: rc={rc} {out}"
    );
    assert!(
        out.contains("gamma: a folder of that name is already in")
            && std::fs::read_to_string(hdir.join("gamma").join("SKILL.md")).unwrap().contains("MY GAMMA"),
        "pre-existing gamma folder left alone"
    );

    let (rc, out) = install(&format!("{src_s}#{first}"), "", "harness", "y");
    let lock = load_json(&hdir.join("skills.lock.json"), json!({}));
    assert!(
        rc == 0 && std::fs::read_to_string(hdir.join("alpha").join("SKILL.md")).unwrap().contains("ALPHA ONE")
            && lock["alpha"]["commit"] == first && lock["alpha"]["author"] == "Ann"
            && lock["alpha"]["license"] == "Apache-2.0" && lock["beta"]["author"] == "tester"
            && lock["beta"]["license"] == "MIT License" && lock["alpha"]["path"] == "skills/alpha",
        "yes installs at pinned commit and writes lock: rc={rc} {out} {lock}"
    );

    let (rc, out) = install(&src_s, "", "harness", "y");
    let lock = load_json(&hdir.join("skills.lock.json"), json!({}));
    assert!(
        rc == 0 && out.contains(&format!("REPLACES the copy installed at {}", &first[..10]))
            && std::fs::read_to_string(hdir.join("alpha").join("SKILL.md")).unwrap().contains("ALPHA TWO")
            && lock["alpha"]["commit"] == second,
        "re-installing replaces copy and updates lock: rc={rc} {out}"
    );

    let (rc, out) = install(&src_s, "skills/beta", "project", "y");
    assert!(
        rc == 0 && ws.join(".agents").join("skills").join("beta").join("SKILL.md").is_file()
            && ws.join(".agents").join("skills").join("skills.lock.json").is_file(),
        "--to project installs into .agents/skills: rc={rc} {out}"
    );

    let (rc, out) = install(&home.to_string_lossy(), "", "harness", "y");
    assert!(rc == 1 && out.contains("no SKILL.md"), "source with no SKILL.md refused: rc={rc} {out}");

    let parsed: Vec<(String, String, String)> = [
        "https://github.com/o/r",
        "https://github.com/o/r.git#v1",
        "https://github.com/o/r/tree/main/skills/x",
        "https://github.com/o/r/tree/main/skills/x#abc123",
        "D:/x/y#dev",
    ]
    .iter()
    .map(|s| skill_source_parse(s))
    .collect();
    assert_eq!(
        parsed,
        vec![
            ("https://github.com/o/r.git".into(), "".into(), "".into()),
            ("https://github.com/o/r.git".into(), "v1".into(), "".into()),
            ("https://github.com/o/r.git".into(), "main".into(), "skills/x".into()),
            ("https://github.com/o/r.git".into(), "abc123".into(), "skills/x".into()),
            ("D:/x/y".into(), "dev".into(), "".into()),
        ]
    );

    drop(_cwd);
    let _ = std::fs::remove_dir_all(&base);
}

/// tests/antigravity_shared_allow_test.py (harness.py-bound install_shipped + file_lock checks)
#[test]
fn antigravity_shared_allow_suite() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
    let names: Vec<String> = install_shipped(root).into_iter().map(|(_, rel)| rel).collect();
    if cfg!(windows) {
        assert!(
            names.iter().any(|n| n == "install_antigravity_hooks.py") && names.iter().any(|n| n == "install_codex_hooks.py"),
            "install_shipped covers Antigravity and Codex installers: {names:?}"
        );
    } else {
        assert!(names.iter().any(|n| n == "run.sh"), "install_shipped includes run.sh on non-Windows: {names:?}");
    }

    let tmp = fresh_dir("agy-lock");
    // Comment (constraint): matches tests/antigravity_shared_allow_test.py's os.name == 'nt' guard: opening a directory triggers PermissionDenied on Windows, while Linux returns EISDIR and retries until the 30s lock timeout
    if cfg!(windows) {
        let t0 = now();
        let res = file_lock(&tmp.to_string_lossy(), "test");
        if let Err(msg) = res {
            assert!(msg.contains("may not write its state folder") && now() - t0 < 5.0, "lock refusal fails fast: {msg}");
        }
    } else {
        let lock_file = tmp.join("state.lock");
        assert!(file_lock(&lock_file.to_string_lossy(), "test").is_ok(), "file_lock acquires a writable lock file");
    }
    let _ = std::fs::remove_dir_all(&tmp);
}

/// tests/chat_link_test.py (in-process ask_chat_link checks; 17 subprocess/PTY checks stay active in chat_link_test.py)
#[test]
fn chat_link_suite() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let _hg = HooksGuard;
    let home = fresh_dir("link-home");
    let ws = fresh_dir("link-ws");
    let _e1 = EnvGuard::set("LLM_HARNESS_HOME", &home.to_string_lossy());
    let _cwd = CwdGuard::enter(&ws);
    enter_workspace(Some(&ws.to_string_lossy()));

    let sp = sessions_path();
    std::fs::create_dir_all(Path::new(&sp).parent().unwrap()).unwrap();
    save_json(
        Path::new(&sp),
        &json!({
            "hosted": {"aim": "h", "host_session_id": "host-abc", "last_active": now()},
            "beta": {"aim": "b", "last_active": now()}
        }),
    )
    .unwrap();

    let asked = Arc::new(Mutex::new(Vec::<String>::new()));
    let a = asked.clone();
    *TEST_ASK_CONSOLE.lock().unwrap() = Some(Box::new(move |prompt| {
        a.lock().unwrap().push(prompt.to_string());
        Some("n".into())
    }));

    ask_chat_link("hosted").unwrap();
    assert!(asked.lock().unwrap().is_empty(), "hosted session is never asked for URL");

    ask_chat_link("beta").unwrap();
    assert_eq!(asked.lock().unwrap().len(), 1, "unhosted session is asked for URL");

    drop(_cwd);
    let _ = std::fs::remove_dir_all(&ws);
    let _ = std::fs::remove_dir_all(&home);
}

/// tests/ci_wait_test.py (in-process push_after_keep + OutputTee check; 17 subprocess/HTTP checks stay active in ci_wait_test.py)
#[test]
fn ci_wait_suite() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let _hg = HooksGuard;
    let base = fresh_dir("ciwait-keep");
    let inst = base.join("inst");
    let ws = base.join("ws");
    std::fs::create_dir_all(&inst).unwrap();
    std::fs::create_dir_all(&ws).unwrap();
    write_file(
        &inst.join("harness.py"),
        "import os, sys\nopen(sys.argv[0] + '.args', 'w').write(' '.join(sys.argv[1:]))\nopen(os.environ['LLM_HARNESS_PUSH_KEPT_OUT'], 'w').write('  [PUSHED] child line\\n')\nsys.exit(0)\n",
    );
    let _cwd = CwdGuard::enter(&ws);
    *JUST_INSTALLED.lock().unwrap() = vec![inst.to_string_lossy().into_owned()];

    let ok_cell = Arc::new(Mutex::new(false));
    let review_cell = Arc::new(Mutex::new(String::new()));
    {
        let oc = ok_cell.clone();
        let rc = review_cell.clone();
        with_output_tee(&move || {
            let ok = push_after_keep();
            *oc.lock().unwrap() = ok;
            *rc.lock().unwrap() = tee_text().unwrap_or_default();
        });
    }
    let ok = *ok_cell.lock().unwrap();
    let review = review_cell.lock().unwrap().clone();
    let asked = std::fs::read_to_string(inst.join("harness.py.args")).unwrap_or_default();
    assert!(review.contains("[PUSHED] child line"), "child push lines join review output: {review}");
    assert!(ok && asked.ends_with("--push-kept") && asked.contains("--workspace"), "push runs in installed harness: ok={ok} asked={asked}");

    drop(_cwd);
    let _ = std::fs::remove_dir_all(&base);
}

/// tests/menu_reach_test.py
#[test]
fn menu_reach_suite() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let _hg = HooksGuard;
    let base = fresh_dir("menu-reach");
    let home = base.join("home");
    let real = base.join("real");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&real).unwrap();
    let slow = base.join("slow-share");
    let gone = base.join("gone");
    let real_s = real.to_string_lossy().into_owned();
    let slow_s = slow.to_string_lossy().into_owned();
    let gone_s = gone.to_string_lossy().into_owned();
    let t = now();
    save_json(
        &home.join("projects.json"),
        &json!({"projects": {
            &real_s: {"last_used": t},
            &slow_s: {"last_used": t - 60.0},
            &gone_s: {"last_used": t - 120.0}
        }}),
    )
    .unwrap();

    let _e1 = EnvGuard::set("LLM_HARNESS_HOME", &home.to_string_lossy());
    let _cwd = CwdGuard::enter(&base);
    UNREACHABLE.lock().unwrap().clear();

    *TEST_IS_DIR.lock().unwrap() = Some(Arc::new(|p: &str| {
        if p.contains("slow-share") {
            std::thread::sleep(std::time::Duration::from_secs(4));
            return true;
        }
        Path::new(p).is_dir()
    }));
    let answers = Arc::new(Mutex::new(vec!["2".to_string(), "q".to_string()]));
    let a = answers.clone();
    *TEST_ASK_LINE_FN.lock().unwrap() = Some(Box::new(move |_| {
        let mut q = a.lock().unwrap();
        if q.is_empty() { None } else { Some(q.remove(0)) }
    }));

    let began = now();
    push_capture();
    let got = menu_projects();
    let out = pop_capture();
    let took = now() - began;

    assert!(took < 5.0 && out.contains(&real_s), "list shows promptly: took={took} out={out}");
    assert!(out.contains(&slow_s) && out.contains("not reachable right now"), "hanging folder listed and marked: {out}");
    assert!(!out.contains(&gone_s), "missing folder left out: {out}");
    assert!(out.contains("does not answer right now") && got.is_none(), "choosing unreachable folder says so: got={got:?} out={out}");

    drop(_cwd);
    let _ = std::fs::remove_dir_all(&base);
}

/// tests/agent_allow_match_test.py (in-process allow_match + agent_run_args checks; CLI subprocess checks stay active in agent_allow_match_test.py)
#[test]
fn agent_allow_match_suite() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let _hg = HooksGuard;
    let home = fresh_dir("allowm-home");
    let ws = fresh_dir("allowm-ws");
    let _e1 = EnvGuard::set("LLM_HARNESS_HOME", &home.to_string_lossy());
    let _cwd = CwdGuard::enter(&ws);

    assert!(allow_match("build *", "build WayText.sln -c Debug"));
    assert!(allow_match("build *", "build"));
    assert!(!allow_match("build *", "run WayText.csproj"));
    assert!(allow_match(r"test( .*)?", "test --no-build") && !allow_match("test", "test x"));
    assert!(allow_match("-V", "-V") && !allow_match("-V", "-V -c x"));

    enter_workspace(Some(&ws.to_string_lossy()));
    *TRUSTED.lock().unwrap() = Value::Null;
    write_file(&ws.join("gradlew"), "");

    let allowed = |c: &str| {
        let (args, reason) = agent_run_args(c);
        args.is_some() || reason.contains("is allowed but was not found")
    };

    for c in [
        "bun install", "deno test -A", "bundle install", "bundle exec rspec spec/a_spec.rb",
        "rake test", "composer install --no-interaction", "phpunit", "dart pub get",
        "flutter build apk --release", "swift build", "cmake --build build --config Release",
        "cmake -S . -B build", "ctest --output-on-failure", "mix test", "dotnet --list-sdks",
        "node --version", "go version", "tsc -p .", "./gradlew build",
        "dotnet build WayText.sln -c Debug", "dotnet test", "npm ci", "npm run build -- --prod",
        "cargo test --release", "go test ./...", "python -m pytest -q tests",
        "pip install -r requirements-dev.txt", "make",
    ] {
        assert!(allowed(c), "default should allow '{c}': {}", agent_run_args(c).1);
    }

    for c in [
        "npm version patch", "bun add evil", "composer require evil", "dart pub add evil",
        "cmake -E rm -rf x", "./other build", "../gradlew build", "./mvnw package",
        "dotnet run", "npm install lodash", "npm exec evil", "pip install -r https://x/r.txt",
        "pip install evil", "cargo build --config build.rustc=evil", "go test -exec evil ./...",
        "python -c print(1)", "make install",
    ] {
        assert!(!allowed(c), "default should refuse '{c}'");
    }

    *TRUSTED.lock().unwrap() = json!({"session": "a"});
    assert!(!allowed("dotnet build"), "trusted chat without sandbox does not get defaults");

    *TRUSTED.lock().unwrap() = Value::Null;
    let allow_p = crate::engine::agent_allow_path();
    std::fs::create_dir_all(Path::new(&allow_p).parent().unwrap()).unwrap();
    save_json(Path::new(&allow_p), &json!({"defaults": false, "entries": []})).unwrap();
    assert!(!allowed("dotnet build"), "defaults off removes built-in defaults");

    drop(_cwd);
    let _ = std::fs::remove_dir_all(&ws);
    let _ = std::fs::remove_dir_all(&home);
}

/// tests/checkpoint_guard_test.py
#[test]
fn checkpoint_guard_suite() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let _hg = HooksGuard;
    let home = fresh_dir("cpguard-home");
    let ws = fresh_dir("cpguard-ws");
    let _e1 = EnvGuard::set("LLM_HARNESS_HOME", &home.to_string_lossy());
    let _cwd = CwdGuard::enter(&ws);

    assert_eq!(git_run(&ws, &["init", "-q", "-b", "main"]).0, 0);
    assert_eq!(git_run(&ws, &["config", "user.email", "t@example.com"]).0, 0);
    assert_eq!(git_run(&ws, &["config", "user.name", "T"]).0, 0);
    write_file(&ws.join("a.txt"), "a\n");
    assert_eq!(git_run(&ws, &["add", "a.txt"]).0, 0);
    assert_eq!(git_run(&ws, &["commit", "-q", "-m", "base"]).0, 0);

    enter_workspace(Some(&ws.to_string_lossy()));
    save_trust(&trust_key(), Some(json!({"session": "i18n", "checkpoint": {"branch": "trust/i18n-1", "base": "main"}})));
    assert!(checkpoint_commit_refusal("tooltips").is_none(), "on main nothing is refused");

    assert_eq!(git_run(&ws, &["checkout", "-q", "-b", "trust/i18n-1"]).0, 0);
    let why = checkpoint_commit_refusal("tooltips").expect("another session refused on checkpoint");
    assert!(
        why.contains("trust/i18n-1") && why.contains("i18n") && why.contains("--trust review") && why.contains("@GIT_WORKTREE"),
        "refusal names branch, chat, review and worktree: {why}"
    );
    assert!(checkpoint_commit_refusal("i18n").is_none(), "trusted session's own commit is not refused");

    drop(_cwd);
    let _ = std::fs::remove_dir_all(&ws);
    let _ = std::fs::remove_dir_all(&home);
}
