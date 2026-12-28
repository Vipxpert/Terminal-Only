// /llm_harness/rust/crates/harness-core/src/engine/r3/swarmrun.rs
// harness.py 13641-13955: a worker's run on its host: moving trust to a compacted copy, the detached start, the antigravity --swarm-run loop and its stream-json form, the worker's environment and log tail, and finding an antigravity conversation to resume.

use super::stubs::*;
use super::swarmlife::*;
use super::*;
use super::util::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{LazyLock, Mutex};

#[cfg(unix)]
extern "C" {
    fn setsid() -> i32;
}

fn obj(v: Value) -> Value {
    if v.is_object() { v } else { json!({}) }
}

fn trust_rec_of(w: &Value) -> Value {
    vget(&load_json(Path::new(&trust_path()), json!({})), &norm_real_path(&vtext(vget(w, "worktree")))).clone()
}

/// The worker's trust and harness session follow it to the compacted copy: trust names the new host session, and the session forgets its rules anchor, so the next run prints the rules in full.
pub fn swarm_compact_move(name: &str, w: &Value, old: &str, new: &str) {
    // Comment (invariant): trust is per host chat; the copy is the same worker made by the harness itself, so its trust moves with it rather than sending the user a --trust prompt for every wake
    let key = norm_real_path(&vtext(vget(w, "worktree")));
    let mut rec = vget(&load_json(Path::new(&trust_path()), json!({})), &key).clone();
    if truthy(&rec) && rec["host_session_id"] == old {
        rec["host_session_id"] = json!(new);
        save_trust(&key, Some(rec));
    }
    // Comment (decision): PM-257: the leader runs this, and its sessions_path() is the leader's registry, while the worker's own rules anchor lives in its worktree's registry, which its next run reads
    let sp = worker_sessions_path(w);
    let mut reg = obj(load_json(Path::new(&sp), json!({})));
    if let Some(r) = reg.get_mut(name).filter(|r| r.is_object()) {
        for k in ["l1_anchor", "l1_token", "turn_seen", "l1_shown_full"] {
            r.as_object_mut().unwrap().remove(k);
        }
        r["l1_compact_turns"] = json!(0);
        r["host_session_id"] = json!(new);
        r["compacted_reason"] = json!("COMPACTED: the harness cut the old standing-rule prints out of this worker's history, so the rules print in full again");
        let _ = save_json(Path::new(&sp), &reg);
    }
}

/// The line swarm_spawn writes into a worker's log as each run starts.
pub const RUN_MARK: &str = "[swarm] run started";

/// The last `n` non-empty lines of a worker's log written by its latest run: what follows the last RUN_MARK line (the whole text for a log from before the mark).
pub fn run_tail(text: &str, n: usize) -> String {
    let start = text.rfind(&format!("\n{RUN_MARK}")).map(|i| i + 1).or_else(|| text.starts_with(RUN_MARK).then_some(0));
    let own = match start {
        Some(i) => text[i..].split_once('\n').map_or("", |(_, rest)| rest),
        None => text,
    };
    let lines: Vec<&str> = own.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

/// Hours a reset given as a bare time may lie in the past and still mean the limit that just ended: longer than the hosts' 5-hour window.
pub const RESET_PASSED_S: f64 = 6.0 * 3600.0;

/// When a reset written as a bare time of day falls, from that time today (`today`): ahead -> today; passed less than RESET_PASSED_S ago -> now (parse_reset's minute of slack taken off, so the resume is due at once); passed longer -> tomorrow.
pub fn time_only_reset(today: f64, now_t: f64) -> f64 {
    // Comment (decision): PM-419: 'resets 11am' read at 11:18 was moved to 11:01 the next day, so a worker whose limit had already reset slept a day; a 5-hour limit cannot reset 18 hours ahead
    if today > now_t {
        today
    } else if now_t - today < RESET_PASSED_S {
        now_t - 60.0
    } else {
        today + 86400.0
    }
}

/// The session registry in a worker's own worktree: the roster's git_dir, else what git says the worktree's git folder is, else this checkout's.
pub fn worker_sessions_path(w: &Value) -> String {
    let mut gd = vtext(vget(w, "git_dir"));
    let wt = vtext(vget(w, "worktree"));
    if gd.is_empty() && !wt.is_empty() && Path::new(&wt).is_dir() {
        if let Ok(o) = Command::new("git").args(["-C", &wt, "rev-parse", "--absolute-git-dir"]).stdin(Stdio::null()).stderr(Stdio::null()).output() {
            if o.status.success() {
                gd = String::from_utf8_lossy(&o.stdout).trim().to_string();
            }
        }
    }
    if gd.is_empty() { sessions_path() } else { crate::storage::state_file(&gd, &["sessions.json"]) }
}

/// Start a worker run detached, its output appended to its log. -> (pid, None) or (None, why).
pub fn swarm_spawn(cmd: &[String], cwd: &str, env: &HashMap<String, String>, log: &str) -> (Option<i64>, String) {
    // Comment (constraint): CREATE_NO_WINDOW rather than DETACHED_PROCESS, so the shells the host starts for its tool calls share one hidden console instead of each opening a window (the owner saw no window open during three real worker runs, 2026-12-08); elsewhere a new session makes the worker its own process group for pid_stop
    // Comment (workaround): antigravity trials 2026-12-13 (swarm_smoke_w7, w8): the worker's loop and its agy vanished together, with nothing in its log, a few seconds after its first harness script, around the leader's next command; the leader's own host likely runs its commands in a job that ends their processes, so the worker is started outside that job when the job allows it (CREATE_BREAKAWAY_FROM_JOB), and its log says which way it started
    let tries: Vec<(u32, &str)> = if cfg!(windows) {
        vec![(0x08000000 | 0x00000200 | 0x01000000, "[swarm] started outside the job of the command that opened it\n"), (0x08000000 | 0x00000200, "[swarm] that job refused a start outside it (%s), so this worker runs inside it: if the job ends with that command, the worker stops with it\n")]
    } else {
        vec![(0, "")]
    };
    // Comment (decision): PM-419: the log is appended to by every run of a worker, and the end check read its last 40 lines, so a resumed run that ended normally was taken for the earlier usage limit still in them; each run now starts with this line and the end check reads only what follows it (run_tail)
    if let Ok(mut lf) = OpenOptions::new().create(true).append(true).open(log) {
        let _ = lf.write_all(format!("{RUN_MARK} {}\n", now() as i64).as_bytes());
    }
    let mut why = String::new();
    for (flags, note) in tries {
        let attempt = (|| -> std::io::Result<u32> {
            let mut lf = OpenOptions::new().create(true).append(true).open(log)?;
            if !note.is_empty() {
                lf.write_all(note.replace("%s", &why).as_bytes())?;
                lf.flush()?;
            }
            let mut c = Command::new(&cmd[0]);
            c.args(&cmd[1..]).current_dir(cwd).env_clear().envs(env).stdin(Stdio::null()).stdout(Stdio::from(lf.try_clone()?)).stderr(Stdio::from(lf));
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                c.creation_flags(flags);
            }
            #[cfg(unix)]
            unsafe {
                use std::os::unix::process::CommandExt;
                let _ = flags;
                c.pre_exec(|| {
                    setsid();
                    Ok(())
                });
            }
            Ok(c.spawn()?.id())
        })();
        match attempt {
            Ok(pid) => return (Some(pid as i64), String::new()),
            Err(e) => why = e.to_string(),
        }
    }
    (None, why)
}

pub const SWARM_CONTINUE_PROMPT: &str = "Your last run ended while your last harness script was still running in the background, so you never saw its output. Send that same script again, word for word: the harness answers at once with its saved output. Then go on with your task as session {name}, and when it is done or you are blocked, report back with @MESSAGE {leader} | ... | wait none.";
pub const SWARM_CONTINUE_OUTPUT_PROMPT: &str = "{why} Here is its output{cut}:\n{output}\nRead it as that script's result and go on with your task as session {name}; when it is done or you are blocked, report back with @MESSAGE {leader} | ... | wait none.";
pub const SWARM_CONTINUE_WHY_BACKGROUND: &str = "Your last run ended while your harness script {id} was still running in the background, so you never saw its output. It has finished.";
pub const SWARM_CONTINUE_WHY_ENDED: &str = "Your last run ended right after your harness script {id}, before you reported back to your leader {leader}.";
pub const SWARM_CONTINUE_OUTPUT_MAX: usize = 12000;
pub const SWARM_CONTINUE_MAX: i64 = 60;

/// The run files this worker has saved, in its own worktree's git folder.
pub fn swarm_runs(w: &Value) -> HashSet<String> {
    py_glob(&crate::storage::state_file(&vtext(vget(w, "git_dir")), &["runs", "*.json"])).into_iter().collect()
}

/// The harness runs this worker saved that are not among before, oldest first, each a dict with its id, output and payload.
pub fn swarm_new_runs(w: &Value, before: &HashSet<String>) -> Vec<Value> {
    // Comment (constraint): new files are told apart by name (their numbered names sort in run order), never by modification time, which on an SSHFS drive comes from the server's clock
    let mut paths: Vec<String> = swarm_runs(w).into_iter().filter(|p| !before.contains(p)).collect();
    paths.sort_by(|a, b| basename(a).cmp(basename(b)));
    paths.iter().map(|p| load_json(Path::new(p), Value::Null)).filter(|r| r.is_object()).collect()
}

pub static SWARM_CUT_OFF_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"waiting for \d+ background task").unwrap());

pub fn swarm_run_path(name: &str) -> String {
    join(&[&g(&SHARED_DIR), "swarm", &format!("{name}.run.json")])
}

fn self_exe() -> String {
    std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Start a worker run: an antigravity one under the harness's own --swarm-run loop, any other host directly. -> (pid, None) or (None, why).
pub fn swarm_spawn_host(name: &str, host: &str, cmd: &[String], cwd: &str, env: &HashMap<String, String>, log: &str) -> (Option<i64>, String) {
    if host != "antigravity" {
        return swarm_spawn(cmd, cwd, env, log);
    }
    // Comment (workaround): antigravity trial 2026-12-13 (swarm_smoke_w5): agy -p moves each harness command to the background after a few seconds, then waits for it and exits without showing the AI its output, so a worker got one harness script per run; the loop resumes it after each such run, and the same script sent again is answered from its saved output
    // Comment (decision): live probe 2026-12-13 (agy 1.5.30, tests/probes/agy_stream_probe.py): one agy process with --input-format and --output-format stream-json ran two turns, an 11-second command in the foreground, resumed with --conversation, and ended cleanly when stdin closed; so a worker runs as one such process (swarm_stream_cli), and LLM_HARNESS_AGY_STREAM=0 goes back to the -p restart loop
    let kept: serde_json::Map<String, Value> = env.iter().filter(|(k, _)| k.starts_with("LLM_HARNESS_SWARM")).map(|(k, v)| (k.clone(), json!(v))).collect();
    let drop: Vec<String> = std::env::vars().map(|(k, _)| k).filter(|k| !env.contains_key(k)).collect();
    let _ = save_json(Path::new(&swarm_run_path(name)), &json!({"cmd": cmd, "cwd": abspath(cwd), "log": abspath(log), "stream": std::env::var("LLM_HARNESS_AGY_STREAM").as_deref() != Ok("0"), "env": kept, "drop": drop}));
    // Comment (workaround): Python runs its own file under sys.executable; the Rust program is its own executable, so the loop is current_exe with the same arguments
    let lp: Vec<String> = vec!["--workspace".into(), abspath("."), "--swarm-run".into(), name.into()];
    // Comment (workaround): trials 2026-12-13 (swarm_smoke_w7 to w10): a worker loop started from the leader's Antigravity command died with its agy right after the worker's first harness script, every time, while the same loop started the same way from the desk console ran the whole task (tests/probes/swarm_detached_probe.py); Antigravity ends the processes its commands leave behind (see desktop_shell_launch), so the loop starts through the desktop shell, hidden, writes its own log and process id, and the direct start is the fallback
    let mut with_log = lp.clone();
    with_log.extend(["--swarm-log".to_string(), abspath(log)]);
    if cfg!(windows) && desktop_shell_launch(&self_exe(), &with_log, &abspath("."), 0, None) {
        let t0 = now();
        while now() - t0 < 20.0 {
            let pid = vget(&load_json(Path::new(&swarm_run_path(name)), json!({})), "pid").clone();
            if truthy(&pid) {
                return (Some(py_int(&pid)), String::new());
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        return (None, format!("its loop, started through the desktop shell, did not report its process id within 20s (see {})", abspath(log)));
    }
    let mut full = vec![self_exe()];
    full.extend(lp);
    swarm_spawn(&full, &abspath("."), env, log)
}

/// Python's sys.stdout while --swarm-run runs: the worker's log when the loop opened it itself (--swarm-log), else the ordinary output.
static RUN_LOG: Mutex<Option<File>> = Mutex::new(None);

fn run_say(text: &str) {
    let mut g = RUN_LOG.lock().unwrap();
    match g.as_mut() {
        Some(f) => {
            let _ = writeln!(f, "{text}");
            let _ = f.flush();
        }
        None => println!("{text}"),
    }
}

fn no_window(c: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000 | 0x00000200);
    }
    #[cfg(not(windows))]
    let _ = c;
}

fn reported_to(leader: &str, runs: &[Value]) -> bool {
    runs.iter().any(|r| vtext(vget(r, "payload")).contains(&format!("@MESSAGE {leader}")))
}

fn state_word(w: &Value) -> String {
    if truthy(vget(w, "state")) { py_str(&w["state"]) } else { "not in the roster".into() }
}

/// harness.py --workspace <leader's folder> --swarm-run <worker>: runs an antigravity worker's host command, and while a run ends with a harness script left in the background and the worker is still running, resumes its conversation; at most SWARM_CONTINUE_MAX times.
pub fn swarm_run_cli() {
    let err = enter_workspace(arg_value("--workspace").as_deref());
    let name = arg_value("--swarm-run").unwrap_or_default();
    let mut spec = if err.is_empty() { obj(load_json(Path::new(&swarm_run_path(&name)), Value::Null)) } else { json!({}) };
    let mut cmd = strs(vget(&spec, "cmd"));
    if cmd.is_empty() {
        println!("[swarm-run] {name}: no run saved for this worker ({})", if err.is_empty() { swarm_run_path(&name) } else { err });
        return;
    }
    if let Some(logp) = arg_value("--swarm-log").filter(|l| !l.is_empty()) {
        // Comment (constraint): the desktop shell gives a program no redirection and its own environment, so a loop it started (swarm_spawn_host) opens its log itself and takes the worker's environment from its saved run
        *RUN_LOG.lock().unwrap() = OpenOptions::new().create(true).append(true).open(&logp).ok();
        if let Some(m) = vget(&spec, "env").as_object() {
            for (k, v) in m {
                std::env::set_var(k, vtext(v));
            }
        }
        for k in strs(vget(&spec, "drop")) {
            std::env::remove_var(k);
        }
        spec["pid"] = json!(std::process::id());
        let _ = save_json(Path::new(&swarm_run_path(&name)), &spec);
        run_say(&format!("[swarm] started through the desktop shell, outside the leader's host (pid {})", std::process::id()));
    }
    if truthy(vget(&spec, "stream")) {
        return swarm_stream_cli(&name, &spec);
    }
    let (log, mut n) = (vtext(vget(&spec, "log")), 0i64);
    // Comment (workaround): antigravity trial 2026-12-13 (swarm_smoke_w6, w7): the loop stopped twice with nothing in the worker's log, so no one could tell why; every stop now says so there
    let stop = |why: String| run_say(&format!("[swarm-run] {name}: not continued: {why}"));
    let roster_w = || vget(&load_json(Path::new(&swarm_path()), json!({})), &name).clone();
    loop {
        let start = std::fs::metadata(&log).map(|m| if m.is_file() { m.len() } else { 0 }).unwrap_or(0);
        let before = swarm_runs(&roster_w());
        // Comment (workaround): antigravity trials 2026-12-13 (swarm_smoke_w7, w8, w9, the last started outside any job): each time a worker's harness script finished in the foreground, agy and this loop vanished together with nothing logged, while agy runs whose script it moved to the background exited normally; agy likely ends everything on its console when a foreground command finishes, so it gets a console of its own (CREATE_NO_WINDOW) and this loop survives to continue it
        let ran = (|| -> std::io::Result<String> {
            let lf = OpenOptions::new().create(true).append(true).open(&log)?;
            let mut c = Command::new(&cmd[0]);
            c.args(&cmd[1..]).current_dir(vtext(vget(&spec, "cwd"))).stdin(Stdio::null()).stdout(Stdio::from(lf.try_clone()?)).stderr(Stdio::from(lf));
            no_window(&mut c);
            Ok(c.status()?.code().map(|c| c.to_string()).unwrap_or_else(|| "None".into()))
        })();
        let rc = match ran {
            Ok(rc) => rc,
            Err(e) => {
                run_say(&format!("[swarm-run] {name}: the host could not start ({})", py_oserror(&e, &cmd[0])));
                return;
            }
        };
        let mut tail = String::new();
        if let Ok(mut f) = File::open(&log) {
            let mut b = vec![];
            let _ = f.seek(SeekFrom::Start(start));
            let _ = f.read_to_end(&mut b);
            tail = String::from_utf8_lossy(&b).into_owned();
        }
        let w = obj(roster_w());
        let leader = vtext(vget(&w, "leader"));
        let runs = swarm_new_runs(&w, &before);
        let cut_off = SWARM_CUT_OFF_RE.is_match(&tail);
        let reported = reported_to(&leader, &runs);
        if w["state"] != "running" {
            return stop(format!("the worker is {} (host exit {rc})", state_word(&w)));
        }
        // Comment (workaround): antigravity trial 2026-12-13 (swarm_smoke_w7): agy ran the worker's handshake, then exited with no output at all and no background-task line, so the worker stopped after one script; a run that sent a harness script and ended before the worker reported to its leader is continued too
        if !cut_off && (reported || runs.is_empty()) {
            return stop(format!("its run ended normally (host exit {rc}), {}", if reported { format!("after it reported to {leader}") } else { "having sent no harness script".into() }));
        }
        if n >= SWARM_CONTINUE_MAX {
            run_say(&format!("[swarm-run] {name}: stopped after {n} automatic continues; a message from the leader resumes it"));
            return;
        }
        let s = vtext(vget(&trust_rec_of(&w), "host_session_id"));
        let Some(sid) = (if s.is_empty() { swarm_host_conversation(&w) } else { Some(s) }) else {
            return stop(format!("no conversation to resume: the worker has not claimed its session and its host log names none (host exit {rc})"));
        };
        let over = std::env::var("LLM_HARNESS_SWARM_RESUME_CMD").ok().filter(|v| !v.is_empty());
        let base: Vec<String> = match &over {
            Some(o) => shlex_split(o, true).unwrap_or_default(),
            None => SWARM_RESUME["antigravity"].iter().map(|s| s.to_string()).collect(),
        };
        let template = swarm_lean(&base, "antigravity");
        // Comment (decision): the finished script's output goes in the prompt, because a script sent again is itself slow to start on a network drive and agy may move it to the background too; the same script again is the fallback when no output was saved
        let prompt = match runs.last().filter(|l| !vtext(vget(l, "output")).trim().is_empty()) {
            Some(l) => {
                let out = vtext(vget(l, "output"));
                let cut = if clen(&out) > SWARM_CONTINUE_OUTPUT_MAX { format!(" (its first {SWARM_CONTINUE_OUTPUT_MAX} characters; send the same script again to see it whole)") } else { String::new() };
                let id = vtext(vget(l, "id"));
                let why = py_format(if cut_off { SWARM_CONTINUE_WHY_BACKGROUND } else { SWARM_CONTINUE_WHY_ENDED }, &[("id", &id), ("leader", &leader)]);
                py_format(SWARM_CONTINUE_OUTPUT_PROMPT, &[("why", &why), ("cut", &cut), ("output", cprefix(&out, SWARM_CONTINUE_OUTPUT_MAX)), ("leader", &leader), ("name", &name)])
            }
            None => py_format(SWARM_CONTINUE_PROMPT, &[("leader", &leader), ("name", &name)]),
        };
        cmd = std::iter::once(host_cli_path(&template[0]).unwrap_or_else(|| template[0].clone()))
            .chain(template[1..].iter().map(|a| if a == "{prompt}" { prompt.clone() } else if a == "{session}" { sid.clone() } else { a.clone() }))
            .collect();
        if over.is_none() && truthy(vget(&w, "host_log")) {
            cmd.splice(1..1, ["--log-file".to_string(), vtext(&w["host_log"])]);
        }
        n += 1;
        run_say(&format!("[swarm-run] {name}: {}, so it is resumed to read that script's output (continue {n})", if cut_off { "its run ended with a harness script in the background".to_string() } else { format!("its run ended after a harness script, before it reported to {leader}") }));
    }
}

pub const SWARM_STREAM_CONTINUE_PROMPT: &str = "Your turn ended, but you have not reported back to your leader {leader} yet. Go on with your task as session {name}; if a harness command was moved to the background, wait for it or send it again in the foreground. When the task is done or you are blocked, report back with @MESSAGE {leader} | ... | wait none.";
pub const SWARM_STREAM_RESTARTS: i64 = 3;

/// An agy command line from the swarm (agy [--log-file f] -p <prompt> [--conversation id]) -> (its options without -p, the prompt or None, and the conversation id or None).
pub fn agy_stream_args(cmd: &[String]) -> (Vec<String>, Option<String>, Option<String>) {
    let (mut base, mut prompt, mut conv, mut i) = (vec![], None, None, 0);
    while i < cmd.len() {
        let a = cmd[i].as_str();
        if ["-p", "--print", "--prompt"].contains(&a) && i + 1 < cmd.len() {
            prompt = Some(cmd[i + 1].clone());
            i += 2;
            continue;
        }
        if ["--conversation", "--resume", "-r"].contains(&a) && i + 1 < cmd.len() {
            conv = Some(cmd[i + 1].clone());
            i += 2;
            continue;
        }
        base.push(cmd[i].clone());
        i += 1;
    }
    (base, prompt, conv)
}

fn first_str(vals: &[&Value]) -> Option<String> {
    vals.iter().find(|v| truthy(v)).map(|v| vtext(v))
}

fn send_line(stdin: &mut Option<std::process::ChildStdin>, text: &str) -> bool {
    let line = format!("{}\n", dumps(&json!({"event": "user", "message": {"content": text}}), None, false));
    match stdin.as_mut() {
        Some(s) => s.write_all(line.as_bytes()).and_then(|_| s.flush()).is_ok(),
        None => false,
    }
}

/// --swarm-run for an antigravity worker: one agy process in stream-json mode; while a turn ends before the worker reported to its leader (and it is still running), another turn asks it to go on; when agy ends on its own before that, its conversation is resumed in a new process.
// Comment (workaround): a stream line that parses as JSON but not as an object made Python fail on ev.get; here it is printed like a non-JSON line
pub fn swarm_stream_cli(name: &str, spec: &Value) {
    let log = vtext(vget(spec, "log"));
    let (base, mut prompt, mut conv) = agy_stream_args(&strs(vget(spec, "cmd")));
    let note = |t: String| run_say(&format!("[swarm-run] {name}: {t}"));
    let worker = || obj(vget(&load_json(Path::new(&swarm_path()), json!({})), name).clone());
    let before = swarm_runs(&worker());
    let (mut turns, mut restarts) = (0i64, 0i64);
    loop {
        let mut args = base.clone();
        if let Some(c) = &conv {
            args.extend(["--conversation".to_string(), c.clone()]);
        }
        args.extend(["--input-format", "stream-json", "--output-format", "stream-json"].map(String::from));
        let spawned = OpenOptions::new().create(true).append(true).open(&log).and_then(|lf| {
            let mut c = Command::new(&args[0]);
            c.args(&args[1..]).current_dir(vtext(vget(spec, "cwd"))).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::from(lf));
            no_window(&mut c);
            c.spawn()
        });
        let mut p = match spawned {
            Ok(p) => p,
            Err(e) => return note(format!("agy could not start ({})", py_oserror(&e, &args[0]))),
        };
        let mut stdin = p.stdin.take();
        send_line(&mut stdin, prompt.as_deref().unwrap_or(""));
        turns += 1;
        let (mut closed, mut why) = (false, String::new());
        for raw in BufReader::new(p.stdout.take().unwrap()).split(b'\n') {
            let Ok(raw) = raw else { break };
            let line = String::from_utf8_lossy(&raw).trim().to_string();
            let ev = match serde_json::from_str::<Value>(&line) {
                Ok(v) if v.is_object() => v,
                _ => {
                    run_say(&format!("[agy] {}", cprefix(&line, 300)));
                    continue;
                }
            };
            let kind = vtext(vget(&ev, "event"));
            let body = if ev.get(&kind).map(|b| b.is_object()).unwrap_or(false) { ev[&kind].clone() } else { json!({}) };
            if let Some(c) = first_str(&[vget(&body, "conversation_id"), vget(&ev, "conversation_id")]) {
                conv = Some(c);
            }
            let state = vtext(vget(&body, "state"));
            if kind == "step_update" && body["step_type"] == "tool" && (state == "DONE" || state == "ERROR") {
                let info = vget(&body, "tool_info");
                let params = vget(info, "parameters");
                let empty = json!({});
                let what = first_str(&[vget(params, "CommandLine")]).unwrap_or_else(|| cprefix(&dumps(if params.is_null() { &empty } else { params }, None, false), 200).to_string());
                let o = first_str(&[vget(info, "output"), vget(info, "error")]).unwrap_or_default();
                run_say(&format!("[agy] {} {state}: {} -> {}", first_str(&[vget(&body, "tool_name")]).unwrap_or_else(|| "tool".into()), cprefix(&what, 200), cprefix(&o.trim().replace('\n', " | "), 300)));
            } else if kind == "result" {
                let resp = first_str(&[vget(&body, "response")]).unwrap_or_default();
                run_say(&format!("[agy] turn {turns} ended ({}): {}", first_str(&[vget(&body, "status")]).unwrap_or_else(|| "?".into()), cprefix(&resp.trim().replace('\n', " | "), 300)));
                let w = worker();
                let leader = vtext(vget(&w, "leader"));
                if w["state"] != "running" {
                    why = format!("the worker is {}", state_word(&w));
                } else if reported_to(&leader, &swarm_new_runs(&w, &before)) {
                    why = format!("it reported to {leader}");
                } else if turns >= SWARM_CONTINUE_MAX {
                    why = format!("it used {turns} turns without reporting; a message from the leader resumes it");
                } else if send_line(&mut stdin, &py_format(SWARM_STREAM_CONTINUE_PROMPT, &[("leader", &leader), ("name", name)])) {
                    turns += 1;
                    note(format!("its turn ended before it reported to {leader}, so it is asked to go on (turn {turns})"));
                    continue;
                }
                if !why.is_empty() {
                    closed = true;
                    stdin = None;
                }
            }
        }
        drop(stdin);
        let rc = p.wait().ok().and_then(|s| s.code()).map(|c| c.to_string()).unwrap_or_else(|| "None".into());
        if closed {
            return note(format!("done: {why} (agy exit {rc})"));
        }
        let w = worker();
        let leader = vtext(vget(&w, "leader"));
        if w["state"] != "running" {
            return note(format!("agy ended (exit {rc}) and the worker is {}", state_word(&w)));
        }
        if reported_to(&leader, &swarm_new_runs(&w, &before)) {
            return note(format!("agy ended (exit {rc}) after the worker reported to {leader}"));
        }
        if conv.is_none() {
            let s = vtext(vget(&trust_rec_of(&w), "host_session_id"));
            conv = if s.is_empty() { swarm_host_conversation(&w) } else { Some(s) };
        }
        if restarts >= SWARM_STREAM_RESTARTS || turns >= SWARM_CONTINUE_MAX || conv.is_none() {
            return note(format!("agy ended (exit {rc}) before the worker reported, and it is not restarted ({})", if conv.is_none() { "no conversation to resume".to_string() } else { format!("{restarts} restarts, {turns} turns") }));
        }
        restarts += 1;
        prompt = Some(py_format(SWARM_STREAM_CONTINUE_PROMPT, &[("leader", &leader), ("name", name)]));
        note(format!("agy ended (exit {rc}) before the worker reported, so its conversation {} is resumed in a new process (restart {restarts})", conv.clone().unwrap_or_default()));
    }
}

pub fn swarm_env(me: &str, name: &str) -> HashMap<String, String> {
    let drop = ["LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "CODEX_SESSION_ID", "CODEX_THREAD_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_SWARM_TOKEN"];
    let mut env: HashMap<String, String> = std::env::vars().filter(|(k, _)| !drop.contains(&k.as_str())).collect();
    env.insert("LLM_HARNESS_SWARM_WORKER".into(), format!("{me}/{name}"));
    env
}

/// The last n lines of a worker's output log, indented, for a leader that cannot read .git/ itself; '' when there is none.
pub fn swarm_log_tail(w: &Value, n: Option<usize>) -> String {
    let Ok(b) = std::fs::read(vtext(vget(w, "log"))) else { return String::new() };
    let t = String::from_utf8_lossy(&b);
    let lines: Vec<&str> = splitlines(&t).into_iter().filter(|l| !l.trim().is_empty()).map(|l| l.trim_end()).collect();
    lines[lines.len().saturating_sub(n.unwrap_or(20))..].iter().map(|l| format!("    | {}", cprefix(l, 300))).collect::<Vec<_>>().join("\n")
}

/// The git folders an antigravity worker's sandbox must be allowed to write: its own worktree git folder and the repository's shared one.
pub fn swarm_agy_dirs(wt: &Value) -> Vec<String> {
    // Comment (workaround): antigravity trial 2026-12-13 (swarm_smoke_w4): with only the worktree's git folder allowed, agy's sandbox refused git's read of the shared .git/config and the harness's .git/llm_harness/state.lock, so the first harness run waited 30s for the lock and failed, which also made agy background it
    let gd = vtext(vget(wt, "git_dir"));
    let common = gitfile_dirs(&vtext(vget(wt, "path"))).map(|d| d.1).filter(|c| !c.is_empty()).unwrap_or_else(|| dirname(&dirname(&gd)));
    vec![gd, common]
}

pub static AGY_CONVERSATION_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"Print mode: conversation=([0-9A-Za-z-]+)").unwrap());
pub const SWARM_UNCLAIMED_PROMPT: &str = "Your last run ended while your first harness script was still running in the background, so it never finished and you have not claimed session {name} yet. Send that first script again exactly as it was given, in the foreground, and wait for its output however long it takes; then go on with your task and report back with @MESSAGE {leader} | ... | wait none.";

/// The conversation id an antigravity worker's own log (agy --log-file) names, or None.
pub fn swarm_host_conversation(w: &Value) -> Option<String> {
    // Comment (workaround): antigravity trial 2026-12-13: agy -p backgrounded the worker's slow first harness run (an SSHFS drive), ended the turn and exited, so the worker never claimed its session and the leader had nothing to resume; agy's own log held the conversation id ("Print mode: conversation=<id>, sending message")
    if w["host"] != "antigravity" {
        return None;
    }
    // Comment (workaround): antigravity trial 2026-12-13 (swarm_smoke_w4): the --log-file path was relative to the leader's folder while agy ran in the worktree, where .git is a file, so agy wrote its log to stderr, which lands in the worker's output log; look there too
    for k in ["host_log", "log"] {
        let Some(p) = w.get(k).and_then(|v| v.as_str()) else { continue };
        let Ok(b) = std::fs::read(p) else { continue };
        if let Some(c) = AGY_CONVERSATION_RE.captures_iter(&String::from_utf8_lossy(&b)).last() {
            return Some(c[1].to_string());
        }
    }
    None
}

/// Why a message to this worker can never be read, or None: its run has ended before it ever claimed its host session, so nothing can resume it.
pub fn swarm_unclaimed_dead(name: &str) -> Option<String> {
    let w = obj(vget(&load_json(Path::new(&swarm_path()), json!({})), name).clone());
    if w["state"] != "running" || pid_alive(py_int(vget(&w, "pid"))) {
        return None;
    }
    if truthy(vget(&trust_rec_of(&w), "host_session_id")) || swarm_host_conversation(&w).is_some() {
        return None;
    }
    let tail = swarm_log_tail(&w, None);
    let log = py_str(vget(&w, "log"));
    Some(format!("its run has ended and it never claimed its session with the harness, so there is no host session to resume; close it with @SESSION_END {name} and open a new one. {}",
        if tail.is_empty() { format!("Its log ({log}) is empty or missing: the host exited before writing anything.") } else { format!("The last lines of its log ({log}):\n{tail}") }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_helpers() {
        let a: Vec<String> = ["agy", "--log-file", "f", "-p", "hi", "--conversation", "c1"].map(String::from).to_vec();
        assert_eq!(agy_stream_args(&a), (vec!["agy".to_string(), "--log-file".into(), "f".into()], Some("hi".into()), Some("c1".into())));
        assert_eq!(swarm_env("lead", "w")["LLM_HARNESS_SWARM_WORKER"], "lead/w");
        let d = std::env::temp_dir().join(format!("r3run-{}", uuid4_hex()));
        crate::storage::make_dirs(d.join("terminal-only/runs")).unwrap();
        let log = d.join("w.log");
        std::fs::write(&log, "a\n\n  b  \nPrint mode: conversation=abc-1, x\nPrint mode: conversation=zz9\n").unwrap();
        let w = json!({"log": log.to_string_lossy(), "host": "antigravity", "git_dir": d.to_string_lossy()});
        assert_eq!(swarm_log_tail(&w, Some(2)), "    | Print mode: conversation=abc-1, x\n    | Print mode: conversation=zz9");
        assert_eq!(swarm_host_conversation(&w).as_deref(), Some("zz9"));
        assert_eq!(swarm_host_conversation(&json!({"host": "codex"})), None);
        std::fs::write(d.join("terminal-only/runs/0002.json"), "{\"id\": \"S-2\"}").unwrap();
        std::fs::write(d.join("terminal-only/runs/0001.json"), "{\"id\": \"S-1\"}").unwrap();
        let ids: Vec<String> = swarm_new_runs(&w, &HashSet::new()).iter().map(|r| vtext(&r["id"])).collect();
        assert_eq!(ids, vec!["S-1", "S-2"]);
        assert!(SWARM_CUT_OFF_RE.is_match("waiting for 2 background tasks"));
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod limit_tests {
    use super::*;
    use crate::engine::r3::swarmext::{classify_run_end, RunEnd};

    #[test]
    fn an_old_limit_before_a_normal_end_is_no_limit() {
        let log = format!("{RUN_MARK} 1\nYou've hit your 5-hour limit \u{00B7} resets 11am\n{RUN_MARK} 2\n[harness] P-1 ran\nall done, reported to the leader\n");
        assert!(matches!(classify_run_end("claude-code", &run_tail(&log, 40), 1.8e9), RunEnd::Ended(_)), "only the run that just ended counts");
        assert!(matches!(classify_run_end("claude-code", &log, 1.8e9), RunEnd::Limit(..)), "the whole log still holds the old limit, which is what fooled the end check");
        let now_limited = format!("{RUN_MARK} 1\nworking\nYou've hit your 5-hour limit \u{00B7} resets 11am\n");
        assert!(matches!(classify_run_end("claude-code", &run_tail(&now_limited, 40), 1.8e9), RunEnd::Limit(..)), "a limit in this run is still one");
        assert_eq!(run_tail("a\n\nb\n", 40), "a\nb", "a log from before the mark is read whole");
    }

    #[test]
    fn a_reset_that_just_passed_resumes_now_and_one_ahead_waits() {
        let eleven = 1.8e9;
        assert_eq!(time_only_reset(eleven, eleven + 18.0 * 60.0) + 60.0, eleven + 18.0 * 60.0, "11:00 read at 11:18 resumes at once");
        assert_eq!(time_only_reset(eleven, eleven - 600.0), eleven, "11:00 read at 10:50 waits until 11:00");
        assert_eq!(time_only_reset(eleven, eleven + 21.0 * 3600.0), eleven + 86400.0, "2am read at 23:00 is tomorrow's");
    }

    #[cfg(unix)]
    #[test]
    fn each_run_marks_its_start_in_the_log() {
        let dir = std::env::temp_dir().join(format!("run_mark_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("w.log");
        std::fs::write(&log, "You've hit your 5-hour limit \u{00B7} resets 11am\n").unwrap();
        let env: HashMap<String, String> = std::env::vars().filter(|(k, _)| k == "PATH").collect();
        let (pid, why) = swarm_spawn(&["sh".into(), "-c".into(), "echo fine".into()], &dir.to_string_lossy(), &env, &log.to_string_lossy());
        assert!(pid.is_some(), "{why}");
        let mut text = String::new();
        for _ in 0..50 {
            text = std::fs::read_to_string(&log).unwrap_or_default();
            if text.contains("fine") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(text.contains(RUN_MARK), "{text}");
        assert_eq!(run_tail(&text, 40), "fine", "the earlier run's limit is not this run's output: {text}");
    }
}

#[cfg(test)]
mod compact_move_tests {
    use super::*;

    #[test]
    fn the_anchor_is_cleared_in_the_workers_own_registry() {
        let dir = std::env::temp_dir().join(format!("compact_move_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let gd = dir.join("gitdir");
        std::fs::create_dir_all(gd.join("terminal-only")).unwrap();
        let own = gd.join("terminal-only").join("sessions.json");
        std::fs::write(&own, json!({"w-compact-pm257": {"host_session_id": "old-pm257", "l1_anchor": "x", "turn_seen": 3}}).to_string()).unwrap();
        let w = json!({"worktree": dir.join("wt").to_string_lossy(), "git_dir": gd.to_string_lossy()});
        swarm_compact_move("w-compact-pm257", &w, "old-pm257", "new-pm257");
        let rec = load_json(&own, json!({}))["w-compact-pm257"].clone();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(rec.get("l1_anchor").is_none() && rec.get("turn_seen").is_none(), "PM-257: the worker's own registry forgets the anchor: {rec}");
        assert_eq!(rec["host_session_id"], "new-pm257");
    }
}
