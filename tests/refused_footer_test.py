# /llm_harness/tests/refused_footer_test.py
"""Refused-footer test: a script without an @WORKSPACE line is refused with a short pointer and does not print the standing rules or notes. Imports nothing; runs the given harness."""
import os, subprocess, sys

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
ENV["LLM_HARNESS_FETCH"] = "off"


def main():
    text = "@SCRIPT [P: no workspace]\n@SESSION a | a work\n@LIST_DIR /\n"
    out = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=ENV).stdout.decode("utf-8", "replace")
    ok = "[REFUSED] missing '@WORKSPACE" in out and "L1 CONTRACT" not in out and "[L1-" not in out
    print("%s a run refused for a missing workspace prints no standing rules" % ("PASS" if ok else "FAIL"))
    if not ok:
        print("    ..." + out[-1200:].replace("\n", "\n    "))
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
