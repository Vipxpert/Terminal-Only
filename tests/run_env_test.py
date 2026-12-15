# /llm_harness/tests/run_env_test.py
"""A @RUN's child gets the user's environment without the variables that describe only this harness run (the desk's colour, the chat it ran for, its label), so a suite run from the desk tab behaves as at a plain terminal; the user's own harness settings (its home) pass through."""
import os, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "harness.py")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def main():
    ws = tempfile.mkdtemp(prefix="harness-run-env-")
    with open(os.path.join(ws, "show_env.py"), "w") as f:
        f.write("import os\nprint('SEEN ' + ' '.join(sorted(k for k in os.environ if k.startswith('LLM_HARNESS_'))))\n")
    env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_AGENT", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
    env.update(LLM_HARNESS_COLOR="1", LLM_HARNESS_DESK_SESSION="chat-x", LLM_HARNESS_RUN_LABEL="a desk run", LLM_HARNESS_REVIEW_CHOICE="y", LLM_HARNESS_HOME=os.environ.get("LLM_HARNESS_HOME") or tempfile.mkdtemp(prefix="harness-run-env-home-"))
    text = "@WORKSPACE %s\n@SESSION envcheck | run env test\n@RUN python show_env.py\n" % ws
    out = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env).stdout.decode("utf-8", "replace")
    seen = next((l.split("SEEN", 1)[1].split() for l in out.splitlines() if "SEEN" in l and "print(" not in l), None)
    check("the child saw its environment", seen is not None, out[-2500:])
    seen = seen or []
    check("the run's own variables stay out of the child", not {"LLM_HARNESS_COLOR", "LLM_HARNESS_DESK_SESSION", "LLM_HARNESS_RUN_LABEL", "LLM_HARNESS_REVIEW_CHOICE"} & set(seen), seen)
    check("the user's own harness settings pass through", "LLM_HARNESS_HOME" in seen, seen)
    print("run env: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
