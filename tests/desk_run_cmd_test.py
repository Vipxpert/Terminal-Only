# /llm_harness/tests/desk_run_cmd_test.py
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
spec = importlib.util.spec_from_file_location("hh_dr", HARNESS)
h = importlib.util.module_from_spec(spec)
spec.loader.exec_module(h)
os.chdir(ws)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n  " + repr(out)[-800:]))


P = h.parse_payload("@SESSION dr | board restart\n@DESK --run ssh pi@10.0.0.5 sudo systemctl restart app\n@DESK --trust review\n")
check("'@DESK --run <command>' is a console command, apart from harness options", P.get("desk_runs") == ["ssh pi@10.0.0.5 sudo systemctl restart app"] and P.get("desk_cmds") == ["--trust review"], (P.get("desk_runs"), P.get("desk_cmds")))
waited = []
h.desk_available = lambda: True
h.desk_open = lambda s, w: True
h.desk_wait = lambda item, secs: waited.append(item["id"])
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
print("%d/%d passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
