# /llm_harness/tests/chat_link_test.py
"""Chat-address test for llm_harness: a session can carry its chat's address, which the session list and every refusal involving that session show, so the user can find the other chat again."""
import os, subprocess, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tty_answer as T  # noqa: E402

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
WS = tempfile.mkdtemp(prefix="harness-link-")
RESULTS = []
STEP = [0]
LINK = "https://chat.example/c/alpha-123"


def run(session, *lines, footer=False):
    STEP[0] += 1
    head = ["@SCRIPT [C: step %d]" % STEP[0], "@SESSION " + session, "@WORKSPACE " + WS]
    p = subprocess.run([sys.executable, HARNESS], input="\n".join(head + list(lines) + [""]).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    out = p.stdout.decode("utf-8", "replace").replace("\r", "")
    return out if footer else out.split("=== L1 CONTRACT")[0]


def user(*args):
    p = subprocess.run([sys.executable, HARNESS, "--workspace", WS] + list(args), stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    return p.stdout.decode("utf-8", "replace")


# Comment: the URL question is what these checks answer, so it is left out of the questions tty_answer answers on any run
NO_URL = tuple(s for s in T.STANDING if s[0] != "needs its URL")


def run_tty(text, keys, env=None):
    """Run the harness with the script on stdin at a pseudo-terminal; each key answers the next URL question once it shows (every form of it ends 'type n to skip' or 'type n to cancel'). Returns the output and whether the run ended by itself with each key typed."""
    rc, out, given = T.run_answering([sys.executable, HARNESS], text.encode("utf-8"), [("type n to", k) for k in keys], env or dict(os.environ), timeout=60, standing=NO_URL)
    return out, rc == 0 and given == len(keys)


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + out[-700:].replace("\n", "\n    "))


def main():
    link = LINK.replace("@@", "")
    with open(os.path.join(WS, "a.txt"), "w") as f:
        f.write("first line here\n")
    out = run("alpha | work on a", "@SCOPE edit a | a.txt")
    check("without a terminal no address question is asked", "needs its URL" not in out, out)
    out = user("--link", "alpha", link)
    check("the user's --link command stores a chat address", "LINKED: session alpha" in out, out)
    out = user("--link", "nobody", link)
    check("--link refuses an unknown session", "no session named nobody" in out, out)
    out = run("beta | other work", "@FILE /a.txt", "@HUNK TOP | e", "--- [OLD CODE] ---", "first line here", "+++ [NEW CODE] +++", "changed line", "=== [END HUNK] ===")
    check("a refused change shows the owner's chat address", "inside session alpha's scope" in out and "(chat: %s)" % link in out, out)
    out = run("beta | other work", "@SCOPE overlap | a.txt")
    check("a refused scope shows the other chat's address", "[SCOPE REFUSED]" in out and "(chat: %s)" % link in out, out)
    check("the session list shows the address", "chat: %s" % link in out, out)
    first_tty = ["at a terminal a new session is asked once for its chat address", "the address is kept and not asked for again", "an answer that is not a web address is not saved", "after an invalid answer the question comes again"]
    if not T.AVAILABLE:
        for name in first_tty:
            T.no_terminal(name)
    else:
        script = lambda n: "\n".join(["@SCRIPT [P: look %d]" % n, "@SESSION gamma | g", "@WORKSPACE " + WS, "@GREP first line", ""])
        out, done = run_tty(script(1), [link.replace("alpha-123", "gamma")])
        check(first_tty[0], done and out.count("needs its URL") == 1, out)
        out, done = run_tty(script(2), [])
        check(first_tty[1], done and "needs its URL" not in out and "chat: " + link.replace("alpha-123", "gamma") in out, out)
        delta = lambda n: "\n".join(["@SCRIPT [P: delta %d]" % n, "@SESSION delta | d", "@WORKSPACE " + WS, "@GREP first line", ""])
        out, done = run_tty(delta(1), ["not an address"] * 5)
        check(first_tty[2], done and "[NOT SAVED]" in out and "chat: not an address" not in out, out)
        out, done = run_tty(delta(2), [""] * 5)
        check(first_tty[3], done and "needs its URL" in out, out)
    out = run("alpha | work on a", "@CHAT_LINK https://chat.example/c/alpha-NEW")
    check("@CHAT_LINK replaces a wrong address and says what it replaced", "[CHAT LINK] alpha -> https://chat.example/c/alpha-NEW" in out and "(was %s)" % LINK in out, out)
    out = run("beta | other work", "@SCOPE overlap two | a.txt")
    check("the new address is the one other chats show", "(chat: https://chat.example/c/alpha-NEW)" in out and LINK not in out, out)
    out = run("alpha | work on a", "@CHAT_LINK banana")
    check("an address that is not a web address is refused and the old one stays", "[CHAT LINK REFUSED]" in out and "chat: https://chat.example/c/alpha-NEW" in run("beta | other work", "@SCOPE overlap three | a.txt"), out)
    out = run("alpha | work on a", "@CHAT_LINK")
    check("without an address and without a terminal it says what is on file and how to change it", "current: https://chat.example/c/alpha-NEW" in out and "@CHAT_LINK <address>" in out, out)
    STEP[0] += 1
    p = subprocess.run([sys.executable, HARNESS], input=("@SCRIPT [C: step %d]\n@WORKSPACE %s\n@CHAT_LINK https://chat.example/c/x\n" % (STEP[0], WS)).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    text = p.stdout.decode("utf-8", "replace")
    check("@CHAT_LINK needs a session", "needs an @SESSION line" in text, text)
    second_tty = ["at a terminal the address cannot be skipped: Enter and a wrong answer ask again", "once given it is kept", "a bare @CHAT_LINK at a terminal asks for the new address", "a bare @CHAT_LINK retries an invalid address and saves the valid one"]
    if not T.AVAILABLE:
        for name in second_tty:
            T.no_terminal(name)
    else:
        scr = lambda n, *extra: "\n".join(["@SCRIPT [P: look %d]" % n, "@SESSION delta | d", "@WORKSPACE " + WS] + list(extra) + ["@GREP first line", ""])
        out, done = run_tty(scr(10), ["", "nope", "https://chat.example/c/delta"])
        check(second_tty[0], done and out.count("That is not a URL") >= 2 and "needs its URL" in out, out)
        out, done = run_tty(scr(11), [])
        check(second_tty[1], done and "needs its URL" not in out and "chat: https://chat.example/c/delta" in out, out)
        out, done = run_tty(scr(12, "@CHAT_LINK"), ["https://chat.example/c/delta2"])
        check(second_tty[2], done and "[CHAT LINK] delta -> https://chat.example/c/delta2" in out, out)
        out, done = run_tty(scr(13, "@CHAT_LINK"), ["bad-url", "https://chat.example/c/delta3"])
        check(second_tty[3], done and "That is not a URL" in out and "[CHAT LINK] delta -> https://chat.example/c/delta3" in out, out)
    STEP[0] += 1
    subprocess.run([sys.executable, HARNESS], input=("@SCRIPT [P: host %d]\n@SESSION hosted | h\n@WORKSPACE %s\n@GREP first line\n" % (STEP[0], WS)).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=dict(os.environ, CLAUDE_CODE_SESSION_ID="host-abc"))
    host_tty = ["a chat a host app runs is never asked for its URL", "a chat with no host is still asked"]
    if not T.AVAILABLE:
        T.no_terminal(host_tty[0], "it shows a question not asked at a terminal, where it would be asked if it were")
        T.no_terminal(host_tty[1])
    else:
        # Comment: the user runs a host chat's script at the terminal (no host in this run's environment); the session's record names its host, and that alone keeps the question away
        look = lambda n, who: "\n".join(["@SCRIPT [P: host look %d]" % n, "@SESSION %s" % who, "@WORKSPACE " + WS, "@GREP first line", ""])
        out, done = run_tty(look(1, "hosted"), [])
        check(host_tty[0], done and "needs its URL" not in out and "first line here" in out, out)
        out, done = run_tty(look(2, "beta"), ["n"])
        check(host_tty[1], done and out.count("needs its URL") == 1, out)
    print("test workspace: " + WS)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
