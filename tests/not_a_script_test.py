# /llm_harness/tests/not_a_script_test.py
"""Code piped into the harness instead of a script (no directive line) runs nothing, takes no script number, and the reply shows the script form. Temp folder, against the given harness."""
import os, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def main():
    d = tempfile.mkdtemp(prefix="harness-notscript-")
    env = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
    env["HOME"] = env["USERPROFILE"] = d
    code = "import os\nfor entry in sorted(os.listdir('.')):\n    print(entry)\n"
    p = subprocess.run([sys.executable, HARNESS], input=code.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, cwd=d, env=env, timeout=60)
    out = p.stdout.decode("utf-8", "replace")
    check("piped Python is refused as not a script", "NOT A HARNESS SCRIPT" in out and "It began: import os" in out, out)
    check("it runs nothing and takes no script number", "EXECUTING" not in out and "[ASSIGNED]" not in out, out)
    check("the reply shows the script form", "@SCRIPT [P: look around]" in out and "@RUN <command>" in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
