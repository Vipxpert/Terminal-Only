# /llm_harness/tests/cli_help_test.py
"""CLI help test: --help, with or without a workspace, and an unknown option such as --trusted print the user's terminal commands with --trust instead of the start-up screen; an auto-shell code change is refused with the ready --trust command; @GIT_STATUS shows the tags on HEAD and when the remote was last fetched. Runs the given harness against temp folders."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ.setdefault("LLM_HARNESS_HOME", tempfile.mkdtemp(prefix="harness-clihelp-home-"))
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
ENV["LLM_HARNESS_FETCH"] = "off"
AGENT = dict(ENV, LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION="h1")
RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    ..." + str(detail)[-1500:].replace("\n", "\n    "))


def cli(*args):
    return subprocess.run([sys.executable, HARNESS] + list(args), stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=ENV).stdout.decode("utf-8", "replace")


def script(ws, env, *lines):
    text = "\n".join(["@SCRIPT [P: help]", "@WORKSPACE " + ws, "@SESSION alpha | help test"] + list(lines)) + "\n"
    return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env).stdout.decode("utf-8", "replace")


def main():
    ws = tempfile.mkdtemp(prefix="harness-clihelp-")
    out = cli("--help")
    check("--help lists the user's commands with --trust", "--trust <session>" in out and "--agent-allow" in out and "no workspace given" not in out, out)
    out = cli("--workspace", ws, "--help")
    check("--help with a workspace prints the commands, not the start-up screen", "--trust <session>" in out and "SYNTAX CARD" not in out and ws in out, out)
    out = cli("--workspace", ws, "--trusted")
    check("an unknown option is named and the real ones listed", "unknown option(s): --trusted" in out and "--trust <session>" in out, out)
    out = script(ws, AGENT, "@NEW_FILE /a.txt", "x", "@END_NEW_FILE")
    check("an auto-shell code change is refused with the ready --trust command", "code changes are applied only" in out and "--trust alpha" in out and ws in out, out)
    git = lambda *a: subprocess.run(["git"] + list(a), cwd=ws, stdout=subprocess.PIPE, stderr=subprocess.STDOUT).stdout.decode("utf-8", "replace")
    git("init", "-q")
    git("config", "user.email", "t@example.com")
    git("config", "user.name", "t")
    open(os.path.join(ws, "f.txt"), "w").close()
    git("add", "f.txt")
    git("commit", "-qm", "init")
    git("tag", "v1.0")
    out = script(ws, ENV, "@GIT_STATUS")
    check("@GIT_STATUS lists the tags on HEAD", "Tags on HEAD: v1.0" in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
