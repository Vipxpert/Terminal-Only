# /llm_harness/tests/desk_test.py
"""Desk test: an untrusted auto-shell script that changes files or git goes to the chat's desk tab instead of a hand-over; which scripts go there, the @WORKSPACE line a script the desk builds carries, the coloured preview placed against the file as it is now (line number, the lines around it, a warning when OLD is gone, new files, @RUN marked as running outside any sandbox, a push), that the preview leaves no line of the script out, the coloured output with a plain record, the queue, the user's y running the script as a paste runs and n cancelling, both reported to the chat, the guard that takes no key pressed as a script shows, and a waiting run that the user's y finishes. Every check runs the program: chat runs go in on stdin as an auto-shell host sends them, and the desk tab itself (--desk <session>) is read and answered at a pseudo-terminal, where it skips visibly when there is none (Windows); only the fallback when no tab opens and the Pygments colouring call harness.py's own functions."""
import importlib.util, os, re, subprocess, sys, tempfile, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tty_answer as T

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []
# Comment (constraint): the desk takes an answer key only 1.5s after a script shows and 0.8s after another key (DESK_ARM_S, DESK_BURST_S, both programs); the suite waits longer, as a person does, so the guard is tested as it stands
ARM = 2.2
RED, GREEN = "48;5;52m", "48;5;22m"
TAB_CHECKS = [
    "a queued script waits in its own chat's desk only",
    "a y pressed as the script shows is not taken as an answer",
    "n cancels: nothing ran, the queue is empty, and the chat is told",
    "y runs it as a pasted script runs: the file changes, and its output is recorded for the chat",
    "in the desk tab the output is coloured line by line, while the record a chat reads stays plain",
    "a hunk is placed against the file like an editor's diff: the real line numbers, the lines around it, OLD rows on red and NEW rows on green",
    "lines a hunk keeps show as plain context, as in an editor's diff, and only the inserted line as added",
    "code is coloured as an editor colours it: keywords, function names, strings, numbers and comments, each its own colour, with the text itself unchanged",
    "an OLD the file no longer has is flagged",
    "a new file shows in green as new",
    "@RUN commands are marked as running on this computer outside any sandbox, and a push as publishing",
    "the preview leaves no line of the script out",
    "a command off the allowlist goes to the desk on its own, as a script with just that command, @WORKSPACE as its second line",
    "y runs the harness command in the desk as the user, and the chat gets its output",
    "a command that widens what the chat may do is marked in red, a review is not",
    "an untrusted auto-shell run sends its edit to the desk and waits; the user's y there runs it at once, and the waiting run reports it",
    "its footer shows the run's whole output to this chat (the scorecard included) and not another chat's desk run",
]


def check(name, ok, out=""):
    """Record one check: PASS or FAIL with its name, and the end of its output when it failed."""
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def main():
    home = tempfile.mkdtemp(prefix="desk-home-")
    # Comment: LLM_HARNESS_ROLE stands in for a recorded role, which the role gate asks of every session that changes something (PM-292); role_gate_test checks the gate itself
    base = dict({k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE", "CODEX_")) or k in ("LLM_HARNESS_SELF", "LLM_HARNESS_BIN")}, LLM_HARNESS_ROLE="developer")
    base.update(LLM_HARNESS_HOME=home, LLM_HARNESS_DESK_TEST_TAB="1", LLM_HARNESS_DESK_WAIT="0.3")
    chat_env = dict(base, CLAUDE_CODE_SESSION_ID="desk-test-host", LLM_HARNESS_NO_PROMPT="1")

    def project(tag):
        ws = os.path.realpath(tempfile.mkdtemp(prefix="desk-%s-" % tag))
        with open(os.path.join(ws, "a.txt"), "w", newline="\n") as f:
            f.write("one\ntwo\nthree\nfour\n")
        return ws

    def chat(ws, session, lines, **extra):
        """One auto-shell run, as the host sends it; the output before the standing rules."""
        text = "@SESSION %s | desk test\n@WORKSPACE %s\n%s\n" % (session, ws, "\n".join(lines))
        p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=dict(chat_env, **extra), cwd=ws, timeout=180)
        return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== L1 CONTRACT")[0]

    edit = ["@SCOPE desk test | a.txt", "@TEXT_REPLACE /a.txt", "=== OLD ===", "two", "=== NEW ===", "TWO", "=== END ==="]

    # the runs themselves, on every system; their scripts wait in a project of their own, so the tab checks below start from an empty desk
    rws = project("runs")
    out = chat(rws, "alpha", edit)
    check("a script that changes a file goes to the desk, and nothing changes before the user answers", "[DESK]" in out and open(os.path.join(rws, "a.txt")).read() == "one\ntwo\nthree\nfour\n", out)
    check("the chat is told the answer comes later when the user has not answered", "has not answered yet" in out, out)
    gws = project("git")
    for args in (["init", "-q"], ["-c", "user.email=t@t", "-c", "user.name=t", "add", "a.txt"], ["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-qm", "start"]):
        subprocess.run(["git"] + args, cwd=gws, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    # Comment (constraint): a git project with no solo or collaboration choice refuses every edit and git change; the choice is kept per project on this machine, and --work-mode is how both programs take it at the terminal
    subprocess.run([sys.executable, HARNESS, "--workspace", gws, "--work-mode", "solo"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=base, timeout=120)
    with open(os.path.join(gws, "a.txt"), "a") as f:
        f.write("five\n")
    out = chat(gws, "alpha", ["@SCOPE desk test | a.txt", "@GIT_COMMIT test: five", "/a.txt", "@END_GIT_COMMIT"])
    check("a commit goes to the desk", "went to the tab" in out, out)
    out = chat(gws, "alpha", ["@GIT_STATUS", "@PROBE /a.txt | Lines | all"])
    # Comment: a read run may still say it opened the desk tab (which opens on each run while closed); what matters is that the script ran and did not go to the tab
    check("reads and @GIT_STATUS do not", "went to the tab" not in out and "On-Disk Lines" in out, out)
    ops = chat(rws, "alpha", ["@TAKEOVER beta"])
    check("a session operation goes to the desk instead of a paste script", "[DESK]" in ops and "[REFUSED] session operation" not in ops, ops)
    ops = chat(rws, "alpha", ["@TAKEOVER beta"], LLM_HARNESS_DESK="0")
    check("with the desk off, a session operation is refused as before", "[REFUSED] session operation @TAKEOVER" in ops and "[DESK]" not in ops, ops)
    shown = chat(rws, "alpha", ["@DESK", "@DESK --recommend y | to look at it first", "@PROBE /a.txt | Lines | all"])
    check("@DESK sends a script the chat could run itself to the desk, to show it first", "[DESK] you asked to see this script first (@DESK)" in shown and "On-Disk Lines" not in shown, shown)
    shown = chat(rws, "alpha", ["@DESK", "@DESK --recommend y | to look at it first", "@PROBE /a.txt | Lines | all"], LLM_HARNESS_DESK="0")
    check("with no desk, a @DESK script is refused whole rather than run unseen", "[REFUSED] @DESK" in shown and "On-Disk Lines" not in shown, shown)
    bad = chat(rws, "alpha", ["@DESK --workspace /x --rules", "@DESK --recommend y | x"]) + chat(rws, "alpha", ["@DESK del /q x", "@DESK --recommend y | x"])
    # Comment: each bad command's own refusal is named, since an engine without the recommend rule (2026-12-24) also refuses the y recommendation line as a malformed review key
    check("only the harness's own options go to the desk, never --workspace or another program", "[REFUSED] @DESK --workspace /x --rules:" in bad and "[REFUSED] @DESK del /q x:" in bad and "[DESK] the harness command" not in bad, bad)
    out = chat(rws, "alpha", ["@DESK --rules", "@DESK --recommend y | shows the rules"])
    check("'@DESK <options>' is a harness command for the desk, not a whole-script @DESK", "[DESK] the harness command '--rules'" in out and "you asked to see this script first" not in out, out)
    if os.name == "nt":
        print("SKIP the desk exists only on Windows; outside it the old hand-over text stays: on Windows this run would open a real desk window")
    else:
        out = chat(rws, "alpha", edit, LLM_HARNESS_DESK_TEST_TAB="")
        check("the desk exists only on Windows; outside it the old hand-over text stays", "[DESK]" not in out and open(os.path.join(rws, "a.txt")).read() == "one\ntwo\nthree\nfour\n", out)

    if T.AVAILABLE:
        desk_tab(project("tab"), base, chat, edit)
    else:
        for name in TAB_CHECKS:
            T.no_screen(name)
    in_process(rws)
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


def desk_tab(ws, base, chat, edit):
    """The desk tab as the user has it: one tab per chat, open while scripts come in, each answered with a key."""
    a = os.path.join(ws, "a.txt")

    def tab(session):
        s = T.Screen([sys.executable, HARNESS, "--workspace", ws, "--desk", session], base)
        # Comment (constraint): without Pygments installed the first tab of a harness home offers to install it (n declines, and the desk colours with its own rules); a later tab does not ask again, so the wait ends at whichever shows first
        if s.wait_for(("Install it now with pip", "waits for you", "nothing waits for your answer"), 15) == "Install it now with pip":
            s.press("n")
        return s

    def item(s, timeout=15):
        """Wait for a script to wait for the user, then let the arm delay pass; the text drawn for it."""
        ok = s.wait_for("waits for you", timeout)
        s.pump(ARM)
        return T.plain(s.since()) if ok else ""

    # Comment: the full-screen tab says how each request ended in its own row, and only a tab with no rows yet says that nothing is there
    ENDED = ("nothing waits for your answer", "you cancelled it", "you ran it with y")
    IDLE = ("nothing waits for your answer", "nothing here yet")

    def answer(s, key, done=ENDED, timeout=30):
        s.press(key)
        s.wait_for(done, timeout)
        s.pump(0.5)
        return s.since()

    def reset():
        with open(a, "w", newline="\n") as f:
            f.write("one\ntwo\nthree\nfour\n")

    def footer(session="alpha"):
        return chat(ws, session, ["@LIST_DIR /"])

    chat(ws, "alpha", edit)
    other = tab("beta")
    beta_view = T.plain(other.since()) if other.wait_for(IDLE, 10) else T.plain(other.since())
    other.close()
    s = tab("alpha")
    first = T.plain(s.since()) if s.wait_for("waits for you", 15) else ""
    check(TAB_CHECKS[0], "WAITS FOR YOU" in first and "WAITS FOR YOU" not in beta_view and any(t in beta_view for t in IDLE), (first[-500:], beta_view[-500:]))
    s.press("y")
    s.pump(1.0)
    check(TAB_CHECKS[1], open(a).read() == "one\ntwo\nthree\nfour\n" and not any(t in T.plain(s.since()) for t in ENDED), T.plain(s.since())[-600:])
    s.pump(ARM)
    answer(s, "n")
    f = footer()
    check(TAB_CHECKS[2], open(a).read() == "one\ntwo\nthree\nfour\n" and "CANCELLED in its desk tab" in f, f)
    chat(ws, "alpha", edit)
    item(s)
    raw = answer(s, "y")
    f = footer()
    # Comment (constraint): the tab prints the output a moment before it saves the record, and on a slow computer a chat that looks in between is rightly told RUNNING (2026-12-28), so the record is waited for
    until = time.time() + 20
    while "approved with y in its desk tab" not in f and time.time() < until:
        time.sleep(0.3)
        f = footer()
    check(TAB_CHECKS[3], "TWO" in open(a).read() and "approved with y in its desk tab" in f, (open(a).read(), f))
    ok_rows = [l for l in raw.split("\n") if "[OK" in l]
    check(TAB_CHECKS[4], ok_rows and all("\x1b[" in l for l in ok_rows) and "[OK" in f and "\x1b" not in f, (ok_rows[:3], f[-400:]))

    reset()
    big = ["@SCOPE desk test | a.txt, b.txt", "@FILE /a.txt", "@HUNK TOP | t", "=== OLD ===", "two", "three", "=== NEW ===", "TWO", "THREE", "=== END ===",
           "@TEXT_REPLACE /a.txt", "=== OLD ===", "gone line", "=== NEW ===", "x", "=== END ===",
           "@NEW_FILE /b.txt", "brand new", "@END_NEW_FILE", "@RUN_BLOCK", "del /q C:\\temp\\x", "@END_RUN_BLOCK", "@GIT_PUSH"]
    chat(ws, "alpha", big)
    view = item(s)
    raw = s.since()
    rows = view.split("\n")
    check(TAB_CHECKS[5], "  at line 2 of /a.txt" in rows and "    1   one" in rows and "    2 - two" in rows and "    3 - three" in rows and "    2 + TWO" in rows and "    4   four" in rows and any(RED in l and "two" in l for l in raw.split("\n")) and any(GREEN in l and "TWO" in l for l in raw.split("\n")), view[-1500:])
    check(TAB_CHECKS[8], "OLD is not found in /a.txt" in view, view[-1500:])
    check(TAB_CHECKS[9], "<- new file" in view and "    1 + brand new" in rows, view[-1500:])
    check(TAB_CHECKS[10], "RUNS ON THIS COMPUTER AS YOU" in view and "  del /q C:\\temp\\x" in rows and "publishes" in view, view[-1500:])
    check(TAB_CHECKS[11], all(l.strip() in view for l in big if l.strip() and not l.startswith("===")), view[-1500:])
    answer(s, "n")

    chat(ws, "alpha", ["@SCOPE desk test | a.txt", "@FILE /a.txt", "@HUNK TOP | t", "=== OLD ===", "one", "two", "=== NEW ===", "one", "# hi", "two", "=== END ==="])
    rows = item(s).split("\n")
    check(TAB_CHECKS[6], "    1   one" in rows and "    2 + # hi" in rows and "    2   two" in rows and not any(r.startswith("    1 -") for r in rows), rows[-30:])
    answer(s, "n")

    code = "def f(x): return 'a' + 1  # hi"
    chat(ws, "alpha", ["@SCOPE desk test | x.py, x.ts, x.md", "@NEW_FILE /x.py", code, "@END_NEW_FILE", "@NEW_FILE /x.ts", "return f(1);", "@END_NEW_FILE", "@NEW_FILE /x.md", "plain words", "@END_NEW_FILE"])
    item(s)
    raw = s.since().split("\n")
    py = next((l for l in raw if "return 'a'" in T.plain(l)), "")
    ts = next((l for l in raw if "return f(1);" in T.plain(l)), "")
    md = next((l for l in raw if "plain words" in T.plain(l)), "")

    def colour(line, token):
        """The colour code drawn right before token, or ''."""
        m = re.search(r"\x1b\[([0-9;]*)m" + re.escape(token), line)
        return m.group(1) if m else ""

    kinds = [colour(py, t) for t in ("def", "f", "'a'", "1", "# hi")]
    plain_md = re.sub(r"\x1b\[[0-9;]*m", "", md)
    # Comment: every new-file row is drawn on the green background; a file with no code colours (Markdown) has no text colour (38;5;...) on it
    check(TAB_CHECKS[7], all(kinds) and len(set(kinds)) == 5 and code in T.plain(py) and colour(ts, "return") == kinds[0] and "plain words" in plain_md and "\x1b[38;5;" not in md, (repr(py), repr(ts), repr(md), kinds, colour(ts, "return")))
    answer(s, "n")

    out = chat(ws, "alpha", ["@RUN npm test"])
    view = item(s)
    built = view[view.rfind("@SESSION alpha"):] if "@SESSION alpha" in view else ""
    lines = [l.strip() for l in built.split("\n") if l.strip()]
    check(TAB_CHECKS[12], "[DESK]" in out and len(lines) > 2 and lines[1] == "@WORKSPACE " + ws and "npm test" in lines, (out[-500:], lines[:8]))
    answer(s, "n")

    chat(ws, "alpha", ["@DESK --rules", "@DESK --recommend y | shows the rules"])
    item(s)
    answer(s, "y")
    f = footer()
    check(TAB_CHECKS[13], re.search(r"approved with y in its desk tab", f) is not None and "--rules" in f, f[-800:])
    marks = []
    for opts in ("--trust alpha", "--agent-allow npm", "--trust review"):
        # Comment: whatever a chat puts in the desk tab names its recommended key (the owner's rule, 2026-12-24); the review takes its own keys
        chat(ws, "alpha", ["@DESK " + opts, "@DESK --recommend %s | test" % ("k" if opts == "--trust review" else "y")])
        view = item(s)
        marks.append("widens" in view[view.rfind("WAITS FOR YOU"):] and opts in view)
        answer(s, "n")
    check(TAB_CHECKS[14], marks == [True, True, False], marks)

    other = tab("beta")
    chat(ws, "beta", ["@SCOPE beta test | c.txt", "@NEW_FILE /c.txt", "BETA-MARK", "@END_NEW_FILE"])
    item(other)
    answer(other, "y")
    other.close()
    reset()
    agent_script = "@SESSION alpha | desk test\n@WORKSPACE %s\n@SCOPE desk test | a.txt\n@TEXT_REPLACE /a.txt\n=== OLD ===\nthree\n=== NEW ===\nTHREE\n=== END ===\n" % ws
    t0 = time.time()
    agent = subprocess.Popen([sys.executable, HARNESS], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=dict(base, CLAUDE_CODE_SESSION_ID="desk-test-host", LLM_HARNESS_NO_PROMPT="1", LLM_HARNESS_DESK_WAIT="40"), cwd=ws)
    agent.stdin.write(agent_script.encode("utf-8"))
    agent.stdin.close()
    item(s, 20)
    tab_after = T.plain(answer(s, "y"))
    out = agent.stdout.read().decode("utf-8", "replace").replace("\r", "")
    agent.wait()
    took = time.time() - t0
    check(TAB_CHECKS[15], took < 40 and "[DESK] the user ran it with y" in out and "THREE" in open(a).read(), "%s | done at %.1fs | a.txt %r\ntab after y: %s" % (out[:400], took, open(a).read(), tab_after[-900:]))
    check(TAB_CHECKS[16], "approved with y in its desk tab" in out and "  |   [OK" in out and "BETA-MARK" not in out, out[-2500:])
    s.close()


def in_process(ws):
    """The two checks that call harness.py's own functions: what desk_send does when no tab opens, and the Pygments colouring."""
    names = ["when no tab opens, desk_send leaves nothing queued and the old hand-over text is used", "with Pygments installed, a string that spans lines is coloured on each of them, and the text is unchanged"]
    if os.path.basename(HARNESS) != "harness.py":
        for n in names:
            print("SKIP %s: it calls harness.py's own functions (desk_send with no tab, code_lines); the engine's are tested in suite_ports_desk" % n)
        return
    import contextlib, io
    os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="desk-home-")
    os.environ["LLM_HARNESS_NO_PROMPT"] = "1"
    spec = importlib.util.spec_from_file_location("harness_under_test", HARNESS)
    hh = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(hh)
    os.chdir(ws)
    hh.enter_workspace(ws)
    script = "@SESSION alpha | desk test\n@SCOPE desk test | a.txt\n@TEXT_REPLACE /a.txt\n=== OLD ===\ntwo\n=== NEW ===\nTWO\n=== END ===\n"
    hh.desk_available = lambda: True
    hh.desk_open = lambda s, w: None
    before = len(hh.desk_pending("alpha"))
    with contextlib.redirect_stdout(io.StringIO()):
        sent = hh.desk_send(hh.parse_payload(script), script)
    check(names[0], not sent and len(hh.desk_pending("alpha")) == before)
    try:
        import pygments  # noqa: F401
    except ImportError:
        print("SKIP %s: Pygments is not installed here" % names[1])
        return
    ansi = re.compile(r"\x1b\[[0-9;]*m")
    pc = hh.code_lines(['x = """first', 'second line"""', "y = 1"], "/m.py")
    check(names[1], hh.CODE_COLORS["str"] in pc[1] and [ansi.sub("", l) for l in pc] == ['x = """first', 'second line"""', "y = 1"], pc)


if __name__ == "__main__":
    main()
