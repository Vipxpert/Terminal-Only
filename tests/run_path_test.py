# /llm_harness/tests/run_path_test.py
"""Run PATH test: a run through bash starts with ~/.cargo/bin in front of PATH, because a non-login shell never reads the profile where rustup adds it. Skips on Windows, where a run uses PowerShell, and when there is no bash. Runs the given harness against a temp workspace."""
import os, shutil, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
ENV["LLM_HARNESS_FETCH"] = "off"


def main():
    if os.name == "nt" or not shutil.which("bash"):
        print("SKIP no bash on this machine")
        sys.exit(0)
    ws = tempfile.mkdtemp(prefix="harness-path-")
    lines = ["@SCRIPT [R: path]", "@WORKSPACE " + ws, "@SESSION a | path test", "@RUN echo PATH_IS=$PATH"]
    out = subprocess.run([sys.executable, HARNESS], input=("\n".join(lines) + "\n").encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=ENV).stdout.decode("utf-8", "replace")
    path_line = out.rsplit("PATH_IS=", 1)[1].split("\n", 1)[0] if "PATH_IS=" in out else ""
    ok = ".cargo/bin" in path_line
    print("%s a bash run has ~/.cargo/bin on its PATH" % ("PASS" if ok else "FAIL"))
    if not ok:
        print("    ..." + out[:2500].replace("\n", "\n    "))
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
