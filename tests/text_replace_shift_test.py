# /llm_harness/tests/text_replace_shift_test.py
"""Text-replace shift test: a whole-file @TEXT_REPLACE still matches after an earlier hunk in the same script added a line above its target. Runs the given harness against a temp workspace."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
ENV["LLM_HARNESS_FETCH"] = "off"


def main():
    ws = tempfile.mkdtemp(prefix="harness-shift-")
    target = os.path.join(ws, "a.txt")
    with open(target, "w", encoding="utf-8", newline="\n") as f:
        f.write("one\ntwo\nthree three three\n")
    lines = ["@SCRIPT [C: shift]", "@WORKSPACE " + ws, "@SESSION a | shift test", "@SCOPE shift | a.txt", "@FILE /a.txt", "@HUNK one | add a line on top", "=== OLD ===", "one", "=== NEW ===", "zero", "zero too", "one", "=== END ===",
             "@TEXT_REPLACE /a.txt", "=== OLD ===", "three three three", "=== NEW ===", "THREE", "=== END ==="]
    out = subprocess.run([sys.executable, HARNESS], input=("\n".join(lines) + "\n").encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=ENV).stdout.decode("utf-8", "replace")
    with open(target, encoding="utf-8") as f:
        after = f.read().replace("\r", "")
    ok = "zero\nzero too\none\ntwo\nTHREE" in after
    print("%s a whole-file text replace still matches after an earlier hunk added a line above it" % ("PASS" if ok else "FAIL"))
    if not ok:
        print("    ..." + (repr(after) + "\n" + out)[:2500].replace("\n", "\n    "))
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
