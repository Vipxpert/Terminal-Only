# /llm_harness/tests/probes/sandbox_timing_probe.py
"""Live probe, run by hand (not part of the suite): times the pieces a harness command is made of, without writing any harness state, so the same probe run from a normal console and from inside an agent's sandboxed command (Antigravity's run_command) shows which piece the sandbox or a slow drive makes slow. On 2026-12-13 a worker's harness run reported RUN TIME 12-16 s while agy reported 45-60 s for the command.
Usage: python tests/probes/sandbox_timing_probe.py <workspace>"""
import os
import subprocess
import sys
import time

T0 = time.time()


def timed(label, fn):
    t = time.time()
    try:
        note = fn()
    except Exception as e:  # a probe reports, it does not stop
        note = "failed: %s" % e
    print("%7.2fs  %s%s" % (time.time() - t, label, (" (%s)" % note) if note else ""), flush=True)


def cmd(args, cwd=None):
    p = subprocess.run(args, cwd=cwd, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=300)
    return "exit %s, %d bytes" % (p.returncode, len(p.stdout))


if __name__ == "__main__":
    # Comment (constraint): a Terminal-Only project's guard refuses an agent command whose text names a project path, so inside an agent the workspace comes from PROBE_WS
    ws = sys.argv[1] if len(sys.argv) > 1 else os.environ["PROBE_WS"]
    home = os.path.join(os.path.expanduser("~"), ".llm_harness")
    print("probe started %.2fs after its python process began" % (time.time() - T0), flush=True)
    timed("python -c pass", lambda: cmd([sys.executable, "-c", "pass"]))
    timed("python: import the installed harness", lambda: cmd([sys.executable, "-c", "import sys; sys.path.insert(0, %r); import harness_core" % home]))
    timed("harness.py --version", lambda: cmd([sys.executable, os.path.join(home, "harness.py"), "--version"]))
    timed("git status --porcelain in the workspace", lambda: cmd(["git", "status", "--porcelain"], ws))
    timed("git worktree list", lambda: cmd(["git", "worktree", "list"], ws))
    timed("git rev-parse HEAD", lambda: cmd(["git", "rev-parse", "HEAD"], ws))
    timed("list the workspace's .git/terminal-only", lambda: "%d entries" % len(os.listdir(os.path.join(ws, ".git", "terminal-only"))))
    timed("powershell -NoProfile -Command 1", lambda: cmd(["powershell", "-NoProfile", "-Command", "1"]))
    timed("pwsh -Command 1 (with its profile)", lambda: cmd(["pwsh", "-Command", "1"]))
    timed("pwsh -NoProfile -Command 1", lambda: cmd(["pwsh", "-NoProfile", "-Command", "1"]))
    print("total %.2fs" % (time.time() - T0), flush=True)
