# /llm_harness/tests/session_split_test.py
"""Session-split test for llm_harness: @SPLIT sets up an UNCLAIMED session and hands it files the way @DELEGATE does, @NEW_SESSION sets one up with no files, both show as UNCLAIMED in the session list, the first chat that names one claims it and gets its brief and files, a split carries the new chat's first script, whose @HANDSHAKE prints the card and the rules while a plain claim does not, and a split whose files cannot move creates nothing; the first script and the handshake's card follow the shell of the machine running the harness, not a saved shell of another kind."""
import importlib.util, os, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def run(ws, session, *lines):
    COUNT[0] += 1
    text = "\n".join(["@SCRIPT [C: split %d]" % COUNT[0], "@WORKSPACE " + ws, "@SESSION %s | %s work" % (session, session)] + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== L1 CONTRACT")[0]


def main():
    ws = tempfile.mkdtemp(prefix="harness-split-")
    run(ws, "alpha", "@SCOPE alpha work | a.py, b.py", "@NEW_FILE /a.py", "x = 1", "@END_NEW_FILE", "@NEW_FILE /b.py", "y = 1", "@END_NEW_FILE")
    out = run(ws, "alpha", "@SPLIT beta | beta work | b.py | BRIEF-TEXT finish b.py")
    check("@SPLIT creates an unclaimed session and hands it the file", "[SESSION CREATED] beta (UNCLAIMED)" in out and "[DELEGATED] /b.py -> beta" in out, out)
    check("a split brief without decisions is flagged, with the message that adds them", "[BRIEF THIN] the brief names no decisions" in out and "@MESSAGE beta | Decisions:" in out, out)
    check("the split's own output does not announce it yet", "SPLIT OFF" not in out, out)
    run(ws, "zeta", "@NOTE_ADD own | Todo: ZETA-ONLY")
    out = run(ws, "alpha", "@NOTE_ADD own | Todo: ALPHA-TODO || the detail", "@SPLIT gamma | gamma work |  | GAMMA-BRIEF")
    line = next((l for l in out.split("\n") if "SPLIT OFF" in l), "")
    check("the next output of the session it was split from announces it", "beta was split from this session (UNCLAIMED" in line and "gamma" not in line and "@MESSAGE beta |" in line, out)
    check("with the notes the new session does not see", "Todo: ALPHA-TODO -> '@NOTE_PIN N" in line and " beta'" in line and "ZETA-ONLY" not in line, line)
    check("the split carries the new chat's first script, wrapped, with its session, workspace and @HANDSHAKE", "--- FIRST SCRIPT FOR THE NEW CHAT (session gamma) ---" in out and "IF YOU ARE THE CHAT THAT SENT THE @SPLIT" in out and "IF YOU ARE A NEW CHAT" in out and "\n@SESSION gamma | gamma work\n@WORKSPACE " in out and "\n@HANDSHAKE\n" in out and ("\nHARNESS_EOF\n" in out or "\n'@ | " in out), out)
    out = run(ws, "alpha", "@SESSIONS")
    check("both show as UNCLAIMED in the session list", out.count("UNCLAIMED, set up by alpha") >= 2 and "GAMMA-BRIEF" in out, out)
    check("each split is announced once", "SPLIT OFF (told once): gamma" in out and "SPLIT OFF (told once): beta" not in out, out)
    out = run(ws, "alpha", "@LIST_DIR /")
    check("and then no more", "SPLIT OFF" not in out, out)
    out = run(ws, "beta", "@LIST_DIR /")
    check("the first chat that names it claims it and gets the brief, the files and the inherited task", "=== CLAIMED: this chat now holds session beta" in out and "BRIEF-TEXT" in out and "INHERITED" in out and "b.py" in out, out)
    check("a claim without @HANDSHAKE prints no syntax card", "=== SYNTAX CARD" not in out, out)
    out = run(ws, "alpha", "@SESSIONS")
    check("once claimed, beta is no longer unclaimed and gamma still is", "beta: UNCLAIMED" not in out and "gamma: UNCLAIMED" in out, out)
    out = run(ws, "alpha", "@SPLIT delta | delta work | c.py | x", "@SESSIONS")
    check("a split whose files cannot move creates nothing", "[SPLIT REFUSED]" in out and "delta:" not in out, out)
    hs = subprocess.run([sys.executable, HARNESS, "--workspace", ws], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120).stdout.decode("utf-8", "replace")
    check("the handshake lists the unclaimed session for a new chat", "=== UNCLAIMED SESSIONS" in hs and "gamma: gamma work" in hs and "GAMMA-BRIEF" in hs, hs[:1500])
    out = run(ws, "gamma", "@HANDSHAKE")
    check("the split's first script claims the session and prints the card and the rules", "=== CLAIMED: this chat now holds session gamma" in out and "GAMMA-BRIEF" in out and "=== SYNTAX CARD" in out and "=== WORKFLOW AND RULES" in out, out[:3000])
    try:
        spec = importlib.util.spec_from_file_location("harness_under_test", HARNESS)
        hh = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(hh)
    except (ImportError, FileNotFoundError):
        print("SKIP session split in-process checks (the Rust test suite_ports_sessions::session_split_suite has these checks)")
        hh = None
    if hh is not None:
        hh.enter_workspace(ws)
        hh.merge_sessions("alpha", "beta")
        out = run(ws, "alpha", "@LIST_DIR /")
        check("a chat that comes back after its session was merged away is told where its work went", "=== MERGED: session alpha was taken over by beta" in out, out)
        real = os.name
        try:
            os.name = "posix"
            linux = (hh.machine_shell("powershell"), hh.machine_shell("zsh"), hh.machine_shell(""))
            os.name = "nt"
            windows = (hh.machine_shell("bash"), hh.machine_shell("cmd"), hh.machine_shell(""))
        finally:
            os.name = real
        check("a saved shell counts only on a machine of its kind: a bash project opened from Windows gets PowerShell, and the reverse gets bash", linux == ("bash", "zsh", "bash") and windows == ("powershell", "cmd", "powershell"), str((linux, windows)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
