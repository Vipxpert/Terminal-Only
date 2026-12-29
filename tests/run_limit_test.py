# /llm_harness/tests/run_limit_test.py
"""Run limit test, from the rule (owner, 2026-12-29, round two): a @RUN stopped at its time limit has failed. The script's exit code is not 0, the last line of the run's own output says it was cut off and after how many seconds, and what it printed before stays readable; in a manual chat and in auto-shell. A run that ends in time stays as it was; a run that fails by itself keeps its own code. Runs the engine (LLM_RUST_BIN, else argv[1]) against temp workspaces."""
import os, subprocess, sys, tempfile

BIN = os.environ.get("LLM_RUST_BIN") or (sys.argv[1] if len(sys.argv) > 1 else "")
CLI = os.environ.get("LLM_HARNESS_BIN") or BIN
DROP = ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "CODEX_SESSION_ID", "CODEX_THREAD_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_TRUST", "LLM_HARNESS_SESSION")
BASE = {k: v for k, v in os.environ.items() if k not in DROP}
BASE.update(LLM_HARNESS_FETCH="off", LLM_HARNESS_NO_REAL_TABS="1", LLM_HARNESS_DESK="0", LLM_HARNESS_HOME=tempfile.mkdtemp(prefix="limit-home-"))
CHAT = dict(BASE)
AGENT = dict(BASE, LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION="h-limit")
PY = "python3" if subprocess.run(["python3", "-V"], capture_output=True).returncode == 0 else "python"
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-2500:].replace("\n", "\n    "))


def workspace():
    ws = tempfile.mkdtemp(prefix="harness-limit-")
    files = {
        "slow.py": "import sys, time\nprint('before-cut line one', flush=True)\nprint('before-cut line two', flush=True)\ntime.sleep(30)\nprint('never printed', flush=True)\n",
        "quick.py": "print('in-time output')\n",
        "own.py": "import sys\nprint('own failure output')\nsys.exit(3)\n",
    }
    for name, body in files.items():
        with open(os.path.join(ws, name), "w", encoding="utf-8") as f:
            f.write(body)
    return ws


def run(ws, env, *lines):
    script = "\n".join(["@SCRIPT [P: limit]", "@WORKSPACE " + ws, "@SESSION a | run limit test"] + list(lines)) + "\n"
    p = subprocess.run([BIN], input=script.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180, env=env)
    return p.returncode, p.stdout.decode("utf-8", "replace").replace("\r", "")


def run_block(out):
    """The lines of the first @RUN's own section: from its banner to the next section header."""
    start = out.find("=== RUN:")
    if start < 0:
        return []
    body = out[start:].split("\n")[1:]
    block = []
    for ln in body:
        if ln.startswith("==="):
            break
        block.append(ln)
    return [l for l in block if l.strip()]


def cut_checks(mode, code, out, limit):
    block = run_block(out)
    last = block[-1] if block else ""
    check("%s: a run stopped at its %ss limit ends the script with a code that is not 0 (%s)" % (mode, limit, code), code != 0, out)
    check("%s: the run's last line says it was cut off and after %ss" % (mode, limit), ("cut off" in last.lower() or "stopped" in last.lower()) and ("%ss" % limit) in last and "fail" in last.lower(), "\n".join(block))
    firsts = [i for i, l in enumerate(block) if "before-cut line one" in l]
    seconds = [i for i, l in enumerate(block) if "before-cut line two" in l]
    check("%s: what the run printed before the cut stays readable above that line" % mode, bool(firsts) and bool(seconds) and firsts[0] < seconds[0] < len(block) - 1 and "never printed" not in out, "\n".join(block))


def main():
    if not BIN:
        print("SKIP run_limit: no engine given (LLM_RUST_BIN)")
        return
    # manual chat
    ws = workspace()
    code, out = run(ws, CHAT, "@RUN --timeout 2 %s slow.py" % PY)
    cut_checks("manual chat", code, out, 2)
    code, out = run(ws, CHAT, "@RUN --timeout 20 %s quick.py" % PY)
    block = run_block(out)
    check("manual chat: a run that ends in time keeps its exit 0, its output and no cut-off line", code == 0 and any("in-time output" in l for l in block) and any("[exit 0" in l for l in block) and not any("cut off" in l.lower() for l in block), out)
    code, out = run(ws, CHAT, "@RUN --timeout 20 %s own.py" % PY)
    block = run_block(out)
    check("manual chat: a run that fails by itself keeps its own code 3, with no cut-off line and no cut exit", code != 124 and any("[exit 3" in l for l in block) and not any("cut off" in l.lower() for l in block) and any("own failure output" in l for l in block), out)
    # auto-shell: the allowlist lets this program run; the rule is the same
    aws = workspace()
    allow = subprocess.run([CLI, "--workspace", aws, "--agent-allow", PY, "*.py"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=CHAT).stdout.decode("utf-8", "replace")
    code, out = run(aws, AGENT, "@RUN --timeout 2 %s slow.py" % PY)
    if "auto-shell runs only commands on this project's allowlist" in out:
        check("auto-shell: the test could allow its program (--agent-allow)", False, allow + "\n" + out)
    else:
        cut_checks("auto-shell", code, out, 2)
    code, out = run(aws, AGENT, "@RUN --timeout 20 %s own.py" % PY)
    block = run_block(out)
    check("auto-shell: a run that fails by itself keeps its own code 3, with no cut-off line and no cut exit", code != 124 and any("[exit 3" in l for l in block) and not any("cut off" in l.lower() for l in block), out)
    print("run_limit: %d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
