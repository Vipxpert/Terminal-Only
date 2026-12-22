# /llm_harness/tests/session_default_test.py
"""An auto-shell script with no @SESSION line continues the session its own host chat used last, so the once-per-prompt rules are not printed again; a script from another host chat takes no session. Temp project and home."""
import os, subprocess, sys, tempfile
from harness_source import project_dir
MEMORY_DIR = project_dir()

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []
USER = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID", "CODEX_SESSION_ID", "CODEX_THREAD_ID")}
USER["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="harness-sessdefault-home-")


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def main():
    tw = tempfile.mkdtemp(prefix="harness-sessdefault-")
    subprocess.run(["git", "init", "-q"], cwd=tw)
    os.makedirs(os.path.join(tw, MEMORY_DIR))
    with open(os.path.join(tw, "a.txt"), "w") as f:
        f.write("zz_marker\n")

    def run(host, script):
        env = dict(USER, LLM_HARNESS_AGENT="antigravity", LLM_HARNESS_HOST_SESSION=host)
        p = subprocess.run([sys.executable, HARNESS], input=script.encode("utf-8"), cwd=tw, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env)
        return p.stdout.decode("utf-8", "replace").replace("\r", "")

    out = run("ag1", "@SCRIPT [P: look]\n@SESSION alpha | look around\n@GREP zz_marker\n")
    check("the first script names its session", "THIS SESSION: alpha" in out, out)
    out = run("ag1", "@SCRIPT [P: look again]\n@GREP zz_marker\n")
    check("a script without @SESSION from the same chat continues that session and says so", "continuing this chat's session alpha" in out and "THIS SESSION: alpha" in out, out)
    check("it does not print the standing rules again in the same prompt", "[L1-Scope] Current request first" not in out, out)
    out = run("ag2", "@SCRIPT [P: other chat]\n@GREP zz_marker\n")
    check("a script without @SESSION from another chat takes no session", "continuing this chat's session" not in out and "THIS SESSION: alpha" not in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
