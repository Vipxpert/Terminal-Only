# /llm_harness/tests/menu_test.py
"""Menu test: --menu reads its choices from its input, takes a pasted project folder, lists that project's sessions with their chat URLs, sets a new URL, rejects a path that is no folder, then quits. Runs the given harness against a temp workspace and a temp home, so the real project list is never touched."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
ENV["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="harness-menu-home-")
ENV["LLM_HARNESS_NO_COPY"] = "1"
ENV["LLM_HARNESS_FETCH"] = "off"
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[:1500].replace("\n", "\n    "))


def run(args, text):
    p = subprocess.run([sys.executable, HARNESS] + args, input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=ENV)
    return p.returncode, p.stdout.decode("utf-8", "replace").replace("\r", "")


def main():
    ws = tempfile.mkdtemp(prefix="harness-menu-ws-")
    run([], "\n".join(["@SCRIPT [P: seed]", "@WORKSPACE " + ws, "@SESSION a | menu test", "@CHAT_LINK https://example.com/c/1"]) + "\n")
    code, out = run(["--menu"], "p\n%s\n2\n3\n1\nhttps://example.com/c/2\n2\nq\n" % ws)
    check("the menu takes a pasted project folder and ends on q", code == 0 and "sessions: 1" in out, out)
    check("the sessions screen shows the chat URL", "chat URL: https://example.com/c/1" in out, out)
    check("a new chat URL can be set and is shown after", "saved for a" in out and "chat URL: https://example.com/c/2" in out, out)
    code, out = run(["--menu"], "p\n%s\nq\n" % os.path.join(ws, "no-such-folder"))
    check("a path that is no folder is refused and the menu goes on", code == 0 and "not a folder" in out, out)
    code, out = run(["--menu"], "p\n%s\n6\na\npytest\n.*\nb\n7\n1\nb\nq\n" % ws)
    check("a program can be allowed for auto-shell from the menu", code == 0 and "pytest  .*" in out, out)
    check("a setting can be switched from the menu", "COMPACTION-AWARE L1 IS OFF" in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
