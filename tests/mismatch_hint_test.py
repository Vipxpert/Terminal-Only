# /llm_harness/tests/mismatch_hint_test.py
"""Mismatch hint test: a hunk whose OLD text is not on disk is reported as a mismatch with a hint to use @TEXT_REPLACE for one long line. Runs the given harness against a temp workspace."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
ENV["LLM_HARNESS_FETCH"] = "off"


def main():
    ws = tempfile.mkdtemp(prefix="harness-hint-")
    with open(os.path.join(ws, "a.txt"), "w", encoding="utf-8", newline="\n") as f:
        f.write("alpha beta gamma\n")
    lines = ["@SCRIPT [C: hint]", "@WORKSPACE " + ws, "@SESSION a | hint test", "@SCOPE hint | a.txt", "@FILE /a.txt", "@HUNK alpha | wrong text", "=== OLD ===", "alpha beta WRONG", "=== NEW ===", "z", "=== END ==="]
    out = subprocess.run([sys.executable, HARNESS], input=("\n".join(lines) + "\n").encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=ENV).stdout.decode("utf-8", "replace")
    ok = "[MISMATCH]" in out and "@TEXT_REPLACE /<path>" in out
    print("%s a hunk mismatch hints at @TEXT_REPLACE for one long line" % ("PASS" if ok else "FAIL"))
    if not ok:
        print("    ..." + out[:2500].replace("\n", "\n    "))
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
