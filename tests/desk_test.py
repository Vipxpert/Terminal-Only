# /llm_harness.swarm-readme-intro-desk-suites/tests/desk_test.py
"""Desk test: an untrusted auto-shell script that changes files or git goes to the chat's desk tab (Windows) instead of a hand-over; which scripts go there, the @WORKSPACE line the desk adds, the coloured preview placed against the file as it is now (line number, the lines around it, a warning when OLD is gone, new files, @RUN marked as running outside any sandbox, a push), that the preview leaves no line of the script out, the coloured output with a plain record, the queue, the user's y running the script as a paste runs and n cancelling, both reported to the chat, and desk_send's fallback when no tab opens. The tab and the key itself need Windows and a console. Runs the given harness."""
import contextlib, importlib.util, io, json, os, re, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []
ANSI = re.compile(r"\x1b\[[0-9;]*m")


def check(name, ok, out=""):
    """Record one check: PASS or FAIL with its name, and the end of its output when it failed."""
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def main():
    home = tempfile.mkdtemp(prefix="desk-home-")
    os.environ["LLM_HARNESS_HOME"] = home
    os.environ["LLM_HARNESS_NO_PROMPT"] = "1"
    for k in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "CODEX_SESSION_ID", "CODEX_THREAD_ID", "LLM_HARNESS_COLOR"):
        os.environ.pop(k, None)
    ws = os.path.realpath(tempfile.mkdtemp(prefix="desk-ws-"))
    a = os.path.join(ws, "a.txt")
    with open(a, "w") as f:
        f.write("one\ntwo\nthree\nfour\n")
    try:
        spec = importlib.util.spec_from_file_location("harness_under_test", HARNESS)
        hh = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(hh)
    except (ImportError, FileNotFoundError):
        print("SKIP desk in-process checks (the Rust test suite_ports_desk::desk_core has these checks)")
        ops_env = dict(os.environ, CLAUDE_CODE_SESSION_ID="desk-test-host", LLM_HARNESS_DESK_TEST_TAB="1", LLM_HARNESS_DESK_WAIT="0.3")
        ops = subprocess.run([sys.executable, HARNESS], input=("@SESSION alpha | desk test\n@WORKSPACE %s\n@TAKEOVER beta\n" % ws).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=ops_env, cwd=ws).stdout.decode("utf-8", "replace")
        check("a session operation goes to the desk instead of a paste script", "[DESK]" in ops and "[REFUSED] session operation" not in ops, ops[-1500:])
        ops_env["LLM_HARNESS_DESK"] = "0"
        ops = subprocess.run([sys.executable, HARNESS], input=("@SESSION alpha | desk test 2\n@WORKSPACE %s\n@TAKEOVER beta\n" % ws).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=ops_env, cwd=ws).stdout.decode("utf-8", "replace")
        check("with the desk off, a session operation is refused as before", "[REFUSED] session operation @TAKEOVER" in ops and "[DESK]" not in ops, ops[-1500:])
        ops_env["LLM_HARNESS_DESK"] = "1"
        shown = subprocess.run([sys.executable, HARNESS], input=("@SESSION alpha | desk show\n@WORKSPACE %s\n@DESK\n@PROBE /a.txt | Lines | all\n" % ws).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=ops_env, cwd=ws).stdout.decode("utf-8", "replace")
        check("@DESK sends a script the chat could run itself to the desk, to show it first", "[DESK] you asked to see this script first (@DESK)" in shown and "On-Disk Lines" not in shown, shown[-1500:])
        ops_env["LLM_HARNESS_DESK"] = "0"
        shown = subprocess.run([sys.executable, HARNESS], input=("@SESSION alpha | desk show 2\n@WORKSPACE %s\n@DESK\n@PROBE /a.txt | Lines | all\n" % ws).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=ops_env, cwd=ws).stdout.decode("utf-8", "replace")
        check("with no desk, a @DESK script is refused whole rather than run unseen", "[REFUSED] @DESK" in shown and "On-Disk Lines" not in shown, shown[-1500:])
        print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
        sys.exit(0 if all(RESULTS) else 1)
    os.chdir(ws)
    hh.enter_workspace(ws)
    os.chdir(ws)

    check("a script that changes a file goes to the desk", hh.desk_wanted(hh.parse_payload("@SESSION a | x\n@TEXT_REPLACE /a.txt\n=== OLD ===\ntwo\n=== NEW ===\nTWO\n=== END ===\n")))
    check("a commit goes to the desk", hh.desk_wanted(hh.parse_payload("@SESSION a | x\n@GIT_COMMIT m\n/a.txt\n@END_GIT_COMMIT\n")))
    check("reads and @GIT_STATUS do not", not hh.desk_wanted(hh.parse_payload("@SESSION a | x\n@GIT_STATUS\n@PROBE /a.txt | Lines | all\n")))
    s = hh.desk_script("@SESSION a | x\n@PROBE /a.txt | Lines | all", ws)
    check("the desk's text carries @WORKSPACE as its second line, and a script with one keeps it", s.split("\n")[1] == "@WORKSPACE " + ws and hh.desk_script("@SESSION a\n@WORKSPACE /x\n", ws) == "@SESSION a\n@WORKSPACE /x\n", s)

    script = "\n".join(["@SESSION a | x", "@FILE /a.txt", "@HUNK TOP | t", "=== OLD ===", "two", "three", "=== NEW ===", "TWO", "THREE", "=== END ===",
                        "@TEXT_REPLACE /a.txt", "=== OLD ===", "gone line", "=== NEW ===", "x", "=== END ===",
                        "@NEW_FILE /b.txt", "brand new", "@END_NEW_FILE", "@RUN_BLOCK", "del /q C:\\temp\\x", "@END_RUN_BLOCK", "@GIT_PUSH"])
    v = hh.desk_preview(script, ws)
    p = [ANSI.sub("", l) for l in v]
    joined = "\n".join(p)
    check("a hunk is placed against the file like an editor's diff: the real line numbers, the lines around it, OLD rows on red and NEW rows on green", "  at line 2 of /a.txt" in p and "    1   one" in p and "    2 - two" in p and "    3 - three" in p and "    2 + TWO" in p and "    4   four" in p and any("48;5;52m" in l and "two" in l for l in v) and any("48;5;22m" in l and "TWO" in l for l in v), joined)
    rows = [ANSI.sub("", r) for r in hh.desk_hunk_view("/a.txt", ["one", "two"], ["one", "# hi", "two"], "=== NEW ===", ["one", "two", "three", "four", ""], False)]
    check("lines a hunk keeps show as plain context, as in an editor's diff, and only the inserted line as added", "    1   one" in rows and "    2 + # hi" in rows and "    2   two" in rows and not any(r.startswith("    1 -") for r in rows), rows)
    try:
        import pygments
        pc = hh.code_lines(['x = """first', 'second line"""', "y = 1"], "/m.py")
        check("with Pygments installed, a string that spans lines is coloured on each of them, and the text is unchanged", hh.CODE_COLORS["str"] in pc[1] and [ANSI.sub("", l) for l in pc] == ['x = """first', 'second line"""', "y = 1"], pc)
    except ImportError:
        print("SKIP Pygments is not installed here, so only the built-in colouring is tested")
    c = hh.code_paint("def f(x): return 'a' + 1  # hi", "py")
    check("code is coloured as an editor colours it: keywords, function names, strings, numbers and comments, with the text itself unchanged", hh.CODE_COLORS["kw"] + "mdef" in c and hh.CODE_COLORS["fn"] + "mf" in c and hh.CODE_COLORS["str"] + "m'a'" in c and hh.CODE_COLORS["num"] + "m1" in c and hh.CODE_COLORS["com"] + "m# hi" in c and ANSI.sub("", c) == "def f(x): return 'a' + 1  # hi" and hh.code_lang("/x.ts") == "c" and hh.code_paint("plain", hh.code_lang("/x.md")) == "plain", repr(c))
    check("an OLD the file no longer has is flagged", "OLD is not found in /a.txt" in joined, joined)
    check("a new file shows in green as new", "<- new file" in joined and "    1 + brand new" in p, joined)
    check("@RUN commands are marked as running on this computer outside any sandbox, and a push as publishing", "RUNS ON THIS COMPUTER AS YOU" in joined and "  del /q C:\\temp\\x" in p and "publishes" in joined, joined)
    check("the preview leaves no line of the script out", all(l.strip() in joined for l in script.split("\n") if l.strip() and not l.startswith("===")), joined)

    os.environ["LLM_HARNESS_COLOR"] = "1"
    buf = io.StringIO()
    t = hh.OutputTee(buf)
    t.write("  [REFUSED] no\n  [OK] yes\npart")
    t.flush()
    del os.environ["LLM_HARNESS_COLOR"]
    check("in the desk tab the output is coloured line by line, while the record a chat reads stays plain", "\x1b[1;31m  [REFUSED] no" in buf.getvalue() and "\x1b[32m  [OK] yes" in buf.getvalue() and t.text() == "  [REFUSED] no\n  [OK] yes\npart" and hh.paint_line("plain") == "plain", repr(buf.getvalue()))

    ok_script = "\n".join(["@SESSION alpha | desk test", "@SCOPE desk test | a.txt", "@TEXT_REPLACE /a.txt", "=== OLD ===", "two", "=== NEW ===", "TWO", "=== END ===", ""])
    item = hh.desk_queue("alpha", ok_script, ws)
    check("a queued script waits in its own chat's desk only", [i["id"] for i in hh.desk_pending("alpha")] == [item["id"]] and hh.desk_pending("beta") == [])
    hh.ask_key = lambda *a, **k: "n"
    with contextlib.redirect_stdout(io.StringIO()):
        st = hh.desk_handle(item, stdout=subprocess.DEVNULL)
    runs = (json.load(open(hh.user_runs_path())) or {}).get(os.path.normcase(os.path.realpath(ws))) or []
    check("n cancels: nothing ran, the queue is empty, and the chat is told", st == "cancelled" and open(a).read() == "one\ntwo\nthree\nfour\n" and hh.desk_pending("alpha") == [] and (hh.desk_wait(item, 0.1) or {}).get("state") == "cancelled" and runs and "CANCELLED" in runs[-1]["what"], runs)
    item2 = hh.desk_queue("alpha", ok_script, ws)
    hh.ask_key = lambda *a, **k: "y"
    with contextlib.redirect_stdout(io.StringIO()):
        st2 = hh.desk_handle(item2, stdout=subprocess.DEVNULL)
    runs = (json.load(open(hh.user_runs_path())) or {}).get(os.path.normcase(os.path.realpath(ws))) or []
    check("y runs it as a pasted script runs: the file changes, the exit code is kept, and its output is recorded for the chat", st2 == "ran" and "TWO" in open(a).read() and (hh.desk_wait(item2, 0.1) or {}).get("exit") == 0 and any("approved with y" in r.get("what", "") for r in runs), (st2, open(a).read(), runs))

    check("the desk exists only on Windows; outside it the old hand-over text stays", hh.desk_available() == (os.name == "nt"), (os.name, hh.desk_available()))
    P = hh.parse_payload(ok_script)
    hh.desk_available = lambda: True
    hh.desk_open = lambda s, w: "wt"
    os.environ["LLM_HARNESS_DESK_WAIT"] = "0.5"
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf):
        sent = hh.desk_send(P, ok_script)
    check("desk_send queues the script, tells the chat, and says the answer comes later when the user has not answered", sent and "[DESK]" in buf.getvalue() and "has not answered yet" in buf.getvalue() and len(hh.desk_pending("alpha")) == 1, buf.getvalue())
    hh.CURRENT_SESSION = "alpha"
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf):
        sent_run = hh.desk_send_run("npm test")
    check("a command off the allowlist goes to the desk on its own, as a script with just that command", sent_run and "[DESK]" in buf.getvalue() and any("@RUN_BLOCK\nnpm test\n@END_RUN_BLOCK" in i["script"] for i in hh.desk_pending("alpha")), buf.getvalue())
    for i in hh.desk_pending("alpha"):
        if "npm test" in i["script"]:
            os.remove(hh.desk_item_path(i))
    ops_env = dict(os.environ, CLAUDE_CODE_SESSION_ID="desk-test-host", LLM_HARNESS_DESK_TEST_TAB="1", LLM_HARNESS_DESK_WAIT="0.3")
    ops = subprocess.run([sys.executable, HARNESS], input=("@SESSION alpha | desk test\n@WORKSPACE %s\n@TAKEOVER beta\n" % ws).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=ops_env, cwd=ws).stdout.decode("utf-8", "replace")
    queued_ops = [i for i in hh.desk_pending("alpha") if "@TAKEOVER beta" in i["script"]]
    check("a session operation goes to the desk instead of a paste script", "[DESK]" in ops and "[REFUSED] session operation" not in ops and queued_ops, ops[-1500:])
    for i in queued_ops:
        os.remove(hh.desk_item_path(i))
    ops_env["LLM_HARNESS_DESK"] = "0"
    ops = subprocess.run([sys.executable, HARNESS], input=("@SESSION alpha | desk test 2\n@WORKSPACE %s\n@TAKEOVER beta\n" % ws).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=ops_env, cwd=ws).stdout.decode("utf-8", "replace")
    check("with the desk off, a session operation is refused as before", "[REFUSED] session operation @TAKEOVER" in ops and "[DESK]" not in ops, ops[-1500:])
    ops_env["LLM_HARNESS_DESK"] = "1"
    shown = subprocess.run([sys.executable, HARNESS], input=("@SESSION alpha | desk show\n@WORKSPACE %s\n@DESK\n@PROBE /a.txt | Lines | all\n" % ws).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=ops_env, cwd=ws).stdout.decode("utf-8", "replace")
    check("@DESK sends a script the chat could run itself to the desk, to show it first", "[DESK] you asked to see this script first (@DESK)" in shown and "On-Disk Lines" not in shown and any("@DESK" in i["script"] for i in hh.desk_pending("alpha")), shown[-1500:])
    for i in hh.desk_pending("alpha"):
        if "@DESK" in i["script"]:
            os.remove(hh.desk_item_path(i))
    ops_env["LLM_HARNESS_DESK"] = "0"
    shown = subprocess.run([sys.executable, HARNESS], input=("@SESSION alpha | desk show 2\n@WORKSPACE %s\n@DESK\n@PROBE /a.txt | Lines | all\n" % ws).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=ops_env, cwd=ws).stdout.decode("utf-8", "replace")
    check("with no desk, a @DESK script is refused whole rather than run unseen", "[REFUSED] @DESK" in shown and "On-Disk Lines" not in shown, shown[-1500:])
    Pc = hh.parse_payload("@SESSION alpha | desk cmd\n@DESK --rules\n")
    check("'@DESK <options>' is a harness command for the desk, not a whole-script @DESK", Pc.get("desk_cmds") == ["--rules"] and not Pc.get("desk"), Pc.get("desk_cmds"))
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf):
        bad1 = hh.desk_send_cmd(Pc, "--workspace /x --rules")
        bad2 = hh.desk_send_cmd(Pc, "del /q x")
    check("only the harness's own options go to the desk, never --workspace or another program", not bad1 and not bad2 and buf.getvalue().count("[REFUSED] @DESK") == 2, buf.getvalue())
    check("a command that widens what the chat may do is marked in red, a review is not", hh.desk_widens(["--trust", "alpha"]) and hh.desk_widens(["--agent-allow", "npm"]) and not hh.desk_widens(["--trust", "review"]) and "widens" in "".join(hh.desk_cmd_rows({"ws": ws, "argv": ["--trust", "alpha"]})))
    with contextlib.redirect_stdout(io.StringIO()):
        sent_cmd = hh.desk_send_cmd(Pc, "--rules")
    citem = [i for i in hh.desk_pending("alpha") if i.get("argv") == ["--rules"]]
    hh.ask_key = lambda *a, **k: "y"
    with contextlib.redirect_stdout(io.StringIO()):
        cst = hh.desk_handle(citem[0], stdout=subprocess.DEVNULL) if citem else None
    runs = (json.load(open(hh.user_runs_path())) or {}).get(os.path.normcase(os.path.realpath(ws))) or []
    check("y runs the harness command in the desk as the user, and the chat gets its output", sent_cmd and cst == "ran" and (hh.desk_wait(citem[0], 0.1) or {}).get("exit") == 0 and any(r.get("session") == "alpha" and "approved with y" in r.get("what", "") and r.get("what", "").endswith("desk tab") for r in runs[-2:]), (sent_cmd, cst, runs[-2:]))
    hh.desk_open = lambda s, w: None
    with contextlib.redirect_stdout(io.StringIO()):
        sent2 = hh.desk_send(P, ok_script)
    check("when no tab opens, desk_send leaves nothing queued and the old hand-over text is used", not sent2 and len(hh.desk_pending("alpha")) == 1)
    with open(a, "w") as f:
        f.write("one\ntwo\nthree\nfour\n")
    key = os.path.normcase(os.path.realpath(ws))
    data = json.load(open(hh.user_runs_path()))
    data[key].append({"at": __import__("time").time(), "what": "beta's own desk run", "lines": ["x"], "seen": [], "session": "beta"})
    json.dump(data, open(hh.user_runs_path(), "w"))
    env = dict(os.environ, CLAUDE_CODE_SESSION_ID="desk-test-host", LLM_HARNESS_DESK_TEST_TAB="1", LLM_HARNESS_DESK_WAIT="40")
    env.pop("LLM_HARNESS_DESK_SESSION", None)
    agent_script = ok_script.replace("@SESSION alpha | desk test", "@SESSION alpha | desk test\n@WORKSPACE " + ws).replace("two\n=== NEW ===\nTWO", "three\n=== NEW ===\nTHREE")
    before = set(i["id"] for i in hh.desk_pending("alpha"))
    t0 = __import__("time").time()
    agent = subprocess.Popen([sys.executable, HARNESS], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=env, cwd=ws)
    agent.stdin.write(agent_script.encode("utf-8"))
    agent.stdin.close()
    queued = []
    while not queued and __import__("time").time() - t0 < 20:
        queued = [i for i in hh.desk_pending("alpha") if i["id"] not in before]
        __import__("time").sleep(0.2)
    t_q = __import__("time").time() - t0
    with contextlib.redirect_stdout(io.StringIO()):
        st3 = hh.desk_handle(queued[-1], stdout=subprocess.DEVNULL) if queued else None
    t_h = __import__("time").time() - t0
    out = agent.stdout.read().decode("utf-8", "replace")
    agent.wait()
    took = __import__("time").time() - t0
    check("an untrusted auto-shell run sends its edit to the desk and waits; the user's y there runs it at once (nothing holds the run back), and the waiting run reports it", st3 == "ran" and took < 30 and "[DESK] the user ran it with y" in out and "THREE" in open(a).read(), "%s | queued at %.1fs, handled at %.1fs, done at %.1fs, %s" % (out[:300], t_q, t_h, took, st3))
    check("its footer shows the run's whole output to this chat (the scorecard included) and not another chat's desk run", "approved with y in its desk tab" in out and "  |   [OK" in out and "beta's own desk run" not in out, out[-2500:])
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
