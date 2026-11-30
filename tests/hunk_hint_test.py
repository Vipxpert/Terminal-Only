# /llm_harness/tests/hunk_hint_test.py
"""Hunk-hint test: a hunk that puts LINE EDITS straight after @HUNK (no OLD block) is reported as malformed with a hint that LINE EDITS replaces NEW after OLD, and the target file is unchanged. Runs against the given harness in a temp folder."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
ENV["LLM_HARNESS_FETCH"] = "off"


def main():
    ws = tempfile.mkdtemp(prefix="harness-hunkhint-")
    with open(os.path.join(ws, "a.txt"), "w", encoding="utf-8") as f:
        f.write("one\ntwo\nthree\n")
    text = "@SCRIPT [P: hunk hint]\n@WORKSPACE %s\n@SESSION a | a work\n@FILE /a.txt\n@HUNK TOP | bad\n=== LINE EDITS ===\n2: changed\n=== END ===\n" % ws
    out = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV).stdout.decode("utf-8", "replace")
    ok = "line numbers count inside the OLD block" in out and open(os.path.join(ws, "a.txt"), encoding="utf-8").read() == "one\ntwo\nthree\n"
    print("%s a LINE EDITS block without OLD is malformed with the new hint and the file is unchanged" % ("PASS" if ok else "FAIL"))
    if not ok:
        print("    ..." + out[-1200:].replace("\n", "\n    "))
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
