# /llm_harness.swarm-readme-intro-desk-suites/tests/desk_run_cmd_test.py
"""Desk console command test: '@DESK --run <command>' queues that command for the desk tab marked to run at the tab's console (so ssh or sudo can ask for a password), once, and the chat's run waits on it."""
import contextlib
import importlib.util
import io
import os
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="deskrun-home-")
os.environ["LLM_HARNESS_NO_PROMPT"] = "1"
for k in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "CODEX_SESSION_ID", "CODEX_THREAD_ID"):
    os.environ.pop(k, None)
ws = os.path.realpath(tempfile.mkdtemp(prefix="deskrun-ws-"))
try:
    spec = importlib.util.spec_from_file_location("hh_dr", HARNESS)
    h = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(h)
except (ImportError, FileNotFoundError):
    h = None
    print("SKIP desk run cmd in-process checks (the Rust test suite_ports_desk::desk_run_cmd_suite has these checks)")
os.chdir(ws)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n  " + repr(out)[-800:]))


if h is not None:
    P = h.parse_payload("@SESSION dr | board restart\n@DESK --run ssh pi@10.0.0.5 sudo systemctl restart app\n@DESK --trust review\n")
    check("'@DESK --run <command>' is a console command, apart from harness options", P.get("desk_runs") == ["ssh pi@10.0.0.5 sudo systemctl restart app"] and P.get("desk_cmds") == ["--trust review"], (P.get("desk_runs"), P.get("desk_cmds")))
    waited = []
    h.desk_available = lambda: True
    h.desk_open = lambda s, w: True
    h.desk_wait = lambda item, secs, ws=None: waited.append(item["id"])
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf):
        sent = h.desk_run_cmd(P, "ssh pi@10.0.0.5 sudo systemctl restart app")
        h.desk_run_cmd(P, "ssh pi@10.0.0.5 sudo systemctl restart app")
    items = h.desk_pending("dr")
    check("it waits once in the desk tab, as a run of that command", sent and len(items) == 1 and "ssh pi@10.0.0.5 sudo systemctl restart app" in items[0].get("script", ""), items)
    check("on y it takes the tab's console instead of running unseen in the background", items and items[0].get("console") is True and not h.desk_runs_in_view(items[0]), items)
    check("the chat's run waits on it, and a resend waits on the same one", len(waited) == 2 and waited[0] == waited[1] == items[0]["id"], waited)
    check("an ordinary script still runs in the view", h.desk_runs_in_view({"script": "@RUN_BLOCK\nx\n@END_RUN_BLOCK"}))
    check("ssh, scp and sudo ask at the console; other commands do not", h.desk_needs_console("ssh -t pi@10.0.0.5 sudo reboot") and h.desk_needs_console("C:\\Windows\\System32\\OpenSSH\\scp.exe a b") and h.desk_needs_console("sudo ls") and not h.desk_needs_console("npm test") and not h.desk_needs_console(""))
    h.CURRENT_SESSION = "dr"
    with contextlib.redirect_stdout(io.StringIO()):
        h.desk_send_run("ssh pi@10.0.0.5 uptime")
        h.desk_send_run("cargo build")
    byc = dict((("ssh" in i["script"]) and "ssh" or ("cargo" in i["script"]) and "cargo" or "x", i.get("console")) for i in h.desk_pending("dr"))
    check("an off-allowlist ssh sent to the desk runs at its console, a build in the background", byc.get("ssh") is True and not byc.get("cargo"), byc)
    check("a console run's failure is seen in its output, a clean run is not", h.DESK_RUN_FAILED_RE.search("  -> exited with code 255: judge it") and h.DESK_RUN_FAILED_RE.search("  [FAILED] x") and not h.DESK_RUN_FAILED_RE.search("  [exit 0 | 7.9s]"))
    os.makedirs(h.desk_dir(), exist_ok=True)
    h.desk_exit_log("dr", "the view ended: None")
    check("a tab's end is logged next to its record", "the view ended: None" in open(os.path.join(h.desk_dir(), "_tab_%s.log" % h.desk_name("dr"))).read())
    check("dropping leftover keys never fails, with or without a console", isinstance(h.desk_flush_keys(), int))
    cin = h.run_console_input()
    check("the console is opened as a file, or None when there is none, never the harness's own input", cin is None or (hasattr(cin, "fileno") and cin is not sys.stdin), cin)
    # Verify console run captures stderr alongside stdout while mirroring stderr to run_console_output
    mirrored_parts = []
    class _Mirror:
        def write(self, s): mirrored_parts.append(s)
        def flush(self): pass
        def close(self): pass
    orig_cin, orig_cout = h.run_console_input, h.run_console_output
    h.run_console_input = lambda: None
    h.run_console_output = lambda: _Mirror()
    os.environ["LLM_HARNESS_CONSOLE_RUN"] = "1"
    cap = io.StringIO()
    try:
        with contextlib.redirect_stdout(cap):
            h.run_command('python3 -c "import sys; print(\'OUT_LINE\'); sys.stderr.write(\'ERR_LINE\\n\')"', 30, "bash")
    finally:
        os.environ.pop("LLM_HARNESS_CONSOLE_RUN", None)
        h.run_console_input, h.run_console_output = orig_cin, orig_cout
    mirrored_txt = "".join(mirrored_parts)
    check("console run captures both stdout and stderr and mirrors both live to console output (so remote sudo prompts show immediately)", "OUT_LINE" in cap.getvalue() and "ERR_LINE" in cap.getvalue() and "OUT_LINE" in mirrored_txt and "ERR_LINE" in mirrored_txt, (cap.getvalue(), mirrored_txt))
    # Verify desk_ensure_user_run records captured output into user_runs.json so user_runs_line and desk_run_recorded both see it
    fake_item = {"id": "9999-test-fallback", "session": "dr"}
    h.desk_ensure_user_run(fake_item, ws, ["\x1b[1;36m=== RUN: ssh pi ===\x1b[0m", "  [Bluetooth Daemon] active", "=== THIS SESSION: dr ==="], "the chat's script 9999-test-fallback, approved with y in its desk tab")
    check("desk_ensure_user_run records ANSI-stripped output before footer headers into user_runs.json", h.desk_run_recorded(fake_item) and "[Bluetooth Daemon] active" in "\n".join(h.desk_run_output(fake_item)) and "THIS SESSION" not in "\n".join(h.desk_run_output(fake_item)), h.desk_run_output(fake_item))
    # Verify desk_deliver_done_runs delivers completed .done.json output when user_runs.json missed it, and only once per host
    done_it = {"id": "8888-fallback-only", "session": "dr"}
    h.save_json(h.desk_result_path(done_it), {"state": "ran", "exit": 0, "at": h.time.time(), "output": ["\x1b[32m  [Bluetooth Daemon] ok\x1b[0m", "=== THIS SESSION: dr ==="]})
    h.CURRENT_SESSION = "dr"
    fb1, fb2 = io.StringIO(), io.StringIO()
    with contextlib.redirect_stdout(fb1):
        h.desk_deliver_done_runs("host-1", set())
    with contextlib.redirect_stdout(fb2):
        h.desk_deliver_done_runs("host-1", set())
    check("desk_deliver_done_runs delivers unseen .done.json output once per host and skips footer headers", "[Bluetooth Daemon] ok" in fb1.getvalue() and "THIS SESSION" not in fb1.getvalue() and fb2.getvalue() == "", (fb1.getvalue(), fb2.getvalue()))
    # Verify sandbox_mount_missing flags projects when /work only has empty mount stubs or is empty
    open(os.path.join(ws, "README.md"), "w", encoding="utf-8").write("hi\n")
    check("sandbox_mount_missing catches empty /work and stub-only /work (.git/.llm_harness/.venv)", "README.md" in h.sandbox_mount_missing(ws, "") and "README.md" in h.sandbox_mount_missing(ws, ".git\n.llm_harness\n.venv\n") and h.sandbox_mount_missing(ws, ".git\nREADME.md\n") == [], h.sandbox_mount_missing(ws, ".git\n.llm_harness\n.venv\n"))
# Verify identical scripts approved in the desk tab (LLM_HARNESS_DESK_SESSION) run fresh instead of [REPLAY]
import subprocess
rep_script = "@SESSION dr | repeat restart\n@WORKSPACE %s\n@RUN_BLOCK\necho FRESH_RUN\n@END_RUN_BLOCK\n" % ws
rep_env = dict(os.environ, LLM_HARNESS_DESK_SESSION="dr", LLM_HARNESS_NO_COPY="1")
for k in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION"):
    rep_env.pop(k, None)
r1 = subprocess.run([sys.executable, HARNESS], input=rep_script.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=rep_env, cwd=ws).stdout.decode("utf-8", "replace")
r2 = subprocess.run([sys.executable, HARNESS], input=rep_script.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=rep_env, cwd=ws).stdout.decode("utf-8", "replace")
check("identical desk-approved runs execute fresh on y instead of returning manual-paste [REPLAY] and skip discarded L1 footer", "FRESH_RUN" in r1 and "FRESH_RUN" in r2 and "[REPLAY]" not in r2 and "=== L1 CONTRACT" not in r2, r2[-400:])
print("%d/%d passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
