# /llm_harness/tests/playbook_hosts_test.py
"""Playbook test: @PLAYBOOK host-boundaries prints the playbook, and the playbook list names it. Runs against the given harness in a temp folder."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
ENV["LLM_HARNESS_FETCH"] = "off"


def main():
    ws = tempfile.mkdtemp(prefix="harness-pbhost-")
    text = "@SCRIPT [P: playbook host test]\n@WORKSPACE %s\n@SESSION a | a work\n@PLAYBOOK\n@PLAYBOOK host-boundaries\n" % ws
    out = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV).stdout.decode("utf-8", "replace")
    ok = "host-boundaries" in out and "Know which mode you are in" in out and "clone-project" in out
    print("%s the host-boundaries playbook is listed and opens" % ("PASS" if ok else "FAIL"))
    if not ok:
        print("    ..." + out[-1200:].replace("\n", "\n    "))
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
