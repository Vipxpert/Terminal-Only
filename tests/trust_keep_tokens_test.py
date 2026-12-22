# /llm_harness/tests/trust_keep_tokens_test.py
"""Trust-keep test for llm_harness: a keep or a discard in --trust review switches back to the user's branch even when this checkout's .llm_harness/tokens.json is modified and the trusted commits changed it too (git refused that switch), and the local counts survive."""
import json, os, subprocess, sys, tempfile
from harness_source import project_dir
MEMORY_DIR = project_dir()

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ.setdefault("LLM_HARNESS_HOME", tempfile.mkdtemp(prefix="harness-keep-home-"))
RESULTS = []
USER = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_NO_PROMPT")}
AGENT = dict(USER, LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION="h1")


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def tokens(n):
    return json.dumps({"buckets": {"me@pc": {"tokens": n, "pastes": 0, "chars": 0, "sessions": {}}}})


def main():
    for word, done in (("k", "KEPT:"), ("d", "DISCARDED")):
        tw = tempfile.mkdtemp(prefix="harness-keep-tokens-")
        git = lambda *a: subprocess.run(["git"] + list(a), cwd=tw, stdout=subprocess.PIPE, stderr=subprocess.STDOUT).stdout.decode("utf-8", "replace")
        tok = os.path.join(tw, MEMORY_DIR, "tokens.json")
        git("init", "-q")
        git("config", "user.email", "t@example.com")
        git("config", "user.name", "t")
        os.makedirs(os.path.dirname(tok))
        with open(os.path.join(tw, "a.txt"), "w") as f:
            f.write("line 0\n")
        with open(tok, "w") as f:
            f.write(tokens(10))
        git("add", "-A")
        git("add", "-f", MEMORY_DIR + "/tokens.json")
        git("commit", "-qm", "init")
        base = git("rev-parse", "--abbrev-ref", "HEAD").strip()
        subprocess.run([sys.executable, HARNESS], input=("@SCRIPT [P: claim]\n@WORKSPACE %s\n@SESSION alpha | alpha\n@GREP line\n" % tw).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=AGENT)
        trust = lambda answers, *a: subprocess.run([sys.executable, HARNESS, "--workspace", tw, "--trust"] + list(a), input=answers.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=USER).stdout.decode("utf-8", "replace").replace("\r", "")
        trust("", "alpha")
        with open(tok, "w") as f:
            f.write(tokens(20))
        with open(os.path.join(tw, "a.txt"), "a") as f:
            f.write("trusted work\n")
        git("add", "-f", MEMORY_DIR + "/tokens.json", "a.txt")
        git("commit", "-qm", "fix: trusted work with a memory change")
        with open(tok, "w") as f:
            f.write(tokens(25))
        out = trust(word + "\nq\n", "review")
        check("%s switches back to the user's branch while tokens.json is modified" % word, done in out and git("rev-parse", "--abbrev-ref", "HEAD").strip() == base and "[FAILED]" not in out, out)
        try:
            with open(tok) as f:
                n = json.load(f)["buckets"]["me@pc"]["tokens"]
        except (OSError, ValueError, KeyError):
            n = None
        check("%s keeps this checkout's own token counts" % word, n == 25, "tokens now: %r\n%s" % (n, out))
    print("trust keep tokens: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
