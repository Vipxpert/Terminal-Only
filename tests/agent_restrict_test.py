# /llm_harness/tests/agent_restrict_test.py
"""Agent-restriction test for llm_harness: in agent mode a terminal question gets no answer at once, @RUN runs only an allowlisted program with matching arguments and no shell (shell operators refused), and git changes are refused; the chat-browser flow runs @RUN through the shell as before."""
import importlib.util, os, shutil, subprocess, sys, tempfile, time
from harness_source import project_dir
MEMORY_DIR = project_dir()

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
# Comment (constraint): trust is kept in the per-user home, so a standalone run gets a private one before any environment below is copied from os.environ
os.environ.setdefault("LLM_HARNESS_HOME", tempfile.mkdtemp(prefix="harness-agentr-home-"))
RESULTS = []
COUNT = [0]
AGENT = dict(os.environ, LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION="h1")
CHAT = {k: v for k, v in os.environ.items() if k != "LLM_HARNESS_AGENT"}
# Comment (workaround): Linux, macOS and WSL bash may have only python3, so the test uses whichever exists, and the shell run falls back to python3.
PY = "python" if shutil.which("python") else "python3"


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def run(ws, env, *lines):
    COUNT[0] += 1
    text = "\n".join(["@SCRIPT [C: restrict %d]" % COUNT[0], "@WORKSPACE " + ws, "@SESSION alpha | alpha work"] + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== L1 CONTRACT")[0]


def main():
    spec = importlib.util.spec_from_file_location("harness_under_test", HARNESS)
    hh = importlib.util.module_from_spec(spec)
    try:
        spec.loader.exec_module(hh)
    except ImportError:
        hh = None
        print("SKIP agent_restrict in-process check (the Rust test suite_ports::agent_restrict_console has it)")
    if hh is not None:
        import threading
        real, os.environ["LLM_HARNESS_AGENT"] = os.isatty, "test-host"
        os.isatty = lambda fd: True
        box = []
        worker = threading.Thread(target=lambda: box.append(hh.ask_console("(agent_restrict_test: if you can read this the agent-mode guard failed; press Enter) ")), daemon=True)
        try:
            worker.start()
            worker.join(5)
        finally:
            os.isatty = real
            del os.environ["LLM_HARNESS_AGENT"]
        check("in agent mode a terminal question gets no answer at once (nothing waits on a hidden console)", not worker.is_alive() and box == [None], box)
    ws = tempfile.mkdtemp(prefix="harness-agentr-")
    out = run(ws, AGENT, "@RUN " + PY + " -V")
    check("agent mode refuses @RUN when the command is not on the allowlist", "runs only commands on this project's allowlist" in out and "Python 3" not in out, out)
    out = run(ws, CHAT, "@RUN " + PY + " -V; python3 -V")
    check("the chat flow still runs it through the shell", "Python 3" in out and "allowlist" not in out, out)
    allow = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--agent-allow", PY, "-V"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60).stdout.decode("utf-8", "replace")
    out = run(ws, AGENT, "@RUN " + PY + " -V")
    check("an allowlisted program with matching arguments runs, without a shell", "Python 3" in out and "allowlist" not in out, (allow, out))
    out = run(ws, AGENT, "@RUN " + PY + " -V; echo hi")
    check("shell operators are refused even after an allowlisted program", "shell operators" in out, out)
    out = run(ws, AGENT, "@GIT_COMMIT feat: x", "/a.txt", "@END_GIT_COMMIT")
    check("agent mode refuses git changes", "[REFUSED] auto-shell: git changes" in out, out)
    tw = tempfile.mkdtemp(prefix="harness-trust-")
    git = lambda *a: subprocess.run(["git"] + list(a), cwd=tw, stdout=subprocess.PIPE, stderr=subprocess.STDOUT).stdout.decode("utf-8", "replace")
    git("init", "-q")
    git("config", "user.email", "t@example.com")
    git("config", "user.name", "t")
    with open(os.path.join(tw, "a.txt"), "w") as f:
        f.write("first line here\n")
    git("add", "-A")
    git("commit", "-qm", "init")
    user_env = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
    trust = lambda env, *a: subprocess.run([sys.executable, HARNESS, "--workspace", tw, "--trust"] + list(a), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=env).stdout.decode("utf-8", "replace")
    edit = lambda old, new: ["@SCOPE trust work | a.txt, %s/x.txt" % MEMORY_DIR, "@FILE /a.txt", "@HUNK TOP | e", "=== OLD ===", old, "=== NEW ===", new, "=== END ==="]
    read_a = lambda: open(os.path.join(tw, "a.txt")).read()
    run(tw, AGENT, "@GREP first line")
    base_br = git("rev-parse", "--abbrev-ref", "HEAD").strip()
    out = trust(AGENT, "alpha")
    check("a chat cannot switch trust on", "[REFUSED] --trust is the user's own switch" in out, out)
    out = run(tw, AGENT, *edit("first line here", "changed line"))
    check("without trust agent mode refuses code changes", "code changes are applied only" in out and "changed line" not in read_a(), out)
    out = trust(user_env, "alpha")
    check("the user's --trust names the chat it trusts, with no end time by default", "TRUST for" in out and "session alpha" in out and "with no end time" in out, out)
    out = run(tw, AGENT, *edit("first line here", "changed line"))
    check("the trusted chat applies its own edit", "changed line" in read_a(), out)
    check("its footer says it is trusted and for how long", "TRUSTED BY THE USER with no end time" in out, out)
    # Comment (workaround): the check looked for a bare "42", which run timings and the RUN TIME line can contain under a loaded full-suite run ("0.42s"), so it failed now and then with nothing run (inferred, 2026-12-07); the marker is a word no timing prints
    out = run(tw, AGENT, "@RUN " + PY + " -c \"print('ran-' + str(41+1))\"")
    check("a trusted chat's @RUN still keeps to the allowlist", "runs only commands on this project's allowlist" in out and "ran-42" not in out, out)
    out = run(tw, AGENT, "@RUN git push")
    # Comment (decision): harness.py names the kind of git command; the engine (rust-direct, 2026-12-23) names the command and says nothing ran; either refusal proves it
    check("git publishing through @RUN stays refused", "[REFUSED] git commands" in out or ("[REFUSED] 'git push'" in out and "nothing was run" in out), out)
    out = run(tw, AGENT, "@GIT_COMMIT fix: trusted change", "/a.txt", "@END_GIT_COMMIT", "@DESK --recommend k | test")
    check("the trusted chat commits", git("log", "-1", "--format=%s").strip() == "fix: trusted change", out)
    check("trusted work lands on a checkpoint branch, not on the user's", git("rev-parse", "--abbrev-ref", "HEAD").strip().startswith("trust/alpha-") and "fix: trusted change" not in git("log", base_br, "--format=%s"), git("branch"))
    turn = lambda ev: subprocess.run([sys.executable, HARNESS, "--workspace", tw, "--new-turn", ev], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=AGENT).stdout.decode("utf-8", "replace")
    o1, o2 = turn("p1"), turn("p2")
    check("a new prompt lists the unreviewed trusted commits, new ones marked", "UNREVIEWED TRUSTED WORK" in o1 and "  NEW " in o1 and "fix: trusted change" in o1, o1)
    check("the next prompt no longer marks them new", "UNREVIEWED TRUSTED WORK" in o2 and "  NEW " not in o2, o2)
    out = run(tw, AGENT, "@GIT_PUSH")
    check("push still waits for the user", "only commits, folds and @GIT_PULL (a fast-forward, or a clean merge) run from this chat" in out, out)
    out = run(tw, AGENT, "@NEW_FILE /%s/x.txt" % MEMORY_DIR, "x", "@END_NEW_FILE")
    check("a trusted chat cannot change the harness's own files", ("may not change /%s/x.txt" % MEMORY_DIR) in out and not os.path.exists(os.path.join(tw, MEMORY_DIR, "x.txt")), out)
    out = run(tw, AGENT, "@TAKEOVER beta")
    check("@TAKEOVER is still refused", "[REFUSED] session operation @TAKEOVER" in out, out)
    img = os.environ.get("LLM_HARNESS_TEST_IMAGE", "python:3.12-slim")
    have = bool(shutil.which("docker")) and subprocess.run(["docker", "info"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60).returncode == 0
    if have and subprocess.run(["docker", "image", "inspect", img], stdout=subprocess.PIPE, stderr=subprocess.STDOUT).returncode != 0:
        # Comment (workaround): a shell @RUN may land in a WSL distro without Docker integration, so the test pulls its image itself through the same docker the harness calls
        have = subprocess.run(["docker", "pull", img], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=900).returncode == 0
    if not have:
        print("SKIP sandbox checks: Docker is not running or the image %s could not be pulled" % img)
    else:
        out = trust(user_env, "alpha", "--sandbox", img)
        import re
        m = re.search(r"sandbox container (\S+)", out)
        check("trust with --sandbox starts its container", bool(m), out)
        name = m.group(1) if m else "none"
        out = run(tw, AGENT, "@RUN pwd; cat a.txt")
        check("a trusted @RUN runs inside the sandbox and sees the project's current files", "/work" in out and "changed line" in out, out)
        out = run(tw, AGENT, "@RUN touch .git/sandbox-probe")
        check("git's folder is read-only in the sandbox", not os.path.exists(os.path.join(tw, ".git", "sandbox-probe")), out)
        out = run(tw, AGENT, "@RUN python3 -c \"import socket; socket.create_connection(('1.1.1.1', 53), 3)\"")
        check("the sandbox has no network", "[exit 0 " not in out, out)
        trust(user_env, "off")
        gone = subprocess.run(["docker", "inspect", name], stdout=subprocess.PIPE, stderr=subprocess.STDOUT).returncode != 0
        check("--trust off removes the sandbox container", gone, name)
        trust(user_env, "alpha")
    out = run(tw, dict(AGENT, LLM_HARNESS_HOST_SESSION="h2"), *edit("changed line", "third line"))
    check("another host chat under the same session name is not trusted", "third line" not in read_a(), out)
    trust(user_env, "off")
    out = run(tw, AGENT, *edit("changed line", "third line"))
    check("--trust off ends it", "code changes are applied only" in out and "third line" not in read_a(), out)
    trust(user_env, "alpha", "0.0003")
    time.sleep(2)
    out = run(tw, AGENT, *edit("changed line", "third line"))
    check("trust ends at its time", "code changes are applied only" in out and "third line" not in read_a(), out)
    out = trust(user_env, "review")
    check("--trust review lists the trusted commits", "fix: trusted change" in out, out)
    out = trust(user_env, "keep")
    check("--trust keep merges the work into the user's branch", git("rev-parse", "--abbrev-ref", "HEAD").strip() == base_br and "fix: trusted change" in git("log", "--format=%s") and "trust/alpha-" not in git("branch"), (out, git("status", "--porcelain")))
    run(tw, AGENT, "@GREP changed")
    trust(user_env, "alpha")
    run(tw, AGENT, *edit("changed line", "to discard"))
    run(tw, AGENT, "@GIT_COMMIT fix: to discard", "/a.txt", "@END_GIT_COMMIT", "@DESK --recommend d | test")
    trust(user_env, "off")
    out = trust(user_env, "discard")
    check("--trust discard goes back and keeps the work on its branch", git("rev-parse", "--abbrev-ref", "HEAD").strip() == base_br and "fix: to discard" not in git("log", "--format=%s") and "trust/alpha-" in git("branch") and "changed line" in read_a(), out)
    trust(user_env, "alpha")
    run(tw, AGENT, *edit("changed line", "r1"))
    run(tw, AGENT, "@GIT_COMMIT fix: r1", "/a.txt", "@END_GIT_COMMIT", "@DESK --recommend k | test")
    r1 = git("rev-parse", "HEAD").strip()
    run(tw, AGENT, *edit("r1", "r2"))
    run(tw, AGENT, "@GIT_COMMIT fix: r2", "/a.txt", "@END_GIT_COMMIT", "@DESK --recommend k | test")
    out = trust(user_env, "rollback", r1[:7])
    check("rollback while trusted switches trust off itself first, then rolls back", "[TRUST OFF]" in out and "ROLLED BACK" in out, out)
    check("--trust rollback drops later commits and keeps them on a backup branch", git("rev-parse", "HEAD").strip() == r1 and "before-rollback" in git("branch") and "r1" in read_a(), (out, git("log", "--format=%h %s")))
    fenv = dict(AGENT, LLM_HARNESS_HOST_SESSION="h9")
    footer = lambda n: subprocess.run([sys.executable, HARNESS], input=("@SCRIPT [P: footer %d]\n@WORKSPACE %s\n@SESSION fox | footer check\n@GREP first line\n" % (n, ws)).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=fenv).stdout.decode("utf-8", "replace")
    f1, f2 = footer(1), footer(2)
    check("a prompt's first auto-shell run prints the goal and standing rules", "=== L1 CONTRACT" in f1, f1[-700:])
    check("later runs in the same prompt do not repeat them", "=== L1 CONTRACT" not in f2 and "so not repeated" in f2, f2[-700:])
    subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--new-turn", "f1"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=fenv)
    f3 = footer(3)
    check("a new prompt prints them again", "=== L1 CONTRACT" in f3, f3[-700:])
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
