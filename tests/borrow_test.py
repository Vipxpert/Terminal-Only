# /llm_harness/tests/borrow_test.py
"""Borrow test for llm_harness: @BORROW lends a session's work to another chat only on the user's answer at the terminal (no terminal, no change), the owner is marked LENT and cannot change the lent files, the borrower stays the author of its changes, borrowing work that is already lent moves the loan (the owner stays the owner, the earlier holder keeps its own files and is told), @RETURN puts the files back in the owner's scope with the result, and @RECLAIM with n only asks while Enter takes the work back. Every check runs the program as a user would: the questions are answered at a pseudo-terminal (tty_answer), and the loans are read from the session registry the program writes."""
import glob, importlib.util, json, os, re, subprocess, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tty_answer

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []
COUNT = [0]
ENV = dict(os.environ, LLM_HARNESS_HOME=tempfile.mkdtemp(prefix="harness-borrow-home-"))
PLAIN_ENV = tty_answer.terminal_env(ENV)


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def script(ws, session, lines):
    COUNT[0] += 1
    return ("\n".join(["@SCRIPT [C: borrow %d]" % COUNT[0], "@WORKSPACE " + ws, "@SESSION %s | %s work" % (session, session)] + list(lines)) + "\n").encode("utf-8")


def run(ws, session, *lines):
    """A run with no terminal, as an AI app's shell makes it: nobody can answer a question."""
    p = subprocess.run([sys.executable, HARNESS], input=script(ws, session, lines), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=PLAIN_ENV)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== L1 CONTRACT")[0]


def term(ws, session, lines, answers):
    """A run at the user's terminal: each (question text, reply) is typed once its question shows. Returns (output, done), done being True only when every expected question showed and was answered and the run ended by itself with exit 0."""
    rc, out, given = tty_answer.run_answering([sys.executable, HARNESS], script(ws, session, lines), answers, ENV, timeout=120)
    # Comment (invariant): a run killed at the time limit, or a question that never showed, must fail the check it feeds; the state it leaves could otherwise match by chance
    return out.split("=== L1 CONTRACT")[0], rc == 0 and given == len(answers)


def setup(ws, session, lines, answers):
    """A terminal run that only prepares a later check: when it goes wrong, the suite says so here instead of failing further down for no visible reason."""
    out, done = term(ws, session, lines, answers)
    check("setup run %s %s answered and ended" % (session, " ".join(lines)), done, out)
    return out


def replace(ws, session, new):
    return run(ws, session, "@TEXT_REPLACE /a.txt | expect 1 | edit a", "--- [OLD TEXT] ---", "line one of alpha", "+++ [NEW TEXT] +++", new, "=== [END TEXT] ===")


def number(out):
    m = re.search(r"\[ASSIGNED\] [A-Z]+-(\d+)", out)
    return m.group(1) if m else ""


def memory(ws):
    """The project's memory folder (no git here, so the state lives in it): the new name once the engine moved it, or the old one harness.py keeps."""
    for name in (".terminal-only", ".llm_harness"):
        if os.path.isdir(os.path.join(ws, name)):
            return os.path.join(ws, name)
    return os.path.join(ws, ".llm_harness")


def main():
    if not tty_answer.AVAILABLE:
        print("SKIP borrow: its questions are answered at a pseudo-terminal, which this system lacks (the Rust test suite_ports_sessions::borrow_suite has these checks)")
        sys.exit(0)
    ws = tempfile.mkdtemp(prefix="harness-borrow-")
    for n, t in (("a.txt", "line one of alpha"), ("b.txt", "line one of bravo"), ("c.txt", "line one of charlie")):
        with open(os.path.join(ws, n), "w", newline="\n") as f:
            f.write(t + "\n")
    run(ws, "owner", "@SCOPE owner aim | a.txt, b.txt")
    run(ws, "relief", "@SCOPE relief aim | c.txt")
    run(ws, "third", "@LIST_DIR /")

    def reg():
        try:
            with open(os.path.join(memory(ws), "sessions.json"), encoding="utf-8") as f:
                return json.load(f)
        except (OSError, ValueError):
            return {}

    def paths(n):
        return ((reg().get(n) or {}).get("scope") or {}).get("paths", [])

    def text():
        return open(os.path.join(ws, "a.txt")).read()

    def loan_scripts(holder, files):
        """The scripts a session ran that changed any of these files, from the history journal, which keeps each script's own session as its author."""
        out = []
        for hp in sorted(glob.glob(os.path.join(memory(ws), "history", "*.json"))):
            try:
                with open(hp, encoding="utf-8") as f:
                    e = json.load(f)
            except (OSError, ValueError):
                continue
            if isinstance(e, dict) and e.get("session") == holder and any(r.lstrip("/") == p or r.lstrip("/").startswith(p + "/") for r in e.get("files", {}) for p in files):
                out.append(os.path.basename(hp))
        return out

    out = run(ws, "relief", "@BORROW owner")
    check("with no terminal nothing is lent", "NOT DONE" in out and "a.txt" in paths("owner"), out)
    out, done = term(ws, "relief", ["@BORROW owner"], [("asks to borrow", "")])
    r = reg()
    check("Enter lends the owner's work: relief holds it beside its own file, and the owner is marked LENT", done and set(paths("relief")) >= {"a.txt", "b.txt", "c.txt"} and not paths("owner") and ((r.get("owner") or {}).get("lent") or {}).get("to") == "relief" and out.count("asks to borrow") == 1, (out, r))
    out = replace(ws, "owner", "owner was here")
    check("the owner sees LENT and cannot change the lent file", "=== LENT" in out and "owner was here" not in text(), out)
    out = replace(ws, "relief", "relief was here")
    num_a = number(out)
    check("the borrower changes it and stays the author in the history", "relief was here" in text() and loan_scripts("relief", ["a.txt"]), out)
    out, done = term(ws, "third", ["@BORROW owner"], [("asks to take over the loan", "")])
    r = reg()
    check("a second borrower takes over the loan: the owner stays the owner, relief keeps only its own file", done and out.count("asks to take over the loan") == 1 and "a.txt" in paths("third") and paths("relief") == ["c.txt"] and ((r.get("owner") or {}).get("lent") or {}).get("to") == "third" and "relief" in r["owner"]["lent"].get("holders", []), (out, r))
    out = run(ws, "relief", "@LIST_DIR /")
    check("the earlier holder is told the loan moved", "moved the loan" in out, out)
    out = run(ws, "third", "@RETURN owner | finished part one")
    r = reg()
    check("@RETURN puts the files straight back into the owner's scope", set(paths("owner")) >= {"a.txt", "b.txt"} and not r["owner"].get("lent") and not r["third"].get("borrowed"), (out, r))
    out = run(ws, "owner", "@LIST_DIR /")
    check("the owner hears the result", "finished part one" in out, out)
    setup(ws, "relief", ["@BORROW owner"], [("asks to borrow", "")])
    out1, done1 = term(ws, "owner", ["@RECLAIM"], [("asks for its work back", "n")])
    still = (reg()["owner"].get("lent") or {}).get("to")
    out2, done2 = term(ws, "owner", ["@RECLAIM"], [("asks for its work back", "")])
    check("@RECLAIM: n only asks, Enter takes the work back at once", done1 and done2 and out1.count("asks for its work back") == 1 and out2.count("asks for its work back") == 1 and still == "relief" and set(paths("owner")) >= {"a.txt", "b.txt"} and not reg()["owner"].get("lent") and paths("relief") == ["c.txt"], (out1, out2, reg()))
    before = reg()
    side_b = run(ws, "relief", "@SIDE", "@BORROW owner")
    side_r = run(ws, "owner", "@SIDE", "@RECLAIM")
    check("a script with @BORROW or @RECLAIM is never allowed in @SIDE", "a @SIDE script may only read" in side_b and "a @SIDE script may only read" in side_r and paths("owner") == ((before.get("owner") or {}).get("scope") or {}).get("paths", []), (side_b, side_r))
    # Comment (decision): read_only() has no effect a run shows on its own, so this one check calls the function; it runs when the suite is given harness.py and is skipped, visibly, on the Rust engine, whose port (r3/opsexpand.rs) has its own unit test
    if os.path.basename(HARNESS) == "harness.py":
        spec = importlib.util.spec_from_file_location("harness_under_test", HARNESS)
        hh = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(hh)
        base = {"ops": [], "notes": [], "goal": None, "git": [], "undo": None, "runs": [], "git_init": None, "scope": None, "scope_end": None, "session_end": None, "msgs": [], "brake_ack": None, "verdicts": [], "campaigns": []}
        check("a script with @BORROW or @RECLAIM is never read-only", hh.read_only(base) and not hh.read_only(dict(base, borrow="owner")) and not hh.read_only(dict(base, reclaim=True)))
    else:
        print("SKIP a script with @BORROW or @RECLAIM is never read-only: it calls harness.py's read_only(), which the engine's unit test in r3/opsexpand.rs covers")
    out = run(ws, "relief", "@TEXT_REPLACE /c.txt | expect 1 | edit c", "--- [OLD TEXT] ---", "line one of charlie", "+++ [NEW TEXT] +++", "charlie changed", "=== [END TEXT] ===")
    num_c = number(out)

    def undo(num, value):
        out, done = term(ws, "owner", ["@UNDO %s" % num], [("asks to undo", value)] if value is not None else [])
        return out, out.count("asks to undo"), done

    out, asked, done = undo(num_a, "n")
    check("the owner's undo of a borrower's script on returned work asks the user, and n leaves it", done and asked == 1 and "relief was here" in text() and "answered no" in out, out)
    out, asked, done = undo(num_a, "")
    check("Enter undoes the returned file", done and asked == 1 and "line one of alpha" in text() and "[RESTORED] /a.txt" in out, out)
    out, asked, done = undo(num_c, None)
    check("a borrower's script on its own file is still skipped, with no question", done and asked == 0 and "belongs to session relief" in out and "charlie changed" in open(os.path.join(ws, "c.txt")).read(), out)
    for n, t in (("x.txt", "x"), ("y.txt", "y")):
        with open(os.path.join(ws, n), "w", newline="\n") as f:
            f.write(t + "\n")

    def merge(src, dst):
        return subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--merge", src, dst], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=PLAIN_ENV).stdout.decode("utf-8", "replace")

    run(ws, "lender", "@SCOPE lender aim | x.txt")
    run(ws, "taker", "@LIST_DIR /")
    setup(ws, "taker", ["@BORROW lender"], [("asks to borrow", "")])
    out = merge("lender", "taker")
    r = reg()
    check("taking over the owner of borrowed work ends the loan: the files are simply the taker's", "lender" not in r and "x.txt" in paths("taker") and not r["taker"].get("borrowed"), (out, r.get("taker")))
    run(ws, "pown", "@SCOPE pown aim | y.txt")
    run(ws, "qhold", "@LIST_DIR /")
    run(ws, "rnew", "@LIST_DIR /")
    setup(ws, "qhold", ["@BORROW pown"], [("asks to borrow", "")])
    out = merge("qhold", "rnew")
    r = reg()
    check("merging a borrower moves its loan: the owner's LENT record names the new holder", ((r.get("pown") or {}).get("lent") or {}).get("to") == "rnew" and any(b.get("from") == "pown" for b in (r.get("rnew") or {}).get("borrowed", [])) and "y.txt" in paths("rnew"), (out, r.get("pown"), r.get("rnew")))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
