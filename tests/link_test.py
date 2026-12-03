# /llm_harness/tests/link_test.py
"""Link-verdict test for llm_harness: a project-shared link to a function in an attached git checkout shows NEEDS REVIEW only to chats whose scope covers its downstream paths and only when that function changes (an https or ssh form of the remote both match), needs change keeps the notice with its reason, confirmed clears it, and @VERDICTS links lists the state."""
import json, os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
A, B, PEERS = (tempfile.mkdtemp(prefix="harness-link-%s-" % n) for n in ("a", "b", "p"))
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
ENV.update(LLM_HARNESS_PEER_DIR=PEERS, LLM_HARNESS_FETCH="off")
RULES = os.path.join(A, "rules.py")
RESULTS = []


def git(*args):
    subprocess.run(["git", "-C", A, "-c", "user.name=t", "-c", "user.email=t@t"] + list(args), stdout=subprocess.PIPE, stderr=subprocess.STDOUT)


def edit(old, new):
    with open(RULES, encoding="utf-8") as f:
        text = f.read()
    with open(RULES, "w", encoding="utf-8") as f:
        f.write(text.replace(old, new))


def run(session, *lines):
    head = ["@SESSION %s | link work" % session, "@WORKSPACE " + B]
    p = subprocess.run([sys.executable, HARNESS], input="\n".join(head + list(lines) + [""]).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== L1 CONTRACT")[0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + out[-900:].replace("\n", "\n    "))


def main():
    with open(RULES, "w", encoding="utf-8") as f:
        f.write("def late(minutes):\n    return minutes > 5\n\n\ndef other():\n    return 1\n")
    git("init", "-q")
    git("remote", "add", "origin", "https://github.com/Acme/hr.git")
    git("add", "-A")
    git("commit", "-qm", "init")
    with open(os.path.join(PEERS, "folders.json"), "w", encoding="utf-8") as f:
        json.dump({"folders": {"hr": {"path": A, "mode": "inspect"}}}, f)
    out = run("builder", "@SCOPE attendance | src/attendance/**", "@VERDICT link:late-rule | declare | hr::rules.py#late -> src/attendance")
    check("a link is declared against the attached project's remote identity", "[LINK DECLARED] late-rule: github.com/acme/hr" in out, out)
    out = run("builder", "@GREP nothing")
    check("a confirmed link gives no notice", "LINK late-rule" not in out, out)
    edit("return 1", "return 2")
    out = run("builder", "@GREP nothing")
    check("a change to another function in the same file gives no notice", "LINK late-rule" not in out, out)
    git("remote", "set-url", "origin", "git@github.com:acme/hr.git")
    edit("minutes > 5", "minutes > 10")
    out = run("builder", "@GREP nothing")
    check("a change to the linked function gives NEEDS REVIEW, naming the compared copy (ssh form of the remote matches)", "LINK late-rule NEEDS REVIEW" in out and "your copy 'hr'" in out, out)
    out = run("reader", "@SCOPE docs | docs/**", "@GREP nothing")
    check("a chat whose scope does not cover the downstream paths sees nothing", "LINK late-rule" not in out, out)
    run("builder", "@VERDICT link:late-rule | needs change | the threshold moved to 10")
    out = run("builder", "@GREP nothing")
    check("needs change keeps the notice with its reason", "LINK late-rule NEEDS CHANGE: the threshold moved to 10" in out, out)
    run("builder", "@VERDICT link:late-rule | confirmed | calc updated to 10")
    out = run("builder", "@GREP nothing")
    check("confirmed clears the notice", "LINK late-rule" not in out, out)
    out = run("reader", "@VERDICTS links")
    check("@VERDICTS links lists the link and its state for any chat", "late-rule [CONFIRMED]" in out, out)
    print("test folders: %s %s" % (A, B))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
