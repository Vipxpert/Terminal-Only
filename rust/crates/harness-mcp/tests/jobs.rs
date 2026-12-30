// /llm_harness/rust/crates/harness-mcp/tests/jobs.rs
//! Docker-free integration tests for `harness_mcp::jobs` using a stand-in `DockerRunner`.

use harness_mcp::jobs::{
    brief_job_names, build_docker_run_args, build_docker_run_args_for_request, call_with,
    derive_container_name, derive_job_id, effective_timeout_secs, job_start_with, job_status_with,
    job_stop_with, recover_jobs_with, save_run_catalog, stop_all_jobs_with,
    sweep_expired_jobs_with, tools, tools_for_catalog, tools_for_run, DockerOutput, DockerRunner,
    JobCatalog, JobError, JobStartRequest, JobState, JobStatusRequest, JobStopRequest,
    ReadOnlyMount, LABEL_DEADLINE_UNIX_SECS, LABEL_JOB_ID, LABEL_JOB_NAME, LABEL_REQUEST_FP,
    LABEL_REQUEST_ID, LABEL_RUN_ID, LABEL_TIMEOUT_SECS, MAX_LOG_BYTES, MAX_LOG_SAVE_ATTEMPTS,
    MAX_STATUS_WAIT_MS,
};
use harness_mcp::admin::{CreateRunOptions, RunStore};
use harness_mcp::http::{build_router, default_tool_modules, HttpConfig};
use harness_mcp::run::{Run, RunConfig};
use serde_json::json;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "harness-mcp-jobs-test-{label}-{}-{n}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn make_run(base: &Path, id: &str) -> Run {
    let root = base.join(id).join("workspace");
    let state = base.join(id).join("state");
    fs::create_dir_all(&root).expect("create workspace");
    fs::create_dir_all(&state).expect("create state");
    Run {
        id: id.to_string(),
        root,
        state,
    }
}

fn make_catalog(base: &Path) -> JobCatalog {
    let tools_dir = base.join("tools");
    fs::create_dir_all(&tools_dir).expect("create tools dir");
    JobCatalog::default_worker_catalog("hala-worker:test", tools_dir)
}

#[derive(Debug, Clone)]
struct FakeContainer {
    id: String,
    name: String,
    labels: BTreeMap<String, String>,
    status: String,
    exit_code: i32,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

#[derive(Debug, Default)]
struct FakeState {
    containers: HashMap<String, FakeContainer>,
    calls: Vec<Vec<String>>,
    next_id: u64,
    fail_next_logs: usize,
    timeout_next_run_after_start: bool,
    fail_next_run_without_start: bool,
    run_delay_ms: u64,
    stop_delay_ms: u64,
    volumes: Vec<String>,
}

#[derive(Debug, Clone, Default)]
struct FakeDocker {
    state: Arc<Mutex<FakeState>>,
}

impl FakeDocker {
    fn new() -> Self {
        Self::default()
    }

    fn calls(&self) -> Vec<Vec<String>> {
        self.state.lock().unwrap().calls.clone()
    }

    fn add_volume(&self, name: &str) {
        self.state.lock().unwrap().volumes.push(name.to_string());
    }

    fn run_call_count(&self) -> usize {
        self.state
            .lock()
            .unwrap()
            .calls
            .iter()
            .filter(|c| c.first().map(|s| s.as_str()) == Some("run"))
            .count()
    }

    fn rm_call_count(&self) -> usize {
        self.state
            .lock()
            .unwrap()
            .calls
            .iter()
            .filter(|c| c.first().map(|s| s.as_str()) == Some("rm"))
            .count()
    }

    fn logs_call_count(&self) -> usize {
        self.state
            .lock()
            .unwrap()
            .calls
            .iter()
            .filter(|c| c.first().map(|s| s.as_str()) == Some("logs"))
            .count()
    }

    fn stop_call_count(&self) -> usize {
        self.state
            .lock()
            .unwrap()
            .calls
            .iter()
            .filter(|c| c.first().map(|s| s.as_str()) == Some("stop"))
            .count()
    }

    fn append_output(&self, container_name: &str, stdout: &[u8], stderr: &[u8]) {
        let mut st = self.state.lock().unwrap();
        let c = st.containers.get_mut(container_name).expect("container exists");
        c.stdout.extend_from_slice(stdout);
        c.stderr.extend_from_slice(stderr);
    }

    fn finish_container(&self, container_name: &str, exit_code: i32) {
        let mut st = self.state.lock().unwrap();
        let c = st.containers.get_mut(container_name).expect("container exists");
        c.status = "exited".to_string();
        c.exit_code = exit_code;
    }

    fn has_container(&self, container_name: &str) -> bool {
        self.state.lock().unwrap().containers.contains_key(container_name)
    }

    fn insert_orphan(&self, c: FakeContainer) {
        self.state.lock().unwrap().containers.insert(c.name.clone(), c);
    }
}

impl DockerRunner for FakeDocker {
    fn run(&self, args: &[String], _timeout_secs: u64) -> Result<DockerOutput, String> {
        let delay = {
            let mut st = self.state.lock().unwrap();
            st.calls.push(args.to_vec());
            match args.first().map(|s| s.as_str()) {
                Some("run") => st.run_delay_ms,
                Some("stop") => st.stop_delay_ms,
                _ => 0,
            }
        };
        if delay > 0 {
            std::thread::sleep(Duration::from_millis(delay));
        }

        let mut st = self.state.lock().unwrap();
        match args.first().map(|s| s.as_str()) {
            Some("run") => {
                if st.fail_next_run_without_start {
                    st.fail_next_run_without_start = false;
                    return Ok(DockerOutput {
                        exit_code: Some(125),
                        stdout: Vec::new(),
                        stderr: b"simulated docker run failure".to_vec(),
                    });
                }
                let mut name = String::new();
                let mut labels = BTreeMap::new();
                let mut i = 1;
                while i < args.len() {
                    if args[i] == "--name" && i + 1 < args.len() {
                        name = args[i + 1].clone();
                        i += 2;
                    } else if args[i] == "--label" && i + 1 < args.len() {
                        if let Some((k, v)) = args[i + 1].split_once('=') {
                            labels.insert(k.to_string(), v.to_string());
                        }
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                st.next_id += 1;
                let id = format!("cid-{:012}", st.next_id);
                st.containers.insert(
                    name.clone(),
                    FakeContainer {
                        id: id.clone(),
                        name,
                        labels,
                        status: "running".to_string(),
                        exit_code: 0,
                        stdout: Vec::new(),
                        stderr: Vec::new(),
                    },
                );
                if st.timeout_next_run_after_start {
                    st.timeout_next_run_after_start = false;
                    return Err("docker command timed out after 30s".to_string());
                }
                Ok(DockerOutput {
                    exit_code: Some(0),
                    stdout: format!("{id}\n").into_bytes(),
                    stderr: Vec::new(),
                })
            }
            Some("inspect") => {
                let name = args.last().cloned().unwrap_or_default();
                if let Some(c) = st.containers.get(&name) {
                    Ok(DockerOutput {
                        exit_code: Some(0),
                        stdout: format!("{}|{}|{}\n", c.status, c.exit_code, c.id).into_bytes(),
                        stderr: Vec::new(),
                    })
                } else {
                    Ok(DockerOutput {
                        exit_code: Some(1),
                        stdout: Vec::new(),
                        stderr: format!("Error: No such container: {name}").into_bytes(),
                    })
                }
            }
            Some("volume") => {
                let name = args.last().cloned().unwrap_or_default();
                if args.get(1).map(|s| s.as_str()) == Some("inspect") && st.volumes.contains(&name) {
                    Ok(DockerOutput {
                        exit_code: Some(0),
                        stdout: format!("{name}\n").into_bytes(),
                        stderr: Vec::new(),
                    })
                } else {
                    Ok(DockerOutput {
                        exit_code: Some(1),
                        stdout: Vec::new(),
                        stderr: format!("Error response from daemon: get {name}: no such volume").into_bytes(),
                    })
                }
            }
            Some("logs") => {
                if st.fail_next_logs > 0 {
                    st.fail_next_logs -= 1;
                    return Ok(DockerOutput {
                        exit_code: Some(1),
                        stdout: Vec::new(),
                        stderr: b"transient docker logs error".to_vec(),
                    });
                }
                let name = args.last().cloned().unwrap_or_default();
                if let Some(c) = st.containers.get(&name) {
                    Ok(DockerOutput {
                        exit_code: Some(0),
                        stdout: c.stdout.clone(),
                        stderr: c.stderr.clone(),
                    })
                } else {
                    Ok(DockerOutput {
                        exit_code: Some(1),
                        stdout: Vec::new(),
                        stderr: format!("Error: No such container: {name}").into_bytes(),
                    })
                }
            }
            Some("stop") | Some("kill") => {
                let name = args.last().cloned().unwrap_or_default();
                if let Some(c) = st.containers.get_mut(&name) {
                    c.status = "exited".to_string();
                    c.exit_code = 137;
                    Ok(DockerOutput {
                        exit_code: Some(0),
                        stdout: name.into_bytes(),
                        stderr: Vec::new(),
                    })
                } else {
                    Ok(DockerOutput {
                        exit_code: Some(1),
                        stdout: Vec::new(),
                        stderr: format!("Error: No such container: {name}").into_bytes(),
                    })
                }
            }
            Some("rm") => {
                let name = args.last().cloned().unwrap_or_default();
                st.containers.remove(&name);
                Ok(DockerOutput {
                    exit_code: Some(0),
                    stdout: name.into_bytes(),
                    stderr: Vec::new(),
                })
            }
            Some("ps") => {
                let want_run = args
                    .windows(2)
                    .find(|w| w[0] == "--filter")
                    .and_then(|w| w[1].strip_prefix(&format!("label={LABEL_RUN_ID}=")))
                    .map(|s| s.to_string());
                let mut lines = Vec::new();
                for c in st.containers.values() {
                    if let Some(ref rid) = want_run {
                        if c.labels.get(LABEL_RUN_ID) != Some(rid) {
                            continue;
                        }
                    }
                    let get = |k: &str| c.labels.get(k).cloned().unwrap_or_default();
                    lines.push(format!(
                        "{}|{}|{}|{}|{}|{}|{}|{}",
                        c.id,
                        c.name,
                        get(LABEL_JOB_ID),
                        get(LABEL_JOB_NAME),
                        get(LABEL_REQUEST_ID),
                        get(LABEL_TIMEOUT_SECS),
                        get(LABEL_DEADLINE_UNIX_SECS),
                        get(LABEL_REQUEST_FP),
                    ));
                }
                Ok(DockerOutput {
                    exit_code: Some(0),
                    stdout: lines.join("\n").into_bytes(),
                    stderr: Vec::new(),
                })
            }
            other => Err(format!("unexpected docker subcommand: {other:?}")),
        }
    }
}

fn has_flag_pair(args: &[String], flag: &str, val: &str) -> bool {
    args.windows(2).any(|w| w[0] == flag && w[1] == val)
}

#[test]
fn mcp_tools_and_call_contract_rejects_command_run_id_and_unknown_tools() {
    let list = tools();
    let names: Vec<&str> = list
        .iter()
        .map(|t| t["name"].as_str().expect("tool name"))
        .collect();
    assert_eq!(names, vec!["job_start", "job_status", "job_stop"]);

    for t in &list {
        assert!(t["description"].as_str().is_some_and(|s| !s.is_empty()));
        let schema = &t["inputSchema"];
        assert_eq!(schema["type"], "object");
        assert_eq!(schema["additionalProperties"], false);
        let props = schema["properties"].as_object().expect("properties object");
        for forbidden in ["command", "cmd", "shell", "run_id", "image", "network"] {
            assert!(!props.contains_key(forbidden), "tool must not expose {forbidden}");
        }
    }

    let tmp = TempDir::new("contract");
    let run = make_run(&tmp.0, "run-contract");
    let docker = FakeDocker::new();

    // Unknown tool returns None per lib.rs contract.
    assert!(call_with(&run, "probe", &json!({}), &docker, 1000).is_none());

    // Missing catalog fails closed.
    let err = call_with(
        &run,
        "job_start",
        &json!({"request_id": "r1", "job": "repo_build"}),
        &docker,
        1000,
    )
    .unwrap()
    .unwrap_err();
    assert!(err.contains("catalog"), "unexpected error: {err}");

    let catalog = make_catalog(&tmp.0);
    save_run_catalog(&run, &catalog).unwrap();

    // Forbidden extra keys are rejected before Docker is called.
    for bad in [
        json!({"request_id": "r1", "job": "repo_build", "command": ["sh", "-c", "id"]}),
        json!({"request_id": "r1", "job": "repo_build", "run_id": "other-run"}),
    ] {
        let err = call_with(&run, "job_start", &bad, &docker, 1000)
            .unwrap()
            .unwrap_err();
        assert!(err.contains("does not accept"), "unexpected error: {err}");
    }
    assert_eq!(docker.run_call_count(), 0);

    // Valid MCP dispatch lifecycle: start -> status -> stop.
    let started = call_with(
        &run,
        "job_start",
        &json!({"request_id": "r-mcp-1", "job": "repo_build"}),
        &docker,
        1000,
    )
    .unwrap()
    .unwrap();
    let job_id = started["job"]["job_id"].as_str().unwrap().to_string();
    assert_eq!(started["job"]["state"], "running");

    let status = call_with(&run, "job_status", &json!({"job_id": job_id}), &docker, 1005)
        .unwrap()
        .unwrap();
    assert_eq!(status["state"], "running");

    let stopped = call_with(&run, "job_stop", &json!({"job_id": job_id}), &docker, 1010)
        .unwrap()
        .unwrap();
    assert_eq!(stopped["state"], "stopped");
}

#[test]
fn same_request_id_never_starts_second_job_and_conflicts_on_change() {
    let tmp = TempDir::new("idempotent");
    let run = make_run(&tmp.0, "run-idem");
    let catalog = make_catalog(&tmp.0);
    let docker = FakeDocker::new();

    let req = JobStartRequest {
        request_id: "req-42".into(),
        job: "repo_build".into(),
        paths: BTreeMap::new(),
        ..Default::default()
    };
    let first = job_start_with(&run, &catalog, &req, &docker, 2000).unwrap();
    assert!(!first.deduplicated);
    assert_eq!(docker.run_call_count(), 1);

    let second = job_start_with(&run, &catalog, &req, &docker, 2005).unwrap();
    assert!(second.deduplicated);
    assert_eq!(second.job.job_id, first.job.job_id);
    assert_eq!(second.job.container_name, first.job.container_name);
    assert_eq!(docker.run_call_count(), 1);

    let conflict_req = JobStartRequest {
        request_id: "req-42".into(),
        job: "package_networks".into(),
        paths: BTreeMap::new(),
        ..Default::default()
    };
    let err = job_start_with(&run, &catalog, &conflict_req, &docker, 2010).unwrap_err();
    assert_eq!(
        err,
        JobError::IdempotencyConflict {
            request_id: "req-42".into()
        }
    );
    assert_eq!(docker.run_call_count(), 1);
}

#[test]
fn only_listed_job_starts_and_shells_are_rejected() {
    let tmp = TempDir::new("catalog");
    let run = make_run(&tmp.0, "run-cat");
    let catalog = make_catalog(&tmp.0);
    let docker = FakeDocker::new();

    // worker_self_test and unlisted jobs must never start.
    for name in ["worker_self_test", "shell", "arbitrary_cmd"] {
        let req = JobStartRequest {
            request_id: format!("req-{name}"),
            job: name.into(),
            paths: BTreeMap::new(),
            ..Default::default()
        };
        assert_eq!(
            job_start_with(&run, &catalog, &req, &docker, 1000).unwrap_err(),
            JobError::UnknownJob(name.into())
        );
    }
    assert_eq!(docker.run_call_count(), 0);

    // Shell commands are rejected when loading a startup catalog.
    for cmd in [
        vec!["sh", "-c", "echo hi"],
        vec!["/bin/bash", "-c", "ls"],
        vec!["/usr/bin/env", "sh", "-c", "id"],
        vec!["cmd.exe", "/c", "dir"],
        vec!["powershell", "-Command", "ls"],
    ] {
        let mut bad = catalog.clone();
        bad.jobs[0].command = cmd.into_iter().map(String::from).collect();
        let text = serde_json::to_string(&bad).unwrap();
        assert!(matches!(
            JobCatalog::from_json(&text),
            Err(JobError::InvalidConfig(_))
        ));
    }
}

#[test]
fn only_repo_install_has_network() {
    let tmp = TempDir::new("network");
    let run = make_run(&tmp.0, "run-net");
    fs::write(run.root.join("ref.html"), "<html/>").unwrap();
    fs::write(run.root.join("out.html"), "<html/>").unwrap();
    let catalog = make_catalog(&tmp.0);

    for spec in &catalog.jobs {
        let mut paths = BTreeMap::new();
        for p in &spec.path_params {
            let rel = match p.name.as_str() {
                "reference_page" => "ref.html",
                "output_dir" => "shots",
                "page" => "out.html",
                _ => "ref.html",
            };
            paths.insert(p.name.clone(), rel.to_string());
        }
        let jid = derive_job_id(&run.id, &spec.name);
        let cname = derive_container_name(&run.id, &jid);
        let args = build_docker_run_args(&run, spec, &cname, &jid, &spec.name, 5000, &paths).unwrap();
        if spec.name == "repo_install" {
            assert!(has_flag_pair(&args, "--network", "bridge"));
        } else {
            assert!(has_flag_pair(&args, "--network", "none"));
        }
    }

    // Enabling network on any job other than repo_install is rejected.
    let mut bad = catalog.get("repo_build").unwrap().clone();
    bad.network = true;
    assert!(matches!(bad.validate(), Err(JobError::InvalidConfig(_))));
}

#[test]
fn docker_args_enforce_limits_mounts_privileges_log_opt_and_non_root_user() {
    let tmp = TempDir::new("hardening");
    let run = make_run(&tmp.0, "run-hard");
    let catalog = make_catalog(&tmp.0);
    let spec = catalog.get("repo_build").unwrap();
    let jid = derive_job_id(&run.id, "req-1");
    let cname = derive_container_name(&run.id, &jid);

    let args = build_docker_run_args(&run, spec, &cname, &jid, "req-1", 5300, &BTreeMap::new()).unwrap();

    assert!(has_flag_pair(&args, "--memory", "2048m"));
    assert!(has_flag_pair(&args, "--memory-swap", "2048m"));
    assert!(has_flag_pair(&args, "--cpus", "2"));
    assert!(has_flag_pair(&args, "--pids-limit", "256"));
    assert!(has_flag_pair(&args, "--stop-timeout", "5"));
    assert!(has_flag_pair(&args, "--cap-drop", "ALL"));
    assert!(has_flag_pair(&args, "--security-opt", "no-new-privileges:true"));
    assert!(has_flag_pair(&args, "--user", "1000:1000"));
    assert!(has_flag_pair(&args, "--log-opt", "max-size=10m"));
    assert!(has_flag_pair(&args, "--log-opt", "max-file=2"));
    assert!(has_flag_pair(&args, "--entrypoint", "npm"));
    assert!(has_flag_pair(&args, "-w", "/work"));
    assert!(!args.iter().any(|a| a == "-v" || a == "--privileged"));

    let mounts: Vec<&str> = args
        .windows(2)
        .filter(|w| w[0] == "--mount")
        .map(|w| w[1].as_str())
        .collect();
    assert_eq!(mounts.len(), 2);
    assert!(mounts[0].starts_with("type=bind,source=") && mounts[0].ends_with(",target=/work"));
    assert!(mounts[1].starts_with("type=bind,source=") && mounts[1].ends_with(",target=/tools,readonly"));

    // Numeric uid/gid 0 and root names are all refused.
    for bad_user in ["0", "00:1000", "+0:1000", "1000:0", "1000:00", "root", "root:1000", "1000:root", "1000:", "1:2:3"] {
        let mut s = spec.clone();
        s.user = Some(bad_user.into());
        assert!(
            matches!(s.validate(), Err(JobError::InvalidConfig(_))),
            "expected root user '{bad_user}' to be rejected"
        );
    }

    // Direct Docker socket mount is refused.
    let mut sock_spec = spec.clone();
    sock_spec.read_only_mounts.push(ReadOnlyMount {
        host_path: PathBuf::from("/var/run/docker.sock"),
        container_path: "/sock".into(),
    });
    assert!(matches!(sock_spec.validate(), Err(JobError::InvalidConfig(_))));

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let fake_link = tmp.0.join("innocent_mount");
        symlink("/var/run/docker.sock", &fake_link).unwrap();
        let mut link_spec = spec.clone();
        link_spec.read_only_mounts.push(ReadOnlyMount {
            host_path: fake_link,
            container_path: "/sock".into(),
        });
        assert!(matches!(link_spec.validate(), Err(JobError::InvalidConfig(_))));
    }
}

#[test]
fn path_escape_is_refused_before_docker_runs() {
    let tmp = TempDir::new("paths");
    let run = make_run(&tmp.0, "run-paths");
    fs::create_dir_all(run.root.join("ref")).unwrap();
    fs::write(run.root.join("ref").join("index.html"), "<html/>").unwrap();
    let outside = tmp.0.join("secret.html");
    fs::write(&outside, "secret").unwrap();

    let catalog = make_catalog(&tmp.0);
    let docker = FakeDocker::new();

    // Valid relative path maps cleanly to /work/ref/index.html.
    let mut ok_paths = BTreeMap::new();
    ok_paths.insert("reference_page".into(), "ref/index.html".into());
    let spec = catalog.get("fingerprint").unwrap();
    let args = build_docker_run_args(&run, spec, "hmcp-test-1", "job-1", "req-ok", 5000, &ok_paths).unwrap();
    assert_eq!(args.last().map(|s| s.as_str()), Some("/work/ref/index.html"));

    // Parent traversal and absolute paths are refused.
    for bad in ["../secret.html", "/etc/passwd", "ref/../../secret.html"] {
        let mut paths = BTreeMap::new();
        paths.insert("reference_page".into(), bad.into());
        let req = JobStartRequest {
            request_id: format!("req-bad-{}", bad.len()),
            job: "fingerprint".into(),
            paths,
            ..Default::default()
        };
        assert!(matches!(
            job_start_with(&run, &catalog, &req, &docker, 1000),
            Err(JobError::InvalidPath { .. })
        ));
    }

    // Unknown path param and missing required path param are refused.
    let mut extra = BTreeMap::new();
    extra.insert("cmd".into(), "ref/index.html".into());
    assert!(matches!(
        job_start_with(
            &run,
            &catalog,
            &JobStartRequest { request_id: "req-extra".into(), job: "repo_build".into(), paths: extra, ..Default::default() },
            &docker,
            1000
        ),
        Err(JobError::UnknownPathParam { .. })
    ));
    assert!(matches!(
        job_start_with(
            &run,
            &catalog,
            &JobStartRequest { request_id: "req-miss".into(), job: "fingerprint".into(), paths: BTreeMap::new(), ..Default::default() },
            &docker,
            1000
        ),
        Err(JobError::MissingPathParam { .. })
    ));

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(&outside, run.root.join("escape_link.html")).unwrap();
        let mut paths = BTreeMap::new();
        paths.insert("reference_page".into(), "escape_link.html".into());
        assert!(matches!(
            job_start_with(
                &run,
                &catalog,
                &JobStartRequest { request_id: "req-sym".into(), job: "fingerprint".into(), paths, ..Default::default() },
                &docker,
                1000
            ),
            Err(JobError::InvalidPath { .. })
        ));
    }

    assert_eq!(docker.run_call_count(), 0);
}

#[test]
fn output_by_cursor_loses_nothing_and_truncates_over_max_log_bytes() {
    let tmp = TempDir::new("cursor");
    let run = make_run(&tmp.0, "run-cursor");
    let catalog = make_catalog(&tmp.0);
    let docker = FakeDocker::new();

    let started = job_start_with(
        &run,
        &catalog,
        &JobStartRequest {
            request_id: "req-stream".into(),
            job: "repo_build".into(),
            paths: BTreeMap::new(),
            ..Default::default()
        },
        &docker,
        1000,
    )
    .unwrap();
    let jid = started.job.job_id.clone();
    let cname = started.job.container_name.clone();

    let out1 = "step1 \u{2603} build\n";
    let err1 = "warn1 \u{2603}\n";
    let out2 = "step2 \u{2603} bundle complete\n";
    let err2 = "warn2 done\n";

    docker.append_output(&cname, out1.as_bytes(), err1.as_bytes());
    let mut cursor: Option<String> = None;
    let mut got_out = String::new();
    let mut got_err = String::new();

    // Poll first wave in tiny chunks across UTF-8 boundaries while running.
    for _ in 0..2 {
        let st = job_status_with(
            &run,
            &JobStatusRequest { job_id: jid.clone(), cursor: cursor.clone(), max_bytes: Some(9), ..Default::default() },
            &docker,
            1060,
        )
        .unwrap();
        assert_eq!(st.state, JobState::Running);
        assert!(!st.truncated);
        got_out.push_str(&st.stdout);
        got_err.push_str(&st.stderr);
        cursor = Some(st.next_cursor);
    }

    // More output arrives and job finishes cleanly after 5 minutes.
    docker.append_output(&cname, out2.as_bytes(), err2.as_bytes());
    docker.finish_container(&cname, 0);

    loop {
        let st = job_status_with(
            &run,
            &JobStatusRequest { job_id: jid.clone(), cursor: cursor.clone(), max_bytes: Some(9), ..Default::default() },
            &docker,
            1290,
        )
        .unwrap();
        assert_eq!(st.state, JobState::Succeeded);
        assert_eq!(st.exit_code, Some(0));
        assert!(!st.truncated);
        got_out.push_str(&st.stdout);
        got_err.push_str(&st.stderr);
        cursor = Some(st.next_cursor);
        if !st.has_more {
            break;
        }
    }
    assert_eq!(got_out, format!("{out1}{out2}"));
    assert_eq!(got_err, format!("{err1}{err2}"));

    // Output exceeding MAX_LOG_BYTES is capped on disk and reports truncated = true.
    let big = job_start_with(
        &run,
        &catalog,
        &JobStartRequest {
            request_id: "req-big".into(),
            job: "repo_build".into(),
            paths: BTreeMap::new(),
            ..Default::default()
        },
        &docker,
        2000,
    )
    .unwrap();
    docker.append_output(&big.job.container_name, &vec![b'x'; MAX_LOG_BYTES + 256], b"");
    docker.finish_container(&big.job.container_name, 0);
    let st = job_status_with(
        &run,
        &JobStatusRequest { job_id: big.job.job_id.clone(), cursor: None, max_bytes: Some(128), ..Default::default() },
        &docker,
        2010,
    )
    .unwrap();
    assert!(st.truncated);
    assert_eq!(st.total_bytes, MAX_LOG_BYTES);
    let saved = run.state.join("jobs").join("logs").join(format!("{}.stdout", big.job.job_id));
    assert_eq!(fs::metadata(saved).unwrap().len() as usize, MAX_LOG_BYTES);
}

#[test]
fn an_ended_run_leaves_no_job_running_and_an_id_can_not_shift_the_recovery_columns() {
    let tmp = TempDir::new("ended-run");
    let run = make_run(&tmp.0, "run-end");
    let catalog = make_catalog(&tmp.0);
    let docker = FakeDocker::new();
    let start = |id: &str, now: u64| {
        let req = JobStartRequest { request_id: id.into(), job: "package_networks".into(), paths: BTreeMap::new(), ..Default::default() };
        job_start_with(&run, &catalog, &req, &docker, now)
    };

    let err = start("r|1|9999999999|x", 1000).unwrap_err();
    assert!(err.to_string().contains("request_id"), "{err}");
    assert_eq!(docker.run_call_count(), 0);

    // Long before its deadline, the job is stopped because its run has ended; asking again changes nothing.
    let job = start("req-1", 1000).unwrap().job;
    assert_eq!(stop_all_jobs_with(&run, &docker, 1001).unwrap(), 1);
    assert!(!docker.has_container(&job.container_name));
    assert_eq!(stop_all_jobs_with(&run, &docker, 1002).unwrap(), 0);

    // A server that died during docker run leaves "starting" behind: the sweep ends that container too.
    let job = start("req-2", 2000).unwrap().job;
    let path = run.state.join("jobs").join("records").join(format!("{}.json", job.job_id));
    let mut rec: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    rec["starting"] = serde_json::json!(true);
    fs::write(&path, rec.to_string()).unwrap();
    assert!(sweep_expired_jobs_with(&run, &docker, 2040).unwrap().is_empty(), "a start under way is left alone");
    assert_eq!(sweep_expired_jobs_with(&run, &docker, 2200).unwrap().len(), 1);
    assert!(!docker.has_container(&job.container_name));
}

#[test]
fn stopped_and_expired_jobs_end_and_preserve_logs() {
    let tmp = TempDir::new("stop-expire");
    let run = make_run(&tmp.0, "run-se");
    let catalog = make_catalog(&tmp.0);
    let docker = FakeDocker::new();

    // 1. Explicit job_stop ends container, snapshots logs, and is idempotent.
    let s1 = job_start_with(
        &run,
        &catalog,
        &JobStartRequest { request_id: "req-stop".into(), job: "repo_build".into(), paths: BTreeMap::new(), ..Default::default() },
        &docker,
        1000,
    )
    .unwrap();
    docker.append_output(&s1.job.container_name, b"partial build output\n", b"");
    let stopped = job_stop_with(
        &run,
        &JobStopRequest { job_id: s1.job.job_id.clone(), cursor: None, max_bytes: None },
        &docker,
        1020,
    )
    .unwrap();
    assert_eq!(stopped.state, JobState::Stopped);
    assert_eq!(stopped.stdout, "partial build output\n");
    assert!(!docker.has_container(&s1.job.container_name));

    let stopped_again = job_stop_with(
        &run,
        &JobStopRequest { job_id: s1.job.job_id.clone(), cursor: None, max_bytes: None },
        &docker,
        1025,
    )
    .unwrap();
    assert_eq!(stopped_again.state, JobState::Stopped);
    assert_eq!(stopped_again.stdout, "partial build output\n");

    // 2. Expired job ends with TimedOut on job_status_with and via sweep_expired_jobs_with.
    let s2 = job_start_with(
        &run,
        &catalog,
        &JobStartRequest { request_id: "req-exp-status".into(), job: "package_networks".into(), paths: BTreeMap::new(), ..Default::default() },
        &docker,
        2000,
    )
    .unwrap();
    docker.append_output(&s2.job.container_name, b"hanging...\n", b"");
    let st_exp = job_status_with(
        &run,
        &JobStatusRequest { job_id: s2.job.job_id.clone(), cursor: None, max_bytes: None, ..Default::default() },
        &docker,
        2035, // timeout is 30s -> deadline 2030
    )
    .unwrap();
    assert_eq!(st_exp.state, JobState::TimedOut);
    assert_eq!(st_exp.stdout, "hanging...\n");
    assert!(!docker.has_container(&s2.job.container_name));

    let s3 = job_start_with(
        &run,
        &catalog,
        &JobStartRequest { request_id: "req-exp-sweep".into(), job: "package_networks".into(), paths: BTreeMap::new(), ..Default::default() },
        &docker,
        3000,
    )
    .unwrap();
    let swept = sweep_expired_jobs_with(&run, &docker, 3040).unwrap();
    assert_eq!(swept.len(), 1);
    assert_eq!(swept[0].job_id, s3.job.job_id);
    assert_eq!(swept[0].state, JobState::TimedOut);
    assert!(!docker.has_container(&s3.job.container_name));
}

#[test]
fn restart_recovers_running_and_orphaned_jobs_preserving_fingerprint() {
    let tmp = TempDir::new("restart");
    let run = make_run(&tmp.0, "run-restart");
    fs::write(run.root.join("ref.html"), "<html/>").unwrap();
    fs::write(run.root.join("other.html"), "<html/>").unwrap();
    let catalog = make_catalog(&tmp.0);
    let docker = FakeDocker::new();

    // 1. Normal server restart: job started before restart is found and polled afterward.
    let mut paths = BTreeMap::new();
    paths.insert("reference_page".into(), "ref.html".into());
    let started = job_start_with(
        &run,
        &catalog,
        &JobStartRequest { request_id: "req-live".into(), job: "fingerprint".into(), paths: paths.clone(), ..Default::default() },
        &docker,
        1000,
    )
    .unwrap();
    docker.append_output(&started.job.container_name, b"before-restart\n", b"");

    let run_restarted = Run {
        id: run.id.clone(),
        root: run.root.clone(),
        state: run.state.clone(),
    };
    let recovered = recover_jobs_with(&run_restarted, &docker, 1005).unwrap();
    assert_eq!(recovered.len(), 1);
    assert_eq!(recovered[0].job_id, started.job.job_id);
    assert_eq!(recovered[0].state, JobState::Running);

    let poll1 = job_status_with(
        &run_restarted,
        &JobStatusRequest { job_id: started.job.job_id.clone(), cursor: None, max_bytes: None, ..Default::default() },
        &docker,
        1006,
    )
    .unwrap();
    assert_eq!(poll1.stdout, "before-restart\n");

    docker.append_output(&started.job.container_name, b"after-restart\n", b"");
    docker.finish_container(&started.job.container_name, 0);
    let poll2 = job_status_with(
        &run_restarted,
        &JobStatusRequest {
            job_id: started.job.job_id.clone(),
            cursor: Some(poll1.next_cursor),
            max_bytes: None,
            ..Default::default()
        },
        &docker,
        1010,
    )
    .unwrap();
    assert_eq!(poll2.state, JobState::Succeeded);
    assert_eq!(poll2.stdout, "after-restart\n");

    // 2. Crash before record/reservation save: LABEL_REQUEST_FP preserves exact fingerprint.
    let orphan_req_id = "req-orphan";
    let orphan_jid = derive_job_id(&run.id, orphan_req_id);
    let orphan_cname = derive_container_name(&run.id, &orphan_jid);
    let spec = catalog.get("fingerprint").unwrap();
    let built = build_docker_run_args(&run, spec, &orphan_cname, &orphan_jid, orphan_req_id, 2020, &paths).unwrap();
    let fp_label = built
        .windows(2)
        .find_map(|w| {
            if w[0] == "--label" {
                w[1].strip_prefix(&format!("{LABEL_REQUEST_FP}=")).map(String::from)
            } else {
                None
            }
        })
        .expect("LABEL_REQUEST_FP present in docker run args");

    let mut labels = BTreeMap::new();
    labels.insert(LABEL_RUN_ID.into(), run.id.clone());
    labels.insert(LABEL_JOB_ID.into(), orphan_jid.clone());
    labels.insert(LABEL_JOB_NAME.into(), "fingerprint".into());
    labels.insert(LABEL_REQUEST_ID.into(), orphan_req_id.into());
    labels.insert(LABEL_REQUEST_FP.into(), fp_label);
    labels.insert(LABEL_TIMEOUT_SECS.into(), "20".into());
    labels.insert(LABEL_DEADLINE_UNIX_SECS.into(), "2020".into());
    docker.insert_orphan(FakeContainer {
        id: "cid-orphan-1".into(),
        name: orphan_cname,
        labels,
        status: "running".into(),
        exit_code: 0,
        stdout: b"orphan running\n".to_vec(),
        stderr: Vec::new(),
    });

    let all = recover_jobs_with(&run_restarted, &docker, 2005).unwrap();
    assert!(all.iter().any(|r| r.job_id == orphan_jid && r.state == JobState::Running));

    // Honest repeat with same request_id + same paths deduplicates cleanly!
    let runs_before = docker.run_call_count();
    let honest = job_start_with(
        &run_restarted,
        &catalog,
        &JobStartRequest { request_id: orphan_req_id.into(), job: "fingerprint".into(), paths, ..Default::default() },
        &docker,
        2006,
    )
    .unwrap();
    assert!(honest.deduplicated);
    assert_eq!(honest.job.job_id, orphan_jid);
    assert_eq!(docker.run_call_count(), runs_before);

    // Repeat with changed paths is still refused as IdempotencyConflict.
    let mut other_paths = BTreeMap::new();
    other_paths.insert("reference_page".into(), "other.html".into());
    let conflict = job_start_with(
        &run_restarted,
        &catalog,
        &JobStartRequest { request_id: orphan_req_id.into(), job: "fingerprint".into(), paths: other_paths, ..Default::default() },
        &docker,
        2007,
    )
    .unwrap_err();
    assert_eq!(conflict, JobError::IdempotencyConflict { request_id: orphan_req_id.into() });
}

#[test]
fn two_runs_never_see_each_others_jobs() {
    let tmp = TempDir::new("isolation");
    let run_a = make_run(&tmp.0, "run-alpha");
    let run_b = make_run(&tmp.0, "run-beta");
    let catalog = make_catalog(&tmp.0);
    let docker = FakeDocker::new();

    let req = JobStartRequest {
        request_id: "req-shared".into(),
        job: "repo_build".into(),
        paths: BTreeMap::new(),
        ..Default::default()
    };
    let a = job_start_with(&run_a, &catalog, &req, &docker, 1000).unwrap();
    let b = job_start_with(&run_b, &catalog, &req, &docker, 1000).unwrap();

    assert_ne!(a.job.job_id, b.job.job_id);
    assert_ne!(a.job.container_name, b.job.container_name);

    assert_eq!(
        job_status_with(
            &run_a,
            &JobStatusRequest { job_id: b.job.job_id.clone(), cursor: None, max_bytes: None, ..Default::default() },
            &docker,
            1005,
        )
        .unwrap_err(),
        JobError::NotFound { job_id: b.job.job_id.clone() }
    );
    assert_eq!(
        job_stop_with(
            &run_a,
            &JobStopRequest { job_id: b.job.job_id.clone(), cursor: None, max_bytes: None },
            &docker,
            1005,
        )
        .unwrap_err(),
        JobError::NotFound { job_id: b.job.job_id.clone() }
    );

    let rec_a = recover_jobs_with(&run_a, &docker, 1006).unwrap();
    let rec_b = recover_jobs_with(&run_b, &docker, 1006).unwrap();
    assert_eq!(rec_a.len(), 1);
    assert_eq!(rec_a[0].job_id, a.job.job_id);
    assert_eq!(rec_b.len(), 1);
    assert_eq!(rec_b[0].job_id, b.job.job_id);
}

#[test]
fn docker_run_timeout_adopts_started_container_and_clean_failure_frees_reservation() {
    let tmp = TempDir::new("run-timeout");
    let run = make_run(&tmp.0, "run-to");
    let catalog = make_catalog(&tmp.0);
    let docker = FakeDocker::new();

    // 1. docker run times out after daemon actually created/started the container -> adopt it.
    docker.state.lock().unwrap().timeout_next_run_after_start = true;
    let req1 = JobStartRequest {
        request_id: "req-adopt".into(),
        job: "repo_build".into(),
        paths: BTreeMap::new(),
        ..Default::default()
    };
    let adopted = job_start_with(&run, &catalog, &req1, &docker, 1000).unwrap();
    assert!(!adopted.deduplicated);
    assert_eq!(adopted.job.state, JobState::Running);
    assert!(adopted.job.container_id.is_some());
    assert_eq!(docker.run_call_count(), 1);

    let retry = job_start_with(&run, &catalog, &req1, &docker, 1005).unwrap();
    assert!(retry.deduplicated);
    assert_eq!(retry.job.job_id, adopted.job.job_id);
    assert_eq!(docker.run_call_count(), 1);

    // 2. docker run fails and inspect confirms container is missing -> reservation is freed for retry.
    docker.state.lock().unwrap().fail_next_run_without_start = true;
    let req2 = JobStartRequest {
        request_id: "req-retry-ok".into(),
        job: "package_networks".into(),
        paths: BTreeMap::new(),
        ..Default::default()
    };
    assert!(matches!(
        job_start_with(&run, &catalog, &req2, &docker, 1010),
        Err(JobError::Docker(_))
    ));
    let ok = job_start_with(&run, &catalog, &req2, &docker, 1015).unwrap();
    assert!(!ok.deduplicated);
    assert_eq!(ok.job.state, JobState::Running);
}

#[test]
fn concurrent_job_starts_respect_max_running_jobs_under_run_lock() {
    let tmp = TempDir::new("concurrent");
    let run = make_run(&tmp.0, "run-conc");
    let mut catalog = make_catalog(&tmp.0);
    catalog.max_running_jobs = 1;
    let docker = FakeDocker::new();
    docker.state.lock().unwrap().run_delay_ms = 50;

    let (r1, c1, d1) = (run.clone(), catalog.clone(), docker.clone());
    let (r2, c2, d2) = (run.clone(), catalog.clone(), docker.clone());

    let h1 = std::thread::spawn(move || {
        job_start_with(
            &r1,
            &c1,
            &JobStartRequest { request_id: "req-t1".into(), job: "repo_build".into(), paths: BTreeMap::new(), ..Default::default() },
            &d1,
            1000,
        )
    });
    let h2 = std::thread::spawn(move || {
        job_start_with(
            &r2,
            &c2,
            &JobStartRequest { request_id: "req-t2".into(), job: "repo_build".into(), paths: BTreeMap::new(), ..Default::default() },
            &d2,
            1000,
        )
    });

    let results = [h1.join().unwrap(), h2.join().unwrap()];
    let ok_count = results.iter().filter(|r| r.is_ok()).count();
    let limit_count = results
        .iter()
        .filter(|r| matches!(r, Err(JobError::TooManyRunningJobs { limit: 1 })))
        .count();
    assert_eq!(ok_count, 1);
    assert_eq!(limit_count, 1);
    assert_eq!(docker.run_call_count(), 1);
}

#[test]
fn log_save_failure_keeps_container_until_retry_succeeds_or_cap_reached() {
    let tmp = TempDir::new("log-retry");
    let run = make_run(&tmp.0, "run-logretry");
    let catalog = make_catalog(&tmp.0);
    let docker = FakeDocker::new();

    // 1. Transient failure: container stays alive until next poll saves logs, then gets removed.
    let s1 = job_start_with(
        &run,
        &catalog,
        &JobStartRequest { request_id: "req-transient".into(), job: "repo_build".into(), paths: BTreeMap::new(), ..Default::default() },
        &docker,
        1000,
    )
    .unwrap();
    docker.append_output(&s1.job.container_name, b"must not be lost\n", b"");
    docker.finish_container(&s1.job.container_name, 0);
    docker.state.lock().unwrap().fail_next_logs = 1;

    let p1 = job_status_with(
        &run,
        &JobStatusRequest { job_id: s1.job.job_id.clone(), cursor: None, max_bytes: None, ..Default::default() },
        &docker,
        1010,
    )
    .unwrap();
    assert_eq!(p1.state, JobState::Succeeded);
    assert!(docker.has_container(&s1.job.container_name), "container must stay until logs save");
    assert_eq!(docker.rm_call_count(), 0);

    let p2 = job_status_with(
        &run,
        &JobStatusRequest { job_id: s1.job.job_id.clone(), cursor: None, max_bytes: None, ..Default::default() },
        &docker,
        1015,
    )
    .unwrap();
    assert_eq!(p2.stdout, "must not be lost\n");
    assert!(!docker.has_container(&s1.job.container_name), "container removed after logs saved");
    assert_eq!(docker.rm_call_count(), 1);

    // 2. Persistent failure stops retrying after MAX_LOG_SAVE_ATTEMPTS and removes container.
    let s2 = job_start_with(
        &run,
        &catalog,
        &JobStartRequest { request_id: "req-persistent".into(), job: "repo_build".into(), paths: BTreeMap::new(), ..Default::default() },
        &docker,
        2000,
    )
    .unwrap();
    docker.finish_container(&s2.job.container_name, 0);
    docker.state.lock().unwrap().fail_next_logs = (MAX_LOG_SAVE_ATTEMPTS as usize) + 5;

    for attempt in 1..MAX_LOG_SAVE_ATTEMPTS {
        let _ = job_status_with(
            &run,
            &JobStatusRequest { job_id: s2.job.job_id.clone(), cursor: None, max_bytes: None, ..Default::default() },
            &docker,
            2000 + u64::from(attempt),
        )
        .unwrap();
        assert!(docker.has_container(&s2.job.container_name), "kept on attempt {attempt}");
    }
    let final_st = job_status_with(
        &run,
        &JobStatusRequest { job_id: s2.job.job_id.clone(), cursor: None, max_bytes: None, ..Default::default() },
        &docker,
        2010,
    )
    .unwrap();
    assert!(!docker.has_container(&s2.job.container_name), "removed once retry cap reached");
    assert!(final_st
        .error
        .as_deref()
        .is_some_and(|e| e.contains("failed to save container logs")));
}

#[test]
fn two_concurrent_job_stops_serialize_under_run_lock_and_save_logs_once() {
    let tmp = TempDir::new("concurrent-stops");
    let run = make_run(&tmp.0, "run-2stops");
    let catalog = make_catalog(&tmp.0);
    let docker = FakeDocker::new();

    let started = job_start_with(
        &run,
        &catalog,
        &JobStartRequest {
            request_id: "req-2stops".into(),
            job: "repo_build".into(),
            paths: BTreeMap::new(),
            ..Default::default()
        },
        &docker,
        1000,
    )
    .unwrap();
    docker.append_output(&started.job.container_name, b"final stdout\n", b"final stderr\n");
    docker.state.lock().unwrap().stop_delay_ms = 60;

    let (r1, d1, j1) = (run.clone(), docker.clone(), started.job.job_id.clone());
    let (r2, d2, j2) = (run.clone(), docker.clone(), started.job.job_id.clone());

    let h1 = std::thread::spawn(move || {
        job_stop_with(
            &r1,
            &JobStopRequest { job_id: j1, cursor: None, max_bytes: None },
            &d1,
            1010,
        )
    });
    let h2 = std::thread::spawn(move || {
        job_stop_with(
            &r2,
            &JobStopRequest { job_id: j2, cursor: None, max_bytes: None },
            &d2,
            1010,
        )
    });

    let res1 = h1.join().unwrap().unwrap();
    let res2 = h2.join().unwrap().unwrap();
    for res in [&res1, &res2] {
        assert_eq!(res.state, JobState::Stopped);
        assert_eq!(res.stdout, "final stdout\n");
        assert_eq!(res.stderr, "final stderr\n");
    }
    assert_eq!(docker.stop_call_count(), 1);
    assert_eq!(docker.logs_call_count(), 1);
    assert_eq!(docker.rm_call_count(), 1);

    let rec_path = run
        .state
        .join("jobs")
        .join("records")
        .join(format!("{}.json", started.job.job_id));
    let rec: serde_json::Value = serde_json::from_slice(&fs::read(rec_path).unwrap()).unwrap();
    assert_eq!(rec["logs_saved"], true);
    assert_eq!(rec["container_removed"], true);
}

#[test]
fn status_call_during_slow_start_answers_within_one_second() {
    let tmp = TempDir::new("slow-start-status");
    let run = make_run(&tmp.0, "run-slow");
    let catalog = make_catalog(&tmp.0);
    let docker = FakeDocker::new();

    let j1 = job_start_with(
        &run,
        &catalog,
        &JobStartRequest {
            request_id: "req-fast".into(),
            job: "repo_build".into(),
            paths: BTreeMap::new(),
            ..Default::default()
        },
        &docker,
        1000,
    )
    .unwrap();
    docker.append_output(&j1.job.container_name, b"j1 running\n", b"");

    // Second job simulates a slow docker run (1.5s) while lock must be free.
    docker.state.lock().unwrap().run_delay_ms = 1500;
    let (r_bg, c_bg, d_bg) = (run.clone(), catalog.clone(), docker.clone());
    let slow_handle = std::thread::spawn(move || {
        job_start_with(
            &r_bg,
            &c_bg,
            &JobStartRequest {
                request_id: "req-slow".into(),
                job: "package_networks".into(),
                paths: BTreeMap::new(),
                ..Default::default()
            },
            &d_bg,
            1005,
        )
    });

    // Wait until the slow docker run has actually been entered (lock already released).
    let wait_start = Instant::now();
    while docker.run_call_count() < 2 && wait_start.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(docker.run_call_count(), 2);

    let t0 = Instant::now();
    let st1 = job_status_with(
        &run,
        &JobStatusRequest { job_id: j1.job.job_id.clone(), cursor: None, max_bytes: None, ..Default::default() },
        &docker,
        1006,
    )
    .unwrap();
    let slow_jid = derive_job_id(&run.id, "req-slow");
    let st2 = job_status_with(
        &run,
        &JobStatusRequest { job_id: slow_jid.clone(), cursor: None, max_bytes: None, ..Default::default() },
        &docker,
        1006,
    )
    .unwrap();
    let elapsed = t0.elapsed();

    assert_eq!(st1.state, JobState::Running);
    assert_eq!(st1.stdout, "j1 running\n");
    assert_eq!(st2.state, JobState::Running);
    assert!(
        elapsed < Duration::from_secs(1),
        "job_status took {:?} while slow docker run was in progress",
        elapsed
    );

    let started2 = slow_handle.join().unwrap().unwrap();
    assert_eq!(started2.job.job_id, slow_jid);
    assert_eq!(started2.job.state, JobState::Running);
    assert!(started2.job.container_id.is_some());
}

#[test]
fn windows_verbatim_and_unc_prefixes_stripped_from_all_docker_mounts() {
    let tmp = TempDir::new("win-verbatim");
    let state = tmp.0.join("state");
    fs::create_dir_all(&state).unwrap();
    let run = Run {
        id: "run-win".to_string(),
        root: PathBuf::from(r"\\?\C:\runs\r1\workspace"),
        state,
    };
    fs::write(
        run.state.join("run.json"),
        serde_json::to_vec(&json!({
            "repo": true,
            "repo_dir": r"\\?\UNC\fileserver\share\game-repo"
        }))
        .unwrap(),
    )
    .unwrap();

    let catalog = make_catalog(&tmp.0);
    let mut spec = catalog.get("repo_build").unwrap().clone();
    spec.mount_repo_ro = true;
    spec.read_only_mounts = vec![
        ReadOnlyMount {
            host_path: PathBuf::from(r"\\?\unc\toolsrv\share\tools"),
            container_path: "/t1".into(),
        },
        ReadOnlyMount {
            host_path: PathBuf::from(r"\\?\D:\tools"),
            container_path: "/t2".into(),
        },
    ];

    let req = JobStartRequest {
        request_id: "req-win".into(),
        job: "repo_build".into(),
        ..Default::default()
    };
    let args =
        build_docker_run_args_for_request(&run, &spec, "hmcp-win-1", "job-win", 5000, &req)
            .unwrap();

    assert!(
        !args.iter().any(|a| a.contains(r"\\?\")),
        "verbatim prefix leaked into docker args: {args:?}"
    );
    let mounts: Vec<&str> = args
        .windows(2)
        .filter(|w| w[0] == "--mount")
        .map(|w| w[1].as_str())
        .collect();
    assert!(mounts.contains(&r"type=bind,source=C:\runs\r1\workspace,target=/work"), "{mounts:?}");
    assert!(
        mounts.contains(&r"type=bind,source=\\fileserver\share\game-repo,target=/repo,readonly"),
        "{mounts:?}"
    );
    assert!(
        mounts.contains(&r"type=bind,source=\\toolsrv\share\tools,target=/t1,readonly"),
        "{mounts:?}"
    );
    assert!(mounts.contains(&r"type=bind,source=D:\tools,target=/t2,readonly"), "{mounts:?}");
}

#[test]
fn hala_pla_catalog_repo_build_qa_browser_and_package_networks_args_and_guards() {
    let tmp = TempDir::new("hala-pla");
    let run = make_run(&tmp.0, "run-pla");
    let repo_dir = tmp.0.join("game-repo");
    fs::create_dir_all(&repo_dir).unwrap();
    fs::write(run.root.join("introspection_plan.json"), "{}").unwrap();
    fs::create_dir_all(run.root.join("dist")).unwrap();
    fs::write(run.root.join("dist/index.html"), "<html/>").unwrap();
    fs::write(run.root.join("dist/level2.html"), "<html/>").unwrap();
    fs::write(run.root.join("dist/game.html"), "<html/>").unwrap();

    let catalog = JobCatalog::hala_pla_catalog("hala-pla-worker:latest");
    catalog.validate().unwrap();

    // 1. repo_build: requires repo_dir in run.state/run.json and refuses unsafe repo_dir.
    let rb_spec = catalog.get("repo_build").unwrap();
    let mut rb_paths = BTreeMap::new();
    rb_paths.insert("plan".into(), "introspection_plan.json".into());
    rb_paths.insert("out_dir".into(), "out".into());
    rb_paths.insert("out_html".into(), "out/game.html".into());
    rb_paths.insert("manifest".into(), "out/manifest.json".into());
    let rb_req = JobStartRequest {
        request_id: "req-rb".into(),
        job: "repo_build".into(),
        paths: rb_paths,
        ..Default::default()
    };
    assert!(matches!(
        build_docker_run_args_for_request(&run, rb_spec, "hmcp-rb-1", "job-rb", 5000, &rb_req),
        Err(JobError::InvalidConfig(_))
    ));

    let save_repo = |dir: PathBuf| {
        RunConfig {
            goal: None,
            edit_scope: None,
            adjustment_prompt: None,
            layers_dir: None,
            stack: None,
            repo: true,
            repo_dir: Some(dir),
            checks: BTreeMap::new(),
        ..Default::default()
        }
        .save(&run)
        .unwrap();
    };
    save_repo(repo_dir.clone());
    let rb_args =
        build_docker_run_args_for_request(&run, rb_spec, "hmcp-rb-1", "job-rb", 5000, &rb_req)
            .unwrap();
    assert!(has_flag_pair(&rb_args, "--network", "none"));
    assert!(rb_args.iter().any(|a| a == "--read-only"));
    assert!(has_flag_pair(&rb_args, "--tmpfs", "/tmp"));
    assert!(has_flag_pair(&rb_args, "--tmpfs", "/home/node"));
    assert!(has_flag_pair(&rb_args, "-w", "/app"));
    assert!(has_flag_pair(&rb_args, "--user", "1000:1000"));
    assert!(has_flag_pair(&rb_args, "-e", "HOME=/home/node"));
    assert!(has_flag_pair(&rb_args, "--entrypoint", "./node_modules/.bin/tsx"));
    assert!(rb_args.iter().any(|a| a.ends_with(",target=/repo,readonly")));
    assert!(has_flag_pair(&rb_args, "--repo", "/repo"));
    assert!(has_flag_pair(&rb_args, "--cache-dir", "/tmp/vite-cache"));
    assert!(has_flag_pair(&rb_args, "--plan", "/work/introspection_plan.json"));
    assert!(has_flag_pair(&rb_args, "--out-dir", "/work/out"));
    assert!(has_flag_pair(&rb_args, "--out-html", "/work/out/game.html"));
    assert!(has_flag_pair(&rb_args, "--manifest", "/work/out/manifest.json"));

    for bad_repo in [
        tmp.0.clone(),
        run.state.join("nested"),
        PathBuf::from("/var/run/docker.sock"),
    ] {
        save_repo(bad_repo);
        assert!(matches!(
            build_docker_run_args_for_request(&run, rb_spec, "hmcp-rb-bad", "job-rb", 5000, &rb_req),
            Err(JobError::InvalidConfig(_))
        ));
    }

    // 2. qa_browser: shm-size, timeouts, extra_pages, float/bool options, and bounds.
    let qa_spec = catalog.get("qa_browser").unwrap();
    let mut qa_paths = BTreeMap::new();
    qa_paths.insert("page".into(), "dist/index.html".into());
    qa_paths.insert("screenshot_dir".into(), "shots".into());
    let qa_default_req = JobStartRequest {
        request_id: "req-qa-def".into(),
        job: "qa_browser".into(),
        paths: qa_paths.clone(),
        ..Default::default()
    };
    let qa_def_args = build_docker_run_args_for_request(
        &run,
        qa_spec,
        "hmcp-qa-1",
        "job-qa-1",
        5000,
        &qa_default_req,
    )
    .unwrap();
    assert!(has_flag_pair(&qa_def_args, "--shm-size", "256m"));
    assert!(has_flag_pair(&qa_def_args, "--memory", "2048m"));
    assert!(has_flag_pair(&qa_def_args, "--pids-limit", "256"));
    assert!(qa_def_args.iter().any(|a| a == "--read-only"));
    assert!(has_flag_pair(&qa_def_args, "--network", "none"));
    assert!(has_flag_pair(&qa_def_args, "-w", "/app"));
    assert!(has_flag_pair(&qa_def_args, "--entrypoint", "/opt/venv/bin/python"));
    assert!(qa_def_args.iter().any(|a| a == "/work/dist/index.html"));
    assert!(has_flag_pair(&qa_def_args, "--screenshot-dir", "/work/shots"));
    assert!(has_flag_pair(&qa_def_args, "--ready-timeout-ms", "20000"));
    assert!(has_flag_pair(&qa_def_args, "--bot-timeout-ms", "25000"));

    let mut qa_lists = BTreeMap::new();
    qa_lists.insert("extra_pages".into(), vec!["dist/level2.html".into()]);
    let mut qa_opts = BTreeMap::new();
    qa_opts.insert("ready_timeout_ms".into(), json!(45_000));
    qa_opts.insert("bot_timeout_ms".into(), json!(50_000));
    qa_opts.insert("min_fps_block".into(), json!(15.5));
    qa_opts.insert("prefer_gpu".into(), json!(true));
    let qa_custom_req = JobStartRequest {
        request_id: "req-qa-cust".into(),
        job: "qa_browser".into(),
        paths: qa_paths.clone(),
        path_lists: qa_lists,
        options: qa_opts,
    };
    let qa_cust_args = build_docker_run_args_for_request(
        &run,
        qa_spec,
        "hmcp-qa-2",
        "job-qa-2",
        5000,
        &qa_custom_req,
    )
    .unwrap();
    assert!(qa_cust_args.iter().any(|a| a == "/work/dist/level2.html"));
    assert!(has_flag_pair(&qa_cust_args, "--ready-timeout-ms", "45000"));
    assert!(has_flag_pair(&qa_cust_args, "--bot-timeout-ms", "50000"));
    assert!(has_flag_pair(&qa_cust_args, "--min-fps-block", "15.5"));
    assert!(qa_cust_args.iter().any(|a| a == "--prefer-gpu"));
    assert!(effective_timeout_secs(qa_spec, &qa_custom_req) > (45_000 + 50_000) * 2 / 1000);

    for (k, v) in [
        ("ready_timeout_ms", json!(1500.5)),
        ("ready_timeout_ms", json!(500)),
        ("bot_timeout_ms", json!(70_000)),
        ("min_fps_block", json!(-1.0)),
    ] {
        let mut opts = BTreeMap::new();
        opts.insert(k.into(), v);
        let bad_req = JobStartRequest {
            request_id: "req-qa-bad".into(),
            job: "qa_browser".into(),
            paths: qa_paths.clone(),
            options: opts,
            ..Default::default()
        };
        assert!(matches!(
            build_docker_run_args_for_request(&run, qa_spec, "hmcp-qa-bad", "job-bad", 5000, &bad_req),
            Err(JobError::InvalidOption { .. })
        ));
    }
    let mut unknown_opts = BTreeMap::new();
    unknown_opts.insert("shell_cmd".into(), json!("id"));
    assert!(matches!(
        build_docker_run_args_for_request(
            &run,
            qa_spec,
            "hmcp-qa-unk",
            "job-unk",
            5000,
            &JobStartRequest {
                request_id: "req-qa-unk".into(),
                job: "qa_browser".into(),
                paths: qa_paths,
                options: unknown_opts,
                ..Default::default()
            }
        ),
        Err(JobError::UnknownOption { .. })
    ));

    // 3. package_networks: csv enum allowlist, http url, enum orientation, bool flag.
    let pkg_spec = catalog.get("package_networks").unwrap();
    let mut pkg_paths = BTreeMap::new();
    pkg_paths.insert("input".into(), "dist/game.html".into());
    pkg_paths.insert("out_dir".into(), "pkg".into());
    let pkg_def_args = build_docker_run_args_for_request(
        &run,
        pkg_spec,
        "hmcp-pkg-1",
        "job-pkg-1",
        5000,
        &JobStartRequest {
            request_id: "req-pkg-def".into(),
            job: "package_networks".into(),
            paths: pkg_paths.clone(),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(has_flag_pair(&pkg_def_args, "--input", "/work/dist/game.html"));
    assert!(has_flag_pair(&pkg_def_args, "--out-dir", "/work/pkg"));
    assert!(has_flag_pair(&pkg_def_args, "--networks", "meta,mraid,google,mintegral"));

    let mut pkg_opts = BTreeMap::new();
    pkg_opts.insert("networks".into(), json!("meta,google"));
    pkg_opts.insert("store_url".into(), json!("https://example.com/app"));
    pkg_opts.insert("orientation".into(), json!("portrait"));
    pkg_opts.insert("strict_recommended".into(), json!(true));
    let pkg_cust_args = build_docker_run_args_for_request(
        &run,
        pkg_spec,
        "hmcp-pkg-2",
        "job-pkg-2",
        5000,
        &JobStartRequest {
            request_id: "req-pkg-cust".into(),
            job: "package_networks".into(),
            paths: pkg_paths.clone(),
            options: pkg_opts,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(has_flag_pair(&pkg_cust_args, "--networks", "meta,google"));
    assert!(has_flag_pair(&pkg_cust_args, "--store-url", "https://example.com/app"));
    assert!(has_flag_pair(&pkg_cust_args, "--orientation", "portrait"));
    assert!(pkg_cust_args.iter().any(|a| a == "--strict-recommended"));

    for (k, v) in [
        ("networks", json!("meta,tiktok")),
        ("store_url", json!("javascript:alert(1)")),
        ("orientation", json!("diagonal")),
    ] {
        let mut opts = BTreeMap::new();
        opts.insert(k.into(), v);
        assert!(matches!(
            build_docker_run_args_for_request(
                &run,
                pkg_spec,
                "hmcp-pkg-bad",
                "job-pkg-bad",
                5000,
                &JobStartRequest {
                    request_id: "req-pkg-bad".into(),
                    job: "package_networks".into(),
                    paths: pkg_paths.clone(),
                    options: opts,
                    ..Default::default()
                }
            ),
            Err(JobError::InvalidOption { .. })
        ));
    }
}

#[test]
fn qa_browser_exit_zero_uses_stdout_json_ok_field() {
    let tmp = TempDir::new("qa-json-ok");
    let run = make_run(&tmp.0, "run-qa-ok");
    fs::create_dir_all(run.root.join("dist")).unwrap();
    fs::write(run.root.join("dist/index.html"), "<html/>").unwrap();
    let catalog = JobCatalog::hala_pla_catalog("hala-pla-worker:latest");
    let docker = FakeDocker::new();

    let run_case = |req_id: &str, stdout: &[u8], now: u64| {
        let mut paths = BTreeMap::new();
        paths.insert("page".into(), "dist/index.html".into());
        paths.insert("screenshot_dir".into(), "shots".into());
        let started = job_start_with(
            &run,
            &catalog,
            &JobStartRequest {
                request_id: req_id.into(),
                job: "qa_browser".into(),
                paths,
                ..Default::default()
            },
            &docker,
            now,
        )
        .unwrap();
        docker.append_output(&started.job.container_name, stdout, b"");
        docker.finish_container(&started.job.container_name, 0);
        job_status_with(
            &run,
            &JobStatusRequest { job_id: started.job.job_id, cursor: None, max_bytes: None, ..Default::default() },
            &docker,
            now + 5,
        )
        .unwrap()
    };

    let ok_st = run_case("req-ok-true", br#"{"ok": true, "fps": 60}"#, 1000);
    assert_eq!(ok_st.state, JobState::Succeeded);
    assert_eq!(ok_st.exit_code, Some(0));

    let fail_st = run_case("req-ok-false", br#"{"ok": false, "reason": "black screen"}"#, 2000);
    assert_eq!(fail_st.state, JobState::Failed);
    assert_eq!(fail_st.exit_code, Some(0));
    assert!(fail_st.error.as_deref().is_some_and(|e| e.contains("ok")));

    let missing_st = run_case("req-ok-missing", br#"{"pages": []}"#, 3000);
    assert_eq!(missing_st.state, JobState::Failed);
    assert_eq!(missing_st.exit_code, Some(0));
    assert!(missing_st.error.as_deref().is_some_and(|e| e.contains("ok")));
}

#[test]
fn running_job_advances_next_cursor_live_and_reports_elapsed_ms() {
    let tmp = TempDir::new("cursor-live");
    let run = make_run(&tmp.0, "run-cursor-live");
    let catalog = make_catalog(&tmp.0);
    let docker = FakeDocker::new();

    let started = job_start_with(
        &run,
        &catalog,
        &JobStartRequest { request_id: "req-live-cur".into(), job: "repo_build".into(), ..Default::default() },
        &docker,
        1000,
    )
    .unwrap();
    let jid = started.job.job_id.clone();
    let cname = started.job.container_name.clone();

    // Silent running job keeps cursor at 0:0 while elapsed_ms advances.
    let s0 = job_status_with(
        &run,
        &JobStatusRequest { job_id: jid.clone(), ..Default::default() },
        &docker,
        1005,
    )
    .unwrap();
    assert_eq!(s0.state, JobState::Running);
    assert_eq!(s0.next_cursor, "0:0");
    assert_eq!(s0.output, "");
    assert_eq!(s0.elapsed_ms, 5_000);

    // As soon as the running container prints stdout/stderr, docker logs is read live and cursor advances.
    docker.append_output(&cname, b"step1", b"");
    let s1 = job_status_with(
        &run,
        &JobStatusRequest { job_id: jid.clone(), cursor: Some(s0.next_cursor), ..Default::default() },
        &docker,
        1007,
    )
    .unwrap();
    assert_eq!(s1.state, JobState::Running);
    assert_eq!(s1.output, "step1");
    assert_eq!(s1.next_cursor, "5:0");
    assert_eq!(s1.elapsed_ms, 7_000);

    docker.append_output(&cname, b"", b"warn");
    let s2 = job_status_with(
        &run,
        &JobStatusRequest { job_id: jid.clone(), cursor: Some(s1.next_cursor), ..Default::default() },
        &docker,
        1008,
    )
    .unwrap();
    assert_eq!(s2.state, JobState::Running);
    assert_eq!(s2.output, "warn");
    assert_eq!(s2.next_cursor, "5:4");
    assert_eq!(s2.elapsed_ms, 8_000);

    // Ended job freezes elapsed_ms at finish time.
    docker.finish_container(&cname, 0);
    let s3 = job_status_with(
        &run,
        &JobStatusRequest { job_id: jid.clone(), cursor: Some(s2.next_cursor.clone()), ..Default::default() },
        &docker,
        1012,
    )
    .unwrap();
    assert_eq!(s3.state, JobState::Succeeded);
    assert_eq!(s3.elapsed_ms, 12_000);

    let s4 = job_status_with(
        &run,
        &JobStatusRequest { job_id: jid, cursor: Some(s2.next_cursor), ..Default::default() },
        &docker,
        1099,
    )
    .unwrap();
    assert_eq!(s4.elapsed_ms, 12_000);
}

#[test]
fn job_status_wait_ms_wakes_early_without_holding_lock_and_bounds_wait() {
    let tmp = TempDir::new("wait-ms");
    let run = make_run(&tmp.0, "run-wait");
    let catalog = make_catalog(&tmp.0);
    let docker = FakeDocker::new();

    let started = job_start_with(
        &run,
        &catalog,
        &JobStartRequest { request_id: "req-wait-1".into(), job: "repo_build".into(), ..Default::default() },
        &docker,
        2000,
    )
    .unwrap();
    let jid = started.job.job_id.clone();
    let cname = started.job.container_name.clone();

    // Above 25000 ms is refused.
    assert!(matches!(
        job_status_with(
            &run,
            &JobStatusRequest { job_id: jid.clone(), wait_ms: Some(MAX_STATUS_WAIT_MS + 1), ..Default::default() },
            &docker,
            2000,
        ),
        Err(JobError::InvalidRequest(_))
    ));

    // 1. Wakes immediately when new output arrives after cursor.
    let d_out = docker.clone();
    let c_out = cname.clone();
    let writer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(60));
        d_out.append_output(&c_out, b"building\n", b"");
    });
    let t0 = Instant::now();
    let st_out = job_status_with(
        &run,
        &JobStatusRequest { job_id: jid.clone(), wait_ms: Some(5_000), ..Default::default() },
        &docker,
        2000,
    )
    .unwrap();
    let wake_out = t0.elapsed();
    writer.join().unwrap();
    assert_eq!(st_out.state, JobState::Running);
    assert_eq!(st_out.output, "building\n");
    assert_eq!(st_out.next_cursor, "9:0");
    assert!(wake_out < Duration::from_secs(2), "waited too long on output: {wake_out:?}");

    // 2. While waiting with wait_ms, sibling calls stay unblocked and state change wakes immediately.
    let (r_bg, d_bg, j_bg, cur_bg) = (run.clone(), docker.clone(), jid.clone(), st_out.next_cursor.clone());
    let waiter = std::thread::spawn(move || {
        let t = Instant::now();
        let st = job_status_with(
            &r_bg,
            &JobStatusRequest { job_id: j_bg, cursor: Some(cur_bg), wait_ms: Some(5_000), ..Default::default() },
            &d_bg,
            2001,
        )
        .unwrap();
        (st, t.elapsed())
    });
    std::thread::sleep(Duration::from_millis(60));
    let sib_t0 = Instant::now();
    let sibling = job_start_with(
        &run,
        &catalog,
        &JobStartRequest { request_id: "req-wait-sib".into(), job: "package_networks".into(), ..Default::default() },
        &docker,
        2001,
    )
    .unwrap();
    assert!(
        sib_t0.elapsed() < Duration::from_secs(1),
        "sibling job_start blocked while job_status waited"
    );
    docker.finish_container(&cname, 0);
    let (st_done, wake_done) = waiter.join().unwrap();
    assert_eq!(st_done.state, JobState::Succeeded);
    assert!(wake_done < Duration::from_secs(2), "waited too long on state change: {wake_done:?}");

    // 3. Silent running job returns once wait_ms elapses, updating elapsed_ms.
    let t_idle = Instant::now();
    let st_idle = job_status_with(
        &run,
        &JobStatusRequest { job_id: sibling.job.job_id, wait_ms: Some(80), ..Default::default() },
        &docker,
        2001,
    )
    .unwrap();
    let idle_dur = t_idle.elapsed();
    assert_eq!(st_idle.state, JobState::Running);
    assert_eq!(st_idle.output, "");
    assert!(idle_dur >= Duration::from_millis(60) && idle_dur < Duration::from_secs(2), "{idle_dur:?}");
    assert!(st_idle.elapsed_ms >= 60, "expected elapsed_ms >= 60, got {}", st_idle.elapsed_ms);
}

#[test]
fn check_stdout_json_ok_omitted_when_false_and_tools_expose_wait_ms() {
    let tmp = TempDir::new("json-ok-flag");
    let run = make_run(&tmp.0, "run-flag");
    let repo_dir = tmp.0.join("repo");
    fs::create_dir_all(repo_dir.join("node_modules/.cache")).unwrap();
    fs::write(run.root.join("plan.json"), "{}").unwrap();
    fs::write(run.root.join("page.html"), "<html/>").unwrap();
    RunConfig {
        goal: None,
        edit_scope: None,
        adjustment_prompt: None,
        layers_dir: None,
        stack: None,
        repo: true,
        repo_dir: Some(repo_dir),
        checks: BTreeMap::new(),
        ..Default::default()
    }
    .save(&run)
    .unwrap();

    let catalog = JobCatalog::hala_pla_catalog("hala-pla-worker:latest");
    save_run_catalog(&run, &catalog).unwrap();
    let docker = FakeDocker::new();

    let rb = call_with(
        &run,
        "job_start",
        &json!({
            "request_id": "req-rb-flag",
            "job": "repo_build",
            "paths": { "plan": "plan.json", "out_dir": "out" }
        }),
        &docker,
        1000,
    )
    .unwrap()
    .unwrap();
    assert!(
        !rb["job"].as_object().unwrap().contains_key("check_stdout_json_ok"),
        "check_stdout_json_ok must be omitted when false: {rb}"
    );

    let qa = call_with(
        &run,
        "job_start",
        &json!({
            "request_id": "req-qa-flag",
            "job": "qa_browser",
            "paths": { "page": "page.html", "screenshot_dir": "shots" }
        }),
        &docker,
        1001,
    )
    .unwrap()
    .unwrap();
    assert_eq!(qa["job"]["check_stdout_json_ok"], json!(true));

    let list = tools();
    let start_tool = list.iter().find(|t| t["name"] == "job_start").unwrap();
    assert!(start_tool["description"].as_str().unwrap().contains("check_stdout_json_ok"));
    let status_tool = list.iter().find(|t| t["name"] == "job_status").unwrap();
    let wait_prop = &status_tool["inputSchema"]["properties"]["wait_ms"];
    assert_eq!(wait_prop["minimum"], json!(0));
    assert_eq!(wait_prop["maximum"], json!(MAX_STATUS_WAIT_MS));
}

#[test]
fn job_start_tools_brief_and_refusals_advertise_catalog_and_argument_schemas() {
    let tmp = TempDir::new("advertise-catalog");
    let run = make_run(&tmp.0, "run-adv");
    fs::write(run.root.join("game.html"), "<html/>").unwrap();
    let docker = FakeDocker::new();
    // Comment: repo_build needs a run with a repo, so the refusal checked below is the one for a missing path, not for a missing repo_dir
    let repo_dir = tmp.0.join("game-repo");
    fs::create_dir_all(&repo_dir).unwrap();
    RunConfig {
        goal: None,
        edit_scope: None,
        adjustment_prompt: None,
        layers_dir: None,
        stack: None,
        repo: true,
        repo_dir: Some(repo_dir),
        checks: BTreeMap::new(),
        ..Default::default()
    }
    .save(&run)
    .unwrap();

    // Before a catalog is installed, brief_job_names returns an empty list.
    assert!(brief_job_names(&run).is_empty());

    let catalog = JobCatalog::hala_pla_catalog("hala-pla-worker:latest");
    save_run_catalog(&run, &catalog).unwrap();
    assert_eq!(
        brief_job_names(&run),
        vec!["plan_check", "repo_build", "qa_browser", "package_networks"]
    );

    // tools_for_run tailors job_start's schema enum and description to the run's catalog.
    let run_tools = tools_for_run(&run);
    let start_tool = run_tools.iter().find(|t| t["name"] == "job_start").unwrap();
    assert_eq!(
        start_tool["inputSchema"]["properties"]["job"]["enum"],
        json!(["plan_check", "repo_build", "qa_browser", "package_networks"])
    );
    let desc = start_tool["description"].as_str().unwrap();
    for expected in [
        "repo_build:",
        "qa_browser:",
        "package_networks:",
        "plan (existing workspace-relative path, required",
        "out_dir (workspace-relative output path, required",
        "extra_pages (array of workspace-relative paths",
        "ready_timeout_ms (integer (1000..=60000), optional, default 20000",
        "networks (comma-separated from [meta, mraid, google, mintegral]",
        "example:",
    ] {
        assert!(desc.contains(expected), "missing '{expected}' in job_start description:\n{desc}");
    }

    // Unknown job refusal lists every offered job and its usage.
    let unk_err = call_with(
        &run,
        "job_start",
        &json!({ "request_id": "r-unk", "job": "build_it" }),
        &docker,
        1000,
    )
    .unwrap()
    .unwrap_err();
    for expected in ["unknown job: build_it", "repo_build:", "qa_browser:", "package_networks:", "example:"] {
        assert!(unk_err.contains(expected), "missing '{expected}' in refusal:\n{unk_err}");
    }

    // Missing required path param refusal includes the job's expected paths and example.
    let miss_err = call_with(
        &run,
        "job_start",
        &json!({ "request_id": "r-miss", "job": "repo_build", "paths": {} }),
        &docker,
        1001,
    )
    .unwrap()
    .unwrap_err();
    for expected in ["requires path parameter", "plan (", "out_dir (", "example:"] {
        assert!(miss_err.contains(expected), "missing '{expected}' in refusal:\n{miss_err}");
    }

    // Invalid option refusal includes the job's option schema and example.
    let opt_err = call_with(
        &run,
        "job_start",
        &json!({
            "request_id": "r-opt",
            "job": "package_networks",
            "paths": { "input": "game.html", "out_dir": "pkg" },
            "options": { "orientation": "diagonal" }
        }),
        &docker,
        1002,
    )
    .unwrap()
    .unwrap_err();
    for expected in ["invalid option 'orientation'", "enum [both, portrait, landscape]", "example:"] {
        assert!(opt_err.contains(expected), "missing '{expected}' in refusal:\n{opt_err}");
    }

    // Wrong top-level argument refusal also guides the caller.
    let key_err = call_with(
        &run,
        "job_start",
        &json!({ "request_id": "r-key", "job": "qa_browser", "bogus": 1 }),
        &docker,
        1003,
    )
    .unwrap()
    .unwrap_err();
    assert!(key_err.contains("does not accept argument 'bogus'"));
    assert!(key_err.contains("screenshot_dir"));
}

#[test]
fn job_start_schema_brief_and_refusals_never_leak_image_mounts_host_paths_or_docker_options() {
    let tmp = TempDir::new("no-leak");
    let root = tmp.0.join("secret-run-root");
    let state = tmp.0.join("state");
    let repo_dir = tmp.0.join("secret-game-repo");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&state).unwrap();
    fs::create_dir_all(&repo_dir).unwrap();
    fs::write(root.join("game.html"), "<html/>").unwrap();
    let run = Run {
        id: "run-noleak".to_string(),
        root,
        state,
    };
    RunConfig {
        goal: None,
        edit_scope: None,
        adjustment_prompt: None,
        layers_dir: None,
        stack: None,
        repo: true,
        repo_dir: Some(repo_dir),
        checks: BTreeMap::new(),
        ..Default::default()
    }
    .save(&run)
    .unwrap();

    let mut catalog = JobCatalog::hala_pla_catalog("secret-registry.internal/corp/worker:9.9");
    catalog.jobs[0].read_only_mounts.push(ReadOnlyMount {
        host_path: PathBuf::from("/srv/secret-host-tools"),
        container_path: "/secret-mount".into(),
    });
    catalog.jobs[0].command = vec![
        "./secret-runner".into(),
        "secret-internal-script.ts".into(),
        "--secret-fixed-flag".into(),
    ];
    catalog.jobs[0]
        .env
        .insert("SECRET_ENV_KEY".into(), "SECRET_ENV_VAL".into());
    catalog.jobs[0].workdir = "/secret-workdir".into();
    catalog.jobs[0].tmpfs = vec!["/secret-tmpfs".into()];
    catalog.jobs[0].path_params[0].flag = Some("--secret-plan-flag".into());
    catalog.jobs[2].option_params[0].flag = "--secret-opt-flag".into();
    catalog.validate().unwrap();
    save_run_catalog(&run, &catalog).unwrap();

    let docker = FakeDocker::new();
    let surfaces = vec![
        serde_json::to_string(&tools_for_run(&run)).unwrap(),
        serde_json::to_string(&tools_for_catalog(&catalog)).unwrap(),
        serde_json::to_string(&brief_job_names(&run)).unwrap(),
        call_with(
            &run,
            "job_start",
            &json!({ "request_id": "r1", "job": "nope" }),
            &docker,
            1000,
        )
        .unwrap()
        .unwrap_err(),
        call_with(
            &run,
            "job_start",
            &json!({ "request_id": "r2", "job": "repo_build", "paths": {} }),
            &docker,
            1001,
        )
        .unwrap()
        .unwrap_err(),
        call_with(
            &run,
            "job_start",
            &json!({
                "request_id": "r3",
                "job": "package_networks",
                "paths": { "input": "game.html", "out_dir": "pkg" },
                "options": { "networks": "tiktok" }
            }),
            &docker,
            1002,
        )
        .unwrap()
        .unwrap_err(),
        call_with(
            &run,
            "job_start",
            &json!({ "request_id": "r4", "job": "repo_build", "bad_arg": true }),
            &docker,
            1003,
        )
        .unwrap()
        .unwrap_err(),
    ];

    let forbidden = [
        "secret-registry.internal",
        "worker:9.9",
        "/srv/secret-host-tools",
        "/secret-mount",
        "secret-game-repo",
        "secret-run-root",
        "secret-runner",
        "secret-internal-script.ts",
        "--secret-fixed-flag",
        "--secret-plan-flag",
        "--secret-opt-flag",
        "SECRET_ENV_KEY",
        "SECRET_ENV_VAL",
        "/secret-workdir",
        "/secret-tmpfs",
        "--read-only",
        "--shm-size",
        "--memory",
        "--cap-drop",
        "1000:1000",
    ];
    for surface in &surfaces {
        for needle in forbidden {
            assert!(
                !surface.contains(needle),
                "forbidden internal detail '{needle}' leaked in:\n{surface}"
            );
        }
    }
}

/// One MCP request over plain HTTP/1.0, so the answer comes whole and unchunked.
async fn post_mcp(addr: std::net::SocketAddr, token: &str, payload: serde_json::Value) -> String {
    let token = token.to_string();
    tokio::task::spawn_blocking(move || {
        use std::io::{Read, Write};
        let body = serde_json::to_vec(&payload).unwrap();
        let mut s = std::net::TcpStream::connect(addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let head = format!(
            "POST /mcp HTTP/1.0\r\nHost: {addr}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nContent-Length: {}\r\n\r\n",
            body.len()
        );
        s.write_all(head.as_bytes()).unwrap();
        s.write_all(&body).unwrap();
        let mut raw = Vec::new();
        let _ = s.read_to_end(&mut raw);
        String::from_utf8_lossy(&raw).into_owned()
    })
    .await
    .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn tools_list_and_brief_over_http_name_the_runs_jobs() {
    let tmp = TempDir::new("http-jobs");
    let state_dir = tmp.0.join("runs");
    let store = RunStore::new(&state_dir);
    let created = store.create_run(CreateRunOptions::default()).unwrap();
    save_run_catalog(&created.run, &JobCatalog::hala_pla_catalog("hala-pla-worker:latest")).unwrap();
    let cfg = HttpConfig::loopback("127.0.0.1:0".parse().unwrap(), state_dir);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = build_router(&cfg, default_tool_modules());
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });

    let list = post_mcp(addr, &created.token, json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}})).await;
    assert!(list.starts_with("HTTP/1.") && list.contains(" 200 "), "tools/list: {list}");
    for job in ["plan_check", "repo_build", "qa_browser", "package_networks"] {
        assert!(list.contains(job), "tools/list does not name {job}: {list}");
    }
    let brief = post_mcp(
        addr,
        &created.token,
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "brief", "arguments": {}}}),
    )
    .await;
    assert!(brief.contains("jobs") && brief.contains("qa_browser") && brief.contains("package_networks"), "brief: {brief}");
    server.abort();
}

fn set_run_json(run: &Run, key: &str, value: serde_json::Value) {
    let path = run.state.join("run.json");
    let mut val: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    val[key] = value;
    fs::write(&path, serde_json::to_string(&val).unwrap()).unwrap();
}

fn flag_values<'a>(args: &'a [String], flag: &str) -> Vec<&'a str> {
    args.windows(2).filter(|w| w[0] == flag).map(|w| w[1].as_str()).collect()
}

fn pla_repo_run(tmp: &TempDir, id: &str) -> (Run, PathBuf) {
    let run = make_run(&tmp.0, id);
    let repo_dir = tmp.0.join(format!("{id}-repo"));
    fs::create_dir_all(&repo_dir).unwrap();
    fs::write(run.root.join("plan.json"), "{}").unwrap();
    RunConfig {
        goal: None,
        edit_scope: None,
        adjustment_prompt: None,
        layers_dir: None,
        stack: None,
        repo: true,
        repo_dir: Some(repo_dir.clone()),
        checks: BTreeMap::new(),
        ..Default::default()
    }
    .save(&run)
    .unwrap();
    save_run_catalog(&run, &JobCatalog::hala_pla_catalog("hala-pla-worker:latest")).unwrap();
    (run, repo_dir)
}

fn rb_request(id: &str) -> JobStartRequest {
    let mut paths = BTreeMap::new();
    paths.insert("plan".into(), "plan.json".into());
    paths.insert("out_dir".into(), "out".into());
    JobStartRequest { request_id: id.into(), job: "repo_build".into(), paths, ..Default::default() }
}

const PLA_TMPFS: &str = "/repo/node_modules/.cache:rw,nosuid,nodev,size=256m,uid=1000,gid=1000";

#[test]
fn repo_volume_is_mounted_read_only_in_place_of_the_bind_and_checked_before_start() {
    let tmp = TempDir::new("repo-volume");
    let (run, repo_dir) = pla_repo_run(&tmp, "run-vol");
    let catalog = JobCatalog::hala_pla_catalog("hala-pla-worker:latest");
    let spec = catalog.get("repo_build").unwrap();
    let req = rb_request("req-vol");

    // Without the option the repo folder is bound as before.
    let bind_args =
        build_docker_run_args_for_request(&run, spec, "hmcp-v-1", "job-v", 5000, &req).unwrap();
    let mounts = flag_values(&bind_args, "--mount");
    assert_eq!(mounts.len(), 2, "{mounts:?}");
    assert!(mounts[0].starts_with("type=bind,source=") && mounts[0].ends_with(",target=/work"), "{mounts:?}");
    assert!(mounts[1].starts_with("type=bind,source=") && mounts[1].ends_with(",target=/repo,readonly"), "{mounts:?}");
    assert_eq!(flag_values(&bind_args, "--tmpfs"), vec!["/tmp", "/home/node", PLA_TMPFS]);

    set_run_json(&run, "repo_volume", json!("pla-game-repo"));
    let args = build_docker_run_args_for_request(&run, spec, "hmcp-v-1", "job-v", 5000, &req).unwrap();
    let mounts = flag_values(&args, "--mount");
    assert_eq!(mounts.len(), 2, "{mounts:?}");
    assert!(mounts[0].starts_with("type=bind,source=") && mounts[0].ends_with(",target=/work"), "{mounts:?}");
    assert_eq!(mounts[1], "type=volume,source=pla-game-repo,target=/repo,readonly,volume-nocopy");
    assert!(!args.iter().any(|a| a.contains(repo_dir.to_str().unwrap())), "{args:?}");
    assert_eq!(flag_values(&args, "--tmpfs"), vec!["/tmp", "/home/node", PLA_TMPFS]);
    assert_eq!(flag_values(&args, "--network"), vec!["none"]);
    assert_eq!(flag_values(&args, "--user"), vec!["1000:1000"]);
    assert!(args.iter().any(|a| a == "--read-only"));

    for bad in ["a", "-v", "../x", "/var/lib/docker/volumes/x", r"C:\repo", "c:x", "a:b", "a,b", "a b", "vol/x", "x\n"] {
        set_run_json(&run, "repo_volume", json!(bad));
        assert!(
            matches!(
                build_docker_run_args_for_request(&run, spec, "hmcp-v-1", "job-v", 5000, &req),
                Err(JobError::InvalidConfig(_))
            ),
            "{bad:?}"
        );
    }
    set_run_json(&run, "repo_volume", json!(7));
    assert!(matches!(
        build_docker_run_args_for_request(&run, spec, "hmcp-v-1", "job-v", 5000, &req),
        Err(JobError::InvalidConfig(_))
    ));

    // A volume Docker does not have is refused before anything starts.
    set_run_json(&run, "repo_volume", json!("pla-game-repo"));
    let docker = FakeDocker::new();
    let err = job_start_with(&run, &catalog, &req, &docker, 1000).unwrap_err().to_string();
    assert!(
        err.contains("'pla-game-repo' does not exist") && err.contains("docker volume create pla-game-repo"),
        "{err}"
    );
    assert_eq!(docker.run_call_count(), 0);
    let inspect: Vec<String> = ["volume", "inspect", "--format", "{{.Name}}", "pla-game-repo"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    assert!(docker.calls().contains(&inspect));

    // With the volume there the job starts on it; repo_dir needs no node_modules/.cache, since only a bind is checked.
    docker.add_volume("pla-game-repo");
    let started = job_start_with(&run, &catalog, &req, &docker, 1000).unwrap();
    assert_eq!(started.job.state, JobState::Running);
    let run_args = docker
        .calls()
        .into_iter()
        .find(|c| c.first().map(String::as_str) == Some("run"))
        .unwrap();
    assert!(run_args.iter().any(|a| a == "type=volume,source=pla-game-repo,target=/repo,readonly,volume-nocopy"));
}

#[test]
fn repo_tmpfs_comes_only_from_the_catalog_and_names_a_missing_folder() {
    let catalog = JobCatalog::hala_pla_catalog("hala-pla-worker:latest");
    let base = catalog.get("repo_build").unwrap().clone();
    let refusal = |f: &dyn Fn(&mut harness_mcp::jobs::JobSpec)| -> String {
        let mut s = base.clone();
        f(&mut s);
        s.validate().err().map(|e| e.to_string()).unwrap_or_default()
    };
    for bad in ["", ".", "/repo/x", "/x", "..", "a/../b", "./a", "a/", "a//b", "a:b", "a,b", "a b", r"a\b", "a\tb"] {
        let e = refusal(&|s| s.repo_tmpfs = vec![bad.to_string()]);
        assert!(e.contains("repo_tmpfs"), "{bad:?}: {e}");
    }
    for e in [
        refusal(&|s| s.repo_tmpfs = vec!["a".into(), "a".into()]),
        refusal(&|s| s.repo_tmpfs = (0..9).map(|i| format!("d{i}")).collect()),
        refusal(&|s| s.mount_repo_ro = false),
        refusal(&|s| s.user = Some("node".into())),
        refusal(&|s| s.user = Some("1000".into())),
        refusal(&|s| {
            s.user = None;
            s.allow_image_default_user = true;
        }),
        refusal(&|s| s.limits.repo_tmpfs_mb = Some(0)),
        refusal(&|s| s.limits.repo_tmpfs_mb = Some(s.limits.memory_mb + 1)),
        refusal(&|s| s.limits.memory_mb = 128),
    ] {
        assert!(e.contains("repo_tmpfs"), "{e}");
    }
    assert_eq!(refusal(&|s| s.repo_tmpfs = vec!["node_modules/.cache".into(), ".vite".into()]), "");

    // A bound repo without the folder is refused, naming it, before anything starts.
    let tmp = TempDir::new("repo-tmpfs");
    let (run, repo_dir) = pla_repo_run(&tmp, "run-tmpfs");
    let docker = FakeDocker::new();
    let err = job_start_with(&run, &catalog, &rb_request("req-t1"), &docker, 1000).unwrap_err().to_string();
    assert!(err.contains("'node_modules/.cache' is missing in the repo") && err.contains("create it there"), "{err}");
    assert_eq!(docker.run_call_count(), 0);
    assert!(!docker.calls().iter().any(|c| c[0] == "volume"));
    fs::create_dir_all(repo_dir.join("node_modules/.cache")).unwrap();
    job_start_with(&run, &catalog, &rb_request("req-t1"), &docker, 1000).unwrap();
    assert_eq!(docker.run_call_count(), 1);
    let run_args = docker.calls().into_iter().find(|c| c[0] == "run").unwrap();
    assert!(flag_values(&run_args, "--tmpfs").contains(&PLA_TMPFS), "{run_args:?}");

    // The size comes from the catalog's limits.repo_tmpfs_mb.
    let mut small = base.clone();
    small.limits.repo_tmpfs_mb = Some(64);
    let a = build_docker_run_args_for_request(&run, &small, "hmcp-t-2", "job-t2", 5000, &rb_request("req-t2")).unwrap();
    assert!(flag_values(&a, "--tmpfs").contains(&"/repo/node_modules/.cache:rw,nosuid,nodev,size=64m,uid=1000,gid=1000"));

    // In a volume the server cannot look, so a failed docker run names the folders.
    let (vol_run, _) = pla_repo_run(&tmp, "run-tmpfs-vol");
    set_run_json(&vol_run, "repo_volume", json!("pla-game-repo"));
    let docker = FakeDocker::new();
    docker.add_volume("pla-game-repo");
    docker.state.lock().unwrap().fail_next_run_without_start = true;
    let err = job_start_with(&vol_run, &catalog, &rb_request("req-t3"), &docker, 1000).unwrap_err().to_string();
    assert!(
        err.contains("simulated docker run failure")
            && err.contains("/repo/node_modules/.cache")
            && err.contains("Docker volume 'pla-game-repo'"),
        "{err}"
    );
}

#[test]
fn the_chat_can_set_no_volume_tmpfs_or_docker_option() {
    let tmp = TempDir::new("no-chat-docker");
    let (run, repo_dir) = pla_repo_run(&tmp, "run-chat");
    fs::create_dir_all(repo_dir.join("node_modules/.cache")).unwrap();
    let docker = FakeDocker::new();
    let base = json!({"request_id": "req-c", "job": "repo_build", "paths": {"plan": "plan.json", "out_dir": "out"}});
    for (key, val) in [
        ("repo_volume", json!("other-vol")),
        ("repo_tmpfs", json!(["x"])),
        ("tmpfs", json!(["/x"])),
        ("mounts", json!(["/etc"])),
        ("docker_args", json!(["--privileged"])),
        ("network", json!(true)),
        ("user", json!("0:0")),
    ] {
        let mut a = base.clone();
        a[key] = val.clone();
        assert!(call_with(&run, "job_start", &a, &docker, 1000).unwrap().is_err(), "{key}");
        let mut a = base.clone();
        let mut opts = serde_json::Map::new();
        opts.insert(key.to_string(), val);
        a["options"] = serde_json::Value::Object(opts);
        assert!(call_with(&run, "job_start", &a, &docker, 1000).unwrap().is_err(), "options.{key}");
    }
    assert_eq!(docker.run_call_count(), 0);

    let listed = serde_json::to_string(&tools_for_run(&run)).unwrap()
        + &serde_json::to_string(&brief_job_names(&run)).unwrap();
    for word in ["repo_tmpfs", "repo_volume", "tmpfs", "volume", "node_modules/.cache"] {
        assert!(!listed.contains(word), "{word} is offered to the chat");
    }
}

#[test]
fn a_running_jobs_output_is_kept_and_survives_a_time_limit() {
    let tmp = TempDir::new("live-logs");
    let run = make_run(&tmp.0, "run-live");
    let catalog = make_catalog(&tmp.0);
    let docker = FakeDocker::new();
    let s = job_start_with(
        &run,
        &catalog,
        &JobStartRequest { request_id: "req-live".into(), job: "repo_build".into(), paths: BTreeMap::new(), ..Default::default() },
        &docker,
        1000,
    )
    .unwrap();
    let id = s.job.job_id.clone();
    let st = |now: u64| {
        job_status_with(&run, &JobStatusRequest { job_id: id.clone(), ..Default::default() }, &docker, now).unwrap()
    };

    docker.append_output(&s.job.container_name, b"vite: loading config\nstep 1 done\n", b"warn: slow disk\n");
    let p1 = st(1010);
    assert_eq!(p1.state, JobState::Running);
    assert_eq!(p1.last_output_secs_ago, Some(0));
    assert_eq!(p1.last_lines, vec!["vite: loading config", "step 1 done", "stderr: warn: slow disk"]);
    let kept = run.state.join("jobs").join("logs").join(format!("{id}.stdout"));
    assert_eq!(fs::read_to_string(&kept).unwrap(), "vite: loading config\nstep 1 done\n");

    // No new output: the silence is counted from the status that last saw output grow.
    let p2 = st(1040);
    assert_eq!(p2.last_output_secs_ago, Some(30));
    assert!(p2.notices.is_empty(), "{:?}", p2.notices);

    // docker logs fails on a running job: the status serves the kept output and says so.
    docker.append_output(&s.job.container_name, b"step 2\n", b"");
    docker.state.lock().unwrap().fail_next_logs = 1;
    let p3 = st(1050);
    assert_eq!(p3.state, JobState::Running);
    assert_eq!(p3.stdout, "vite: loading config\nstep 1 done\n");
    assert!(p3.notices[0].contains("docker logs failed") && p3.notices[0].contains("as kept at unix time 1010"), "{:?}", p3.notices);

    // The time limit passes while every docker logs fails: the output kept while running stays, and is named.
    docker.state.lock().unwrap().fail_next_logs = 100;
    let deadline = s.job.deadline_unix_secs;
    let mut last = st(deadline + 1);
    assert_eq!(last.state, JobState::TimedOut);
    assert_eq!(last.stdout, "vite: loading config\nstep 1 done\n");
    assert!(
        last.notices.iter().any(|n| n.contains("saved while it ran") && n.contains(&format!("jobs/logs/{id}.stdout"))),
        "{:?}",
        last.notices
    );
    for i in 0..MAX_LOG_SAVE_ATTEMPTS {
        last = st(deadline + 2 + u64::from(i));
    }
    assert!(!docker.has_container(&s.job.container_name));
    assert_eq!(last.stdout, "vite: loading config\nstep 1 done\n");
    assert_eq!(fs::read_to_string(&kept).unwrap(), "vite: loading config\nstep 1 done\n");

    // A job stopped before it wrote anything says so.
    let quiet_run = make_run(&tmp.0, "run-quiet");
    let quiet_docker = FakeDocker::new();
    let q = job_start_with(
        &quiet_run,
        &catalog,
        &JobStartRequest { request_id: "req-quiet".into(), job: "repo_build".into(), paths: BTreeMap::new(), ..Default::default() },
        &quiet_docker,
        3000,
    )
    .unwrap();
    let stopped = job_stop_with(
        &quiet_run,
        &JobStopRequest { job_id: q.job.job_id.clone(), cursor: None, max_bytes: None },
        &quiet_docker,
        3005,
    )
    .unwrap();
    assert_eq!(stopped.state, JobState::Stopped);
    assert!(stopped.notices.iter().any(|n| n.contains("wrote no output")), "{:?}", stopped.notices);
}

#[test]
fn pla_plan_check_passes_its_plan_like_repo_build_and_needs_no_tmpfs() {
    let tmp = TempDir::new("plan-check");
    let (run, _repo) = pla_repo_run(&tmp, "run-plan");
    let catalog = JobCatalog::hala_pla_catalog("hala-pla-worker:latest");
    catalog.validate().unwrap();
    let spec = catalog.get("plan_check").unwrap();
    assert!(spec.check_stdout_json_ok && spec.mount_repo_ro && spec.repo_tmpfs.is_empty());
    assert!(catalog.get("repo_build").unwrap().description.as_deref().unwrap().contains("Run plan_check"));
    let mut paths = BTreeMap::new();
    paths.insert("plan".into(), "plan.json".into());
    let req = JobStartRequest { request_id: "req-plan".into(), job: "plan_check".into(), paths, ..Default::default() };
    let args = build_docker_run_args_for_request(&run, spec, "hmcp-p-1", "job-p", 5000, &req).unwrap();
    assert_eq!(flag_values(&args, "--network"), vec!["none"]);
    assert_eq!(flag_values(&args, "--user"), vec!["1000:1000"]);
    assert_eq!(flag_values(&args, "--memory"), vec!["2048m"]);
    assert_eq!(flag_values(&args, "--tmpfs"), vec!["/tmp", "/home/node"]);
    assert!(flag_values(&args, "--mount")[1].ends_with(",target=/repo,readonly"));
    assert_eq!(flag_values(&args, "--entrypoint"), vec!["./node_modules/.bin/tsx"]);
    let tail: Vec<&str> = args[args.len() - 5..].iter().map(String::as_str).collect();
    assert_eq!(tail, vec!["scripts/plan-check.ts", "--repo", "/repo", "--plan", "/work/plan.json"]);
    // The plan must exist; without one the job is refused before Docker is asked.
    let docker = FakeDocker::new();
    let mut missing = req.clone();
    missing.paths.insert("plan".into(), "nope.json".into());
    missing.request_id = "req-plan-2".into();
    assert!(job_start_with(&run, &catalog, &missing, &docker, 1000).is_err());
    assert_eq!(docker.run_call_count(), 0);
}
