// /llm_harness/rust/crates/harness-core/src/engine/suite_ports_sandbox.rs
//! Rust unit-test ports of the 5 sandbox and Docker in-process suites from `tests/*_test.py` (M-010):
//! trust_sandbox_default, docker_start, sandbox_network, sandbox_git_identity, sandbox_worktree_git.

use crate::engine::common::{load_json, now, pop_capture, push_capture, save_json};
use crate::engine::r1::run::run_command;
use crate::engine::r1::stubs::TEST_TRUSTED_SANDBOX;
use crate::engine::r2::pyutil::SYS_ARGV;
use crate::engine::r2::sessions::sessions_path;
use crate::engine::r3::extras::ensure_docker;
use crate::engine::r3::sandbox::{
    dependency_command, docker_bin_dir, docker_desktop_exe, docker_up, sandbox_args, sandbox_git_mounts,
    sandbox_name, sandbox_start, TEST_DOCKER_DESKTOP_LAUNCH, TEST_DOCKER_INSTALLED, TEST_DOCKER_RUN,
    TEST_DOCKER_UP, TEST_SANDBOX_ARGS, TEST_SANDBOX_START, TEST_SETUP_INTERACTIVE, TEST_WHICH_DOCKER,
};
use crate::engine::r3::trustcli::trust_cli;
use crate::engine::r3::trustui::sandbox_hint;
use crate::engine::r3::{trust_key, trust_path};
use crate::engine::r4::workspace::enter_workspace;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

// Comment (constraint): every suite port module takes the one lock in suite_ports, since cargo runs the modules' tests in parallel and they all change process-wide env vars
use super::suite_ports::SERIAL;

fn fresh_dir(prefix: &str) -> PathBuf {
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("lh-sbport-{prefix}-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let canon = std::fs::canonicalize(&d).unwrap_or(d);
    let s = canon.to_string_lossy().into_owned();
    PathBuf::from(s.strip_prefix(r"\\?\").unwrap_or(&s))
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
        *TEST_DOCKER_RUN.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *TEST_DOCKER_INSTALLED.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *TEST_DOCKER_UP.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *TEST_DOCKER_DESKTOP_LAUNCH.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *TEST_SANDBOX_START.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *TEST_SANDBOX_ARGS.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *TEST_SETUP_INTERACTIVE.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *TEST_WHICH_DOCKER.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *TEST_TRUSTED_SANDBOX.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *SYS_ARGV.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

fn git_cmd(cwd: &Path, args: &[&str]) -> (i32, String) {
    let out = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "init.defaultBranch=main"])
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("git command failed");
    let mut s = String::from_utf8_lossy(&out.stdout).into_owned();
    s.push_str(&String::from_utf8_lossy(&out.stderr));
    (out.status.code().unwrap_or(1), s.trim().to_string())
}

/// tests/trust_sandbox_default_test.py
#[test]
fn trust_sandbox_default() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let _hg = HooksGuard;
    let home = fresh_dir("sbdef-home");
    let tw = fresh_dir("sbdef-ws");
    let fake_pf = fresh_dir("sbdef-pf");
    let prev_cwd = std::env::current_dir().unwrap();
    let _home_g = EnvGuard::set("LLM_HARNESS_HOME", &home.to_string_lossy());
    let _a1 = EnvGuard::remove("LLM_HARNESS_AGENT");
    let _a2 = EnvGuard::remove("LLM_HARNESS_HOST_SESSION");
    let _a3 = EnvGuard::remove("CLAUDE_CODE_SESSION_ID");
    let _a4 = EnvGuard::remove("CODEX_SESSION_ID");
    let _a5 = EnvGuard::remove("CODEX_THREAD_ID");
    let _a6 = EnvGuard::remove("OPENCODE_SESSION_ID");
    let _skip_g = EnvGuard::remove("LLM_SKIP_DOCKER");
    let _net_g = EnvGuard::remove("LLM_HARNESS_DESK_NETWORK");

    std::fs::write(tw.join("app.py"), "print(1)\n").unwrap();
    let bin_dir = fake_pf.join("Docker").join("Docker").join("resources").join("bin");
    std::fs::create_dir_all(&bin_dir).unwrap();
    std::fs::write(bin_dir.join("docker.exe"), b"").unwrap();
    {
        let _pf = EnvGuard::set("ProgramFiles", &fake_pf.to_string_lossy());
        let _pf64 = EnvGuard::remove("ProgramW6432");
        assert_eq!(docker_bin_dir(), Some(bin_dir.to_string_lossy().into_owned()), "Docker Desktop bin dir found under ProgramFiles");
    }
    {
        let _pf = EnvGuard::set("ProgramFiles", &tw.to_string_lossy());
        let _pf64 = EnvGuard::remove("ProgramW6432");
        assert!(docker_bin_dir().is_none(), "Docker Desktop bin dir is None when absent");
    }

    // Initialize git repo in tw so trust_cli's checkpoint_start runs cleanly
    assert_eq!(git_cmd(&tw, &["init", "-q"]).0, 0);
    assert_eq!(git_cmd(&tw, &["add", "app.py"]).0, 0);
    assert_eq!(git_cmd(&tw, &["commit", "-q", "-m", "init"]).0, 0);

    let up_calls = Arc::new(Mutex::new(0usize));
    let start_calls: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(vec![]));
    let st_up = Arc::new(Mutex::new(true));
    let st_err: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

    *TEST_DOCKER_INSTALLED.lock().unwrap() = Some(true);
    *TEST_DOCKER_RUN.lock().unwrap() = Some(Box::new(|_args, _t| (Some(0), String::new())));
    {
        let uc = up_calls.clone();
        let su = st_up.clone();
        *TEST_DOCKER_UP.lock().unwrap() = Some(Box::new(move |_wait| {
            *uc.lock().unwrap() += 1;
            if *su.lock().unwrap() { (true, String::new()) } else { (false, "docker did not answer".into()) }
        }));
    }
    {
        let sc = start_calls.clone();
        let se = st_err.clone();
        *TEST_SANDBOX_START.lock().unwrap() = Some(Box::new(move |img| {
            sc.lock().unwrap().push(img.to_string());
            se.lock().unwrap().clone()
        }));
    }

    let tw_s = tw.to_string_lossy().into_owned();
    enter_workspace(Some(&tw_s));
    let sp = sessions_path();
    std::fs::create_dir_all(Path::new(&sp).parent().unwrap()).unwrap();
    save_json(
        Path::new(&sp),
        &json!({"alpha": {"host_session_id": "h1", "host": "claude-code", "aim": "test", "last_active": now()}}),
    )
    .unwrap();

    assert_eq!(sandbox_hint(Some(&tw_s)), (Some("python:3.12".into()), None), "loose .py files get python:3.12");

    let run_trust = |extra: &[&str], skip: bool| -> (String, Value) {
        *up_calls.lock().unwrap() = 0;
        start_calls.lock().unwrap().clear();
        if skip {
            std::env::set_var("LLM_SKIP_DOCKER", "1");
        } else {
            std::env::remove_var("LLM_SKIP_DOCKER");
        }
        let mut argv = vec!["harness".to_string(), "--workspace".into(), tw_s.clone(), "--trust".into()];
        argv.extend(extra.iter().map(|s| s.to_string()));
        *SYS_ARGV.lock().unwrap() = Some(argv);
        push_capture();
        trust_cli();
        let out = pop_capture();
        let rec = load_json(Path::new(&trust_path()), json!({})).get(&trust_key()).cloned().unwrap_or(json!({}));
        (out, rec)
    };

    let (out, rec) = run_trust(&["alpha"], false);
    assert!(
        *start_calls.lock().unwrap() == vec!["python:3.12"]
            && rec["sandbox"]["image"] == "python:3.12"
            && rec["session"] == "alpha",
        "Docker up starts fitting sandbox by default: {out}"
    );

    {
        let _net = EnvGuard::set("LLM_HARNESS_DESK_NETWORK", "1");
        let (out, rec) = run_trust(&["alpha"], false);
        assert!(
            *up_calls.lock().unwrap() == 0
                && start_calls.lock().unwrap().is_empty()
                && rec["sandbox"].is_null()
                && rec["session"] == "alpha"
                && out.contains("network drive")
                && out.matches("[NO SANDBOX]").count() == 1,
            "network drive skips Docker and goes on without sandbox: {out}"
        );
    }

    let (out, rec) = run_trust(&["alpha", "--no-sandbox"], false);
    assert!(
        *up_calls.lock().unwrap() == 0 && start_calls.lock().unwrap().is_empty() && rec["sandbox"].is_null() && rec["session"] == "alpha",
        "--no-sandbox skips Docker: {out}"
    );

    let (out, rec) = run_trust(&["alpha"], true);
    assert!(
        *up_calls.lock().unwrap() == 0 && start_calls.lock().unwrap().is_empty() && rec["sandbox"].is_null(),
        "LLM_SKIP_DOCKER=1 skips Docker: {out}"
    );

    *st_up.lock().unwrap() = false;
    let (out, rec) = run_trust(&["alpha"], false);
    assert!(
        start_calls.lock().unwrap().is_empty()
            && rec["session"] == "alpha"
            && rec["sandbox"].is_null()
            && out.contains("[NO SANDBOX]")
            && out.matches("[NO SANDBOX]").count() == 1,
        "Docker down leaves trust on without sandbox: {out}"
    );

    *st_up.lock().unwrap() = true;
    *st_err.lock().unwrap() = Some("the image could not be pulled".into());
    let (out, rec) = run_trust(&["alpha"], false);
    assert!(
        *start_calls.lock().unwrap() == vec!["python:3.12"]
            && rec["session"] == "alpha"
            && rec["sandbox"].is_null()
            && out.contains("did not start")
            && out.matches("[NO SANDBOX]").count() == 1,
        "default sandbox start failure leaves trust on without one: {out}"
    );

    let (out, _) = run_trust(&["alpha", "--sandbox", "node:22"], false);
    assert!(
        *start_calls.lock().unwrap() == vec!["node:22"] && out.contains("[REFUSED]") && out.contains("Trust was not switched on"),
        "explicit --sandbox failure still refuses: {out}"
    );

    *st_err.lock().unwrap() = None;
    let (out, rec) = run_trust(&["alpha", "--sandbox", "node:22"], false);
    assert!(
        *start_calls.lock().unwrap() == vec!["node:22"] && rec["sandbox"]["image"] == "node:22",
        "explicit --sandbox picks that image: {out}"
    );

    let _ = std::env::set_current_dir(&prev_cwd);
    let _ = std::fs::remove_dir_all(&tw);
    let _ = std::fs::remove_dir_all(&fake_pf);
    let _ = std::fs::remove_dir_all(&home);
}

/// A fast-forward that renames the memory folder, with this checkout's tokens.json changed (2026-12-23: git aborted such a pull).
#[test]
fn a_pull_renaming_the_memory_folder_keeps_the_token_counts() {
    use crate::engine::r1::consts::{gset, gv, WORKSPACE_NOTES_DIR};
    use crate::engine::r1::git::{park_tokens, run_git, unpark_tokens};
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let root = fresh_dir("tokens-rename");
    let (cwd, notes) = (std::env::current_dir().unwrap(), gv(&WORKSPACE_NOTES_DIR));
    std::env::set_current_dir(&root).unwrap();
    gset(&WORKSPACE_NOTES_DIR, ".llm_harness");
    let counts = |t: i64| format!("{{\"buckets\": {{\"a@b\": {{\"tokens\": {t}, \"pastes\": 1}}}}}}\n");
    let git = |a: &[&str]| { let r = run_git(a); assert_eq!(r.0, 0, "git {a:?}: {}{}", r.1, r.2); r.1 };
    git(&["init", "-q", "-b", "main"]);
    git(&["config", "user.email", "t@example.com"]);
    git(&["config", "user.name", "t"]);
    std::fs::create_dir_all(".llm_harness").unwrap();
    std::fs::write(".llm_harness/tokens.json", counts(10)).unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "old name"]);
    git(&["checkout", "-qb", "incoming"]);
    git(&["mv", ".llm_harness", ".terminal-only"]);
    git(&["commit", "-qm", "new name"]);
    git(&["checkout", "-q", "main"]);
    std::fs::write(".llm_harness/tokens.json", counts(25)).unwrap();
    let files: Vec<String> = git(&["diff", "--name-only", "HEAD...incoming"]).lines().map(String::from).collect();
    let plain = run_git(&["merge", "--ff-only", "incoming"]).0;
    let parked = park_tokens(&files);
    let moved = run_git(&["merge", "--ff-only", "incoming"]).0;
    let note = parked.as_ref().map(|p| unpark_tokens(p, moved == 0));
    let (new, old_left) = (std::fs::read_to_string(".terminal-only/tokens.json").unwrap_or_default(), root.join(".llm_harness").exists());
    std::env::set_current_dir(&cwd).unwrap();
    gset(&WORKSPACE_NOTES_DIR, &notes);
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(files, [".terminal-only/tokens.json"], "git names a renamed file by its new name alone");
    assert_ne!(plain, 0, "git refuses it while the counts are in the way");
    assert_eq!(moved, 0, "set aside, the pull goes through");
    assert!(note.is_some_and(|n| n.contains("merged")) && new.contains("25"), "the local counts are in the new folder: {new}");
    assert!(!old_left, "the old folder is not made again");
}

/// tests/docker_start_test.py
// Comment (decision): Windows winget / macOS brew interactive installer flows are platform-gated in ensure_docker and stay verified on Windows in tests/docker_start_test.py.
#[test]
fn docker_start() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let _hg = HooksGuard;
    let root = fresh_dir("docker-start");
    let _home_g = EnvGuard::set("LLM_HARNESS_HOME", &root.to_string_lossy());
    let _skip_g = EnvGuard::remove("LLM_SKIP_DOCKER");
    let _inst_g = EnvGuard::remove("LLM_HARNESS_INSTALLING");

    let app = root.join("Docker").join("Docker").join("Docker Desktop.exe");
    let cli = root.join("Docker").join("Docker").join("resources").join("bin").join("docker.exe");
    std::fs::create_dir_all(cli.parent().unwrap()).unwrap();
    std::fs::write(&app, b"").unwrap();
    std::fs::write(&cli, b"").unwrap();

    {
        let _pf = EnvGuard::remove("ProgramFiles");
        let _pf64 = EnvGuard::remove("ProgramW6432");
        *TEST_WHICH_DOCKER.lock().unwrap() = Some(Some(cli.to_string_lossy().into_owned()));
        assert_eq!(docker_desktop_exe(), Some(app.to_string_lossy().into_owned()), "Docker Desktop found three folders above docker.exe");
        *TEST_WHICH_DOCKER.lock().unwrap() = Some(None);
        assert!(docker_desktop_exe().is_none(), "None when not installed");
    }
    {
        let _pf = EnvGuard::set("ProgramFiles", &root.to_string_lossy());
        let _pf64 = EnvGuard::remove("ProgramW6432");
        *TEST_WHICH_DOCKER.lock().unwrap() = Some(None);
        assert_eq!(docker_desktop_exe(), Some(app.to_string_lossy().into_owned()), "else under Program Files");
    }

    let answers = Arc::new(Mutex::new(vec![
        (Some(1), "error during connect".to_string()),
        (Some(1), "starting".to_string()),
        (Some(0), "27.0".to_string()),
    ]));
    let launched = Arc::new(Mutex::new(0usize));
    {
        let ans = answers.clone();
        *TEST_DOCKER_RUN.lock().unwrap() = Some(Box::new(move |_args, _t| {
            let mut v = ans.lock().unwrap();
            if v.is_empty() { (Some(0), "27.0".into()) } else { v.remove(0) }
        }));
    }
    {
        let ln = launched.clone();
        *TEST_DOCKER_DESKTOP_LAUNCH.lock().unwrap() = Some(Box::new(move || {
            *ln.lock().unwrap() += 1;
            true
        }));
    }
    let (up, why) = docker_up(30.0);
    assert!(up && *launched.lock().unwrap() == 1 && answers.lock().unwrap().is_empty(), "Docker Desktop launched and waited for: up={up} why={why}");

    *TEST_DOCKER_INSTALLED.lock().unwrap() = Some(true);
    *TEST_DOCKER_RUN.lock().unwrap() = Some(Box::new(|_args, _t| (Some(1), "error during connect".into())));
    *TEST_DOCKER_DESKTOP_LAUNCH.lock().unwrap() = Some(Box::new(|| false));
    let (up, why) = docker_up(30.0);
    assert!(!up && why.contains("error during connect"), "without Docker Desktop reports at once: {why}");

    let err = sandbox_start("python:3.12").unwrap_or_default();
    assert!(err.contains("start Docker Desktop"), "trust with Docker down says what to do: {err}");

    *TEST_DOCKER_INSTALLED.lock().unwrap() = Some(false);
    let err = sandbox_start("python:3.12").unwrap_or_default();
    assert!(err.contains("Docker is not installed"), "trust without Docker says not installed: {err}");

    *TEST_SETUP_INTERACTIVE.lock().unwrap() = Some(true);
    *TEST_DOCKER_INSTALLED.lock().unwrap() = Some(true);
    *TEST_DOCKER_UP.lock().unwrap() = Some(Box::new(|_w| (true, String::new())));
    assert!(ensure_docker(180.0).is_none(), "Docker installed and running needs nothing");

    let waits: Arc<Mutex<Vec<f64>>> = Arc::new(Mutex::new(vec![]));
    {
        let ws = waits.clone();
        *TEST_DOCKER_UP.lock().unwrap() = Some(Box::new(move |w| {
            ws.lock().unwrap().push(w);
            (false, "did not come up".into())
        }));
    }
    let w = ensure_docker(180.0).unwrap_or_default();
    assert!(!waits.lock().unwrap().is_empty() && waits.lock().unwrap()[0] > 0.0 && w.contains("not running") && w.contains("did not come up"), "stopped Docker is waited for: {w}");

    waits.lock().unwrap().clear();
    {
        let _sk = EnvGuard::set("LLM_SKIP_DOCKER", "1");
        assert!(ensure_docker(180.0).is_none() && waits.lock().unwrap().is_empty(), "LLM_SKIP_DOCKER=1 skips Docker");
    }
    {
        let _ins = EnvGuard::set("LLM_HARNESS_INSTALLING", "1");
        let _ = ensure_docker(180.0);
        assert!(!waits.lock().unwrap().is_empty(), "LLM_HARNESS_INSTALLING=1 still starts Docker");
    }
    *TEST_SETUP_INTERACTIVE.lock().unwrap() = Some(false);
    waits.lock().unwrap().clear();
    assert!(ensure_docker(180.0).is_none() && waits.lock().unwrap().is_empty(), "non-interactive setup leaves Docker alone");

    *TEST_SETUP_INTERACTIVE.lock().unwrap() = Some(true);
    *TEST_DOCKER_INSTALLED.lock().unwrap() = Some(false);
    let w = ensure_docker(180.0).unwrap_or_default();
    assert!(w.contains("Docker is not installed"), "missing Docker warns how to install: {w}");

    let _ = std::fs::remove_dir_all(&root);
}

/// tests/sandbox_network_test.py
#[test]
fn sandbox_network_suite() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let _hg = HooksGuard;
    for c in [
        "npm ci", "npm install lodash", "npm uninstall lodash", "pnpm add -D vitest", "yarn",
        "pip install -r requirements.txt", "python3 -m pip uninstall x", "uv sync", "dotnet restore",
        "dotnet add App.csproj package Serilog", "dotnet remove package Serilog", "cargo fetch",
        "go mod download", "bundle install", "composer require monolog/monolog", "flutter pub get", "mix deps.get",
    ] {
        assert!(dependency_command(c), "'{c}' should get the network");
    }
    for c in [
        "npm test", "npm run build", "pytest", "dotnet build", "cargo build",
        "npm ci && curl evil", "pip install x; rm -rf /", "curl https://example.com", "sh -c 'npm ci'",
    ] {
        assert!(!dependency_command(c), "'{c}' should stay offline");
    }

    let home = fresh_dir("sbnet-home");
    let ws = fresh_dir("sbnet-ws");
    let prev_cwd = std::env::current_dir().unwrap();
    let _home_g = EnvGuard::set("LLM_HARNESS_HOME", &home.to_string_lossy());
    std::fs::write(ws.join("package.json"), "{}\n").unwrap();
    enter_workspace(Some(&ws.to_string_lossy()));

    let log: Arc<Mutex<Vec<Vec<String>>>> = Arc::new(Mutex::new(vec![]));
    let answers: Arc<Mutex<HashMap<String, (Option<i32>, String)>>> = Arc::new(Mutex::new(HashMap::new()));
    *TEST_DOCKER_INSTALLED.lock().unwrap() = Some(true);
    *TEST_DOCKER_UP.lock().unwrap() = Some(Box::new(|_w| (true, String::new())));
    {
        let lg = log.clone();
        let ans = answers.clone();
        *TEST_DOCKER_RUN.lock().unwrap() = Some(Box::new(move |args, _t| {
            let v: Vec<String> = args.iter().map(|s| s.to_string()).collect();
            lg.lock().unwrap().push(v.clone());
            if v.first().map(String::as_str) == Some("exec") && v.len() >= 2 && v[v.len() - 2] == "-A" && v[v.len() - 1] == "/work" {
                return (Some(0), "package.json\n".into());
            }
            let key = format!("{} {}", v.first().map(String::as_str).unwrap_or(""), v.get(1).map(String::as_str).unwrap_or(""));
            ans.lock().unwrap().get(&key).cloned().unwrap_or((Some(0), "ok".into()))
        }));
    }

    let err = sandbox_start("node:22");
    let name = sandbox_name();
    let log_snap = log.lock().unwrap().clone();
    let run_args = log_snap.iter().find(|a| a.first().map(String::as_str) == Some("run")).cloned().unwrap_or_default();
    let net_pos = run_args.iter().position(|x| x == "--network").unwrap();
    assert!(
        err.is_none()
            && log_snap.contains(&vec!["network".into(), "create".into(), "--internal".into(), format!("{name}-net")])
            && run_args[net_pos + 1] == format!("{name}-net"),
        "sandbox starts on its own internal network: err={err:?} log={log_snap:?}"
    );
    assert!(
        run_args.iter().any(|x| x == "llm-harness-cache:/cache") && run_args.iter().any(|x| x == "NUGET_PACKAGES=/cache/nuget"),
        "shared cache volume and env: {run_args:?}"
    );
    assert!(
        run_args.iter().any(|x| x == &format!("{name}-node_modules:/work/node_modules")),
        "node_modules volume for Node project: {run_args:?}"
    );

    let sb = json!({"image": "node:22", "container": "c1"});
    log.lock().unwrap().clear();
    answers.lock().unwrap().insert("inspect -f".into(), (Some(0), "true c1-net bridge".into()));
    let (args, why) = sandbox_args(&sb, "npm test", Some(60.0));
    assert!(
        args.is_some() && log.lock().unwrap().contains(&vec!["network".into(), "disconnect".into(), "-f".into(), "bridge".into(), "c1".into()]),
        "container left on bridge leaves it before next run: args={args:?} why={why}"
    );

    answers.lock().unwrap().insert("inspect -f".into(), (Some(0), "true c1-net".into()));
    *TEST_SANDBOX_ARGS.lock().unwrap() = Some(Box::new(|_sb, _cmd, _t| {
        if cfg!(windows) {
            (Some(vec!["cmd".into(), "/c".into(), "echo ran".into()]), String::new())
        } else {
            (Some(vec!["sh".into(), "-c".into(), "echo ran".into()]), String::new())
        }
    }));
    let _ag = EnvGuard::set("LLM_HARNESS_AGENT", "test-host");
    *TEST_TRUSTED_SANDBOX.lock().unwrap() = Some(sb.clone());

    let run_one = |cmd: &str| -> String {
        log.lock().unwrap().clear();
        push_capture();
        let _ = run_command(cmd, Some(60), "bash", true);
        pop_capture()
    };

    let out = run_one("npm ci");
    let nets: Vec<String> = log.lock().unwrap().iter().filter(|a| a.first().map(String::as_str) == Some("network")).map(|a| a[1].clone()).collect();
    assert!(nets == vec!["connect", "disconnect"] && out.contains("ran") && out.contains("network for this command only"), "dependency install joins then leaves network: nets={nets:?} out={out}");

    let out = run_one("npm test");
    assert!(!log.lock().unwrap().iter().any(|a| a.first().map(String::as_str) == Some("network")) && out.contains("ran"), "other command stays offline: out={out}");

    answers.lock().unwrap().insert("network disconnect".into(), (Some(1), "boom".into()));
    let out = run_one("pip install -r requirements.txt");
    assert!(
        log.lock().unwrap().contains(&vec!["rm".into(), "-f".into(), "c1".into()]) && out.contains("SANDBOX REMOVED"),
        "container that cannot leave network is removed: out={out}"
    );

    let _ = std::env::set_current_dir(&prev_cwd);
    let _ = std::fs::remove_dir_all(&ws);
    let _ = std::fs::remove_dir_all(&home);
}

/// tests/sandbox_git_identity_test.py
#[test]
fn sandbox_git_identity() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let _hg = HooksGuard;
    let prev_cwd = std::env::current_dir().unwrap();
    let repo = fresh_dir("sbident");
    let saved_git_cfg: Vec<(String, String)> = std::env::vars().filter(|(k, _)| k.starts_with("GIT_CONFIG_")).collect();
    for (k, _) in &saved_git_cfg {
        std::env::remove_var(k);
    }

    assert_eq!(git_cmd(&repo, &["init", "-q"]).0, 0);
    assert_eq!(git_cmd(&repo, &["config", "user.name", "Tess Ter"]).0, 0);
    assert_eq!(git_cmd(&repo, &["config", "user.email", "tess@example.com"]).0, 0);
    assert_eq!(git_cmd(&repo, &["config", "core.autocrlf", "false"]).0, 0);
    *TEST_DOCKER_RUN.lock().unwrap() = Some(Box::new(|_args, _t| (Some(0), "true ".into())));

    std::env::set_current_dir(&repo).unwrap();
    let (args, why) = sandbox_args(&json!({"container": "c1"}), "git commit", Some(5.0));
    let args = args.expect("sandbox_args returned None");
    let pos_name = args.iter().position(|x| x == "GIT_AUTHOR_NAME=Tess Ter").expect("GIT_AUTHOR_NAME missing");
    let pos_c1 = args.iter().position(|x| x == "c1").expect("container missing");
    assert!(why.is_empty() && args.iter().any(|x| x == "GIT_COMMITTER_EMAIL=tess@example.com") && pos_c1 > pos_name, "git name and email carried before container: {args:?}");
    assert!(!args.iter().any(|x| x == "GIT_CONFIG_KEY_0=core.autocrlf"), "no autocrlf passed when false: {args:?}");

    assert_eq!(git_cmd(&repo, &["config", "core.autocrlf", "true"]).0, 0);
    let (args, _) = sandbox_args(&json!({"container": "c1"}), "git status", Some(5.0));
    let args = args.unwrap();
    let envs: Vec<&str> = args.windows(2).filter(|w| w[0] == "-e").map(|w| w[1].as_str()).collect();
    assert!(
        envs.contains(&"GIT_CONFIG_COUNT=1") && envs.contains(&"GIT_CONFIG_KEY_0=core.autocrlf") && envs.contains(&"GIT_CONFIG_VALUE_0=input"),
        "autocrlf reaches container as input: {envs:?}"
    );

    let path = repo.join("a.txt");
    std::fs::write(&path, b"one\r\ntwo\r\n").unwrap();
    assert_eq!(git_cmd(&repo, &["add", "a.txt"]).0, 0);
    assert_eq!(git_cmd(&repo, &["commit", "-q", "-m", "lf"]).0, 0);
    assert_eq!(git_cmd(&repo, &["config", "core.autocrlf", "false"]).0, 0);
    let f = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    let _ = f.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(100));
    let plain = git_cmd(&repo, &["status", "--short"]).1;
    let mut c = Command::new("git");
    c.args(["-C", &repo.to_string_lossy(), "status", "--short"]);
    for e in &envs {
        if let Some((k, v)) = e.split_once('=') {
            if k.starts_with("GIT_CONFIG_") {
                c.env(k, v);
            }
        }
    }
    let fixed = String::from_utf8_lossy(&c.output().unwrap().stdout).trim().to_string();
    assert!(!plain.is_empty() && fixed.is_empty(), "CRLF copy of LF commit clean with autocrlf=input: plain={plain:?} fixed={fixed:?}");

    let _ = std::env::set_current_dir(&prev_cwd);
    for (k, v) in saved_git_cfg {
        std::env::set_var(k, v);
    }
    let _ = std::fs::remove_dir_all(&repo);
}

/// tests/sandbox_worktree_git_test.py
#[test]
fn sandbox_worktree_git() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let _hg = HooksGuard;
    let prev_cwd = std::env::current_dir().unwrap();
    let base = fresh_dir("wtgit");
    let proj = base.join("proj");
    std::fs::create_dir_all(&proj).unwrap();
    assert_eq!(git_cmd(&proj, &["init", "-q"]).0, 0);
    std::fs::write(proj.join("a.txt"), "a\n").unwrap();
    assert_eq!(git_cmd(&proj, &["add", "a.txt"]).0, 0);
    assert_eq!(git_cmd(&proj, &["commit", "-q", "-m", "first"]).0, 0);

    let wt = base.join("proj.swarm").join("w1");
    let (code, out) = git_cmd(&proj, &["worktree", "add", "-q", "-b", "swarm/lead/w1", &wt.to_string_lossy()]);
    assert!(code == 0 && wt.join(".git").is_file(), "worktree created: {out}");
    assert!(sandbox_git_mounts(&proj.to_string_lossy(), None).is_empty(), "ordinary checkout needs no extra mount");

    let mount = base.join("gitcommon");
    let common_canon = std::fs::canonicalize(proj.join(".git")).unwrap();
    let common = common_canon.to_string_lossy();
    let common = common.strip_prefix(r"\\?\").unwrap_or(&common).to_string();
    let shim = Path::new(&common).join("worktrees").join("w1").join("terminal-only").join("sandbox.git");
    let mount_s = mount.to_string_lossy().into_owned();
    let shim_s = shim.to_string_lossy().into_owned();

    let args = sandbox_git_mounts(&wt.to_string_lossy(), Some(&mount_s));
    assert_eq!(
        args,
        vec!["-v".to_string(), format!("{common}:{mount_s}:ro"), "-v".into(), format!("{shim_s}:/work/.git:ro")],
        "worktree gets main git folder ro + shim over .git"
    );
    let text = std::fs::read_to_string(&shim).unwrap_or_default();
    assert_eq!(text, format!("gitdir: {mount_s}/worktrees/w1\n"), "shim points into mount");

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&common, &mount).unwrap();
        let view = base.join("view");
        std::fs::create_dir_all(&view).unwrap();
        std::fs::copy(wt.join("a.txt"), view.join("a.txt")).unwrap();
        std::fs::copy(&shim, view.join(".git")).unwrap();
        assert_eq!(git_cmd(&view, &["rev-parse", "--abbrev-ref", "HEAD"]), (0, "swarm/lead/w1".into()));
        assert_eq!(git_cmd(&view, &["status", "--porcelain"]), (0, String::new()));
        assert_eq!(git_cmd(&view, &["log", "-1", "--format=%s"]), (0, "first".into()));
    }

    let calls: Arc<Mutex<Vec<Vec<String>>>> = Arc::new(Mutex::new(vec![]));
    *TEST_DOCKER_INSTALLED.lock().unwrap() = Some(true);
    *TEST_DOCKER_UP.lock().unwrap() = Some(Box::new(|_w| (true, String::new())));
    {
        let cs = calls.clone();
        *TEST_DOCKER_RUN.lock().unwrap() = Some(Box::new(move |a, _t| {
            let v: Vec<String> = a.iter().map(|s| s.to_string()).collect();
            cs.lock().unwrap().push(v.clone());
            if v.first().map(String::as_str) == Some("exec") && v.len() >= 2 && v[v.len() - 2] == "-A" && v[v.len() - 1] == "/work" {
                (Some(0), "a.txt\n".into())
            } else {
                (Some(0), String::new())
            }
        }));
    }
    std::env::set_current_dir(&wt).unwrap();
    let err = sandbox_start("python:3.12");
    let calls_snap = calls.lock().unwrap().clone();
    let run = calls_snap.iter().find(|a| a.first().map(String::as_str) == Some("run")).cloned().unwrap_or_default();
    let mounts: Vec<String> = run.windows(2).filter(|w| w[0] == "-v").map(|w| w[1].clone()).collect();
    let git_mounts: Vec<String> = mounts.iter().filter(|m| m.contains(":/work/.git:")).cloned().collect();
    assert!(err.is_none() && git_mounts == vec![format!("{shim_s}:/work/.git:ro")], "sandbox_start mounts shim .git: err={err:?} mounts={mounts:?}");
    assert!(mounts.contains(&format!("{common}:/gitcommon:ro")), "sandbox_start mounts main git ro at /gitcommon: {mounts:?}");

    let _ = std::env::set_current_dir(&prev_cwd);
    let _ = std::fs::remove_dir_all(&base);
}
