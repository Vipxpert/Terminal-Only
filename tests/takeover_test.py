# /llm_harness/tests/takeover_test.py
"""Takeover test for llm_harness: @TAKEOVER lets a chat absorb another chat's work only on the user's own answer at the terminal (Enter agrees, n declines, no terminal changes nothing), refuses an unknown session, itself, a side script and a chat without a session before asking anything, and the moved work arrives: the write scope and an unread message. Every check runs the program as a user would: questions are answered at a pseudo-terminal (tty_answer), and where none exists (Windows) only the checks that rest on the typed answer skip, while the runs go ahead approved as from the desk."""
import json, os, subprocess, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tty_answer

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []
COUNT = [0]
MSG = "a note for alpha that was never read"
ASK = "asks to take over what session"
ENV = dict(os.environ, LLM_HARNESS_HOME=tempfile.mkdtemp(prefix="harness-takeover-home-"))
PLAIN_ENV = tty_answer.terminal_env(ENV)


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def script(ws, session, lines):
    """A numbered script; session None leaves out the @SESSION line."""
    COUNT[0] += 1
    head = ["@SCRIPT [C: takeover %d]" % COUNT[0], "@WORKSPACE " + ws] + (["@SESSION %s | %s work" % (session, session)] if session else [])
    return ("\n".join(head + list(lines)) + "\n").encode("utf-8")


def run(ws, session, *lines):
    """A run with no terminal, as an AI app's shell makes it: nobody can answer a question."""
    p = subprocess.run([sys.executable, HARNESS], input=script(ws, session, lines), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=PLAIN_ENV)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== L1 CONTRACT")[0]


def term(ws, session, lines, answers):
    """A run whose questions the user answers: typed at a pseudo-terminal where there is one, otherwise approved as from the desk (tty_answer.at_terminal)."""
    a = tty_answer.at_terminal([sys.executable, HARNESS], script(ws, session, lines), answers, ENV, timeout=120)
    return a._replace(out=a.out.split("=== L1 CONTRACT")[0])


def main():
    ws = tempfile.mkdtemp(prefix="harness-takeover-")
    with open(os.path.join(ws, "a.txt"), "w", newline="\n") as f:
        f.write("x\n")
    run(ws, "alpha", "@SCOPE alpha aim | a.txt")
    run(ws, "beta", "@LIST_DIR /")
    run(ws, "gamma", "@MESSAGE alpha | " + MSG + " | wait none")

    def reg():
        for name in (".terminal-only", ".llm_harness"):
            try:
                with open(os.path.join(ws, name, "sessions.json"), encoding="utf-8") as f:
                    return json.load(f)
            except (OSError, ValueError):
                continue
        return {}

    out = run(ws, "beta", "@TAKEOVER alpha")
    check("with no terminal nothing changes", "alpha" in reg() and "NOT DONE" in out, out)
    a = term(ws, "beta", ["@TAKEOVER alpha"], [(ASK, "n")])
    name = "answering n leaves the other chat's work where it is, after one question"
    if tty_answer.typed(a, name):
        check(name, a.done and "alpha" in reg() and a.out.count(ASK) == 1, a.out)
    # Comment (invariant): these runs have no answer to give; a question asked at a pseudo-terminal would hang them (done False), and approved as from the desk it would be agreed and alpha gone, so each case proves the refusal came before any question
    refused = []
    for session, lines in (("beta", ["@TAKEOVER nobody"]), ("beta", ["@TAKEOVER beta"]), ("beta", ["@SIDE", "@TAKEOVER alpha"]), (None, ["@TAKEOVER alpha"])):
        a = term(ws, session, lines, [])
        refused.append((a.done and "REFUSED" in a.out and ASK not in a.out and "alpha" in reg(), a.out[-600:]))
    check("an unknown session, itself, a side script and a chat without a session are refused before any question", all(ok for ok, _ in refused) and "alpha" in reg(), [o for ok, o in refused if not ok])
    a = term(ws, "beta", ["@TAKEOVER alpha"], [(ASK, "")])
    r = reg()
    paths = ((r.get("beta") or {}).get("scope") or {}).get("paths", [])
    check("Enter moves the work: the other session is gone and beta holds its write scope", a.done and (not a.typed or a.out.count(ASK) == 1) and "alpha" not in r and any("a.txt" in p for p in paths), (a.out, list(r), r.get("beta")))
    # Comment: the moved message is delivered in the take-over run's own footer, marked as sent to the other session before the merge
    check("and the unread message for the other session is sent again to beta", "before it was merged into you) " + MSG in a.out, a.out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
