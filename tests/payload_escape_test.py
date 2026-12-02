# /llm_harness/tests/payload_escape_test.py
"""Payload escape test: a character spelled as an escape in a script is decoded before any text is matched, so a script can replace text that holds an em dash even through a shell pipe that turns non-ASCII into '?'. Runs the given harness against a temp workspace."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
ENV["LLM_HARNESS_FETCH"] = "off"


def main():
    ws = tempfile.mkdtemp(prefix="harness-escape-")
    target = os.path.join(ws, "a.txt")
    with open(target, "w", encoding="utf-8", newline="\n") as f:
        f.write("alphabet\u2014betagamma\n")
    escape = "<<U+" + "2014" + ">>"
    lines = ["@SCRIPT [C: escape]", "@WORKSPACE " + ws, "@SESSION a | escape test", "@SCOPE escape | a.txt", "@TEXT_REPLACE /a.txt", "=== OLD ===", "alphabet" + escape + "betagamma", "=== NEW ===", "DONE", "=== END ==="]
    out = subprocess.run([sys.executable, HARNESS], input=("\n".join(lines) + "\n").encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=ENV).stdout.decode("utf-8", "replace")
    with open(target, encoding="utf-8") as f:
        after = f.read()
    ok = "DONE" in after
    print("%s an escaped em dash in a script matches the em dash on disk" % ("PASS" if ok else "FAIL"))
    if not ok:
        print("    ..." + (repr(after) + "\n" + out)[:2500].replace("\n", "\n    "))
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
