# /llm_harness/tests/desk_channel_test.py
"""Desk channel test, against the real program: which requests of one chat's desk may take their answer side by side, which wait for another and name it, the s key through every waiting prompt, and the DESK TAB NOW line a chat reads (PM-342).
The channel logic itself has unit tests in rust/crates/harness-core/src/engine/r2/deskchannel.rs (only_what_touches_the_same_waits, at_most_three_run_at_once, a_chain_is_one_row_of_steps_and_unrelated_ones_are_rows_of_their_own, a_run_always_heads_its_own_row); this suite checks the same cases end to end, through a chat's runs and the desk tab."""
import glob, os, re, subprocess, sys, tempfile, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tty_answer as T

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []
# Comment (constraint): the desk takes an answer key only 1.5s after a script shows and 0.8s after another key (DESK_ARM_S, DESK_BURST_S); the suite waits longer, as desk_test does
ARM = 2.2


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


HOME = tempfile.mkdtemp(prefix="desk-channel-home-")
# Comment: LLM_HARNESS_ROLE stands in for a recorded role, which the role gate asks of every session that changes something (PM-292); role_gate_test checks the gate itself
BASE = dict({k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE", "CODEX_")) or k in ("LLM_HARNESS_SELF", "LLM_HARNESS_BIN")}, LLM_HARNESS_ROLE="developer")
# Comment: a git project refuses every edit until its work mode is chosen; the suite chooses it as the user would
BASE.update(LLM_HARNESS_HOME=HOME, LLM_HARNESS_DESK_TEST_TAB="1", LLM_HARNESS_DESK_WAIT="0.3", LLM_SKIP_DOCKER="1", LLM_HARNESS_WORK_MODE="solo")
CHAT_ENV = dict(BASE, CLAUDE_CODE_SESSION_ID="desk-channel-host", LLM_HARNESS_NO_PROMPT="1")


def project(tag):
    ws = os.path.realpath(tempfile.mkdtemp(prefix="desk-ch-%s-" % tag))
    with open(os.path.join(ws, "a.txt"), "w", newline="\n") as f:
        f.write("one\ntwo\nthree\nfour\n")
    return ws


def chat(ws, lines, session="alpha"):
    """One auto-shell run, as the host sends it, with its whole output: the DESK TAB NOW line comes in the footer, after the standing rules."""
    text = "@SESSION %s | desk channel test\n@WORKSPACE %s\n%s\n" % (session, ws, "\n".join(lines))
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=CHAT_ENV, cwd=ws, timeout=180)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def edit(old, new):
    return ["@SCOPE desk channel test | a.txt", "@TEXT_REPLACE /a.txt", "=== OLD ===", old, "=== NEW ===", new, "=== END ==="]


def queued_here(out):
    """The run's own [DESK] line, saying its script went to the desk; the standing rules name [DESK] too, so the word alone proves nothing."""
    return any(l.startswith("  [DESK] ") for l in out.split("\n"))


def tab_now(out):
    # Comment (constraint): the standing rules name DESK TAB NOW too, and they print before the line itself
    m = re.search(r"(?m)^=== DESK TAB NOW[^\n]*", out)
    return m.group(0) if m else ""


def text_of(ws, name):
    return open(os.path.join(ws, name)).read()


def items(line):
    """The requests a DESK TAB NOW line names; its header says 'WAITS FOR THE USER' too, so it is cut off first."""
    return [b.strip() for b in line.split("): ", 1)[1].rstrip(" =").split(" | ")] if "): " in line else []


def chat_in(cwd, ws, lines):
    """A run of the chat that works in cwd, sending a script for ws."""
    text = "@SESSION alpha | desk channel test\n@WORKSPACE %s\n%s\n" % (ws, "\n".join(lines))
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=CHAT_ENV, cwd=cwd, timeout=180)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def edit_of(name, old, new):
    return ["@SCOPE desk channel test | %s" % name, "@TEXT_REPLACE /%s" % name, "=== OLD ===", old, "=== NEW ===", new, "=== END ==="]


def put(path, body="one\ntwo\nthree\nfour\n"):
    with open(path, "w", newline="\n") as f:
        f.write(body)


# Comment (decision): cli-redesign (PM-510): one desk per chat for all checkouts of one repository (desk_dir lives in the folder .git shares), so the main folder and its worktree are the normal pair of folders side by side; plain subfolders opened as workspaces keep desks of their own
M = project("main")
for a in (["init", "-q", "-b", "main"], ["add", "a.txt"], ["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-qm", "base"]):
    subprocess.run(["git"] + a, cwd=M)
W = M + "-wt"
subprocess.run(["git", "worktree", "add", "-q", W, "-b", "side"], cwd=M)
put(os.path.join(M, "m.txt"))
put(os.path.join(W, "w.txt"))
out1 = chat_in(M, M, edit_of("m.txt", "two", "TWO-M"))
out2 = chat_in(M, W, edit_of("w.txt", "two", "TWO-W"))
check("a script that changes a file in the main folder and one in its worktree both go to the desk, and nothing changes yet", queued_here(out1) and queued_here(out2) and text_of(M, "m.txt") == text_of(W, "w.txt") == "one\ntwo\nthree\nfour\n", (out1[-600:], out2[-600:]))
now_line = tab_now(chat_in(M, M, ["@LIST_DIR /"]))
check("with a request in the tab and no listener, the line says no key wakes the chat and how to change that", "NO LISTENER" in now_line and "@WAIT_MSG inbox | desk" in now_line, now_line)
line = items(now_line)
check("one desk holds both, and the two touch nothing in common, so both wait for the user at once: neither is queued", len(line) == 2 and all(i.startswith("WAITS FOR THE USER") for i in line) and any("m.txt" in i for i in line) and any("w.txt" in i for i in line), line)
out3 = chat_in(M, M, edit_of("m.txt", "three", "THREE-M"))
line = items(tab_now(chat_in(M, W, ["@LIST_DIR /"])))
queued = [i for i in line if i.startswith("QUEUED ")]
check("a request in the same folder as an earlier one is queued behind it, and the line names what it waits for (read from the worktree too)", queued_here(out3) and len(line) == 3 and len(queued) == 1 and "behind" in queued[0] and "m.txt" in queued[0].split(" behind ")[1] and queued[0].endswith("answer that one first"), line)

if T.AVAILABLE:
    s = T.Screen([sys.executable, HARNESS, "--workspace", M, "--desk", "alpha"], BASE)
    if s.wait_for(("Install it now with pip", "waits for you"), 15) == "Install it now with pip":
        s.press("n")
        s.wait_for("waits for you", 15)
    s.pump(ARM)
    first = T.plain(s.since())
    rows = [l for l in first.split("\n") if re.search(r"WAITS FOR YOU|QUEUED", l)]
    check("the tab shows both folders' requests waiting and the third queued, with what it waits for", sum("WAITS FOR YOU" in r for r in rows) == 2 and sum("QUEUED behind" in r for r in rows) == 1, rows)
    pinned = []
    for _ in range(3):
        s.press("s")
        s.pump(1.5)
        got = [l for l in T.plain(s.since()).split("\n") if "waits for you: y runs it" in l or "no other prompt" in l]
        pinned.append(("w.txt" if "w.txt" in got[-1] else "m.txt" if "m.txt" in got[-1] else got[-1][:80]) if got else "")
    check("s goes through every waiting prompt and comes back, and never stops on the queued one", len(set(pinned[:2])) == 2 and pinned[2] == pinned[0], pinned)
    s.close()
else:
    T.no_screen("the tab shows both folders' requests waiting and the third queued, with what it waits for")
    T.no_screen("s goes through every waiting prompt and comes back, and never stops on the queued one")



def running_section():
    """Runs that stay open: pushes to a remote whose hook holds them until a gate file exists, one worktree each, so they touch nothing in common."""
    m = project("run")
    for a in (["init", "-q", "-b", "main"], ["add", "a.txt"], ["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-qm", "base"]):
        subprocess.run(["git"] + a, cwd=m)
    remote, gate = m + "-remote.git", m + "-gate"
    subprocess.run(["git", "init", "-q", "--bare", remote])
    hook = os.path.join(remote, "hooks", "pre-receive")
    put(hook, "#!/bin/sh\ncat >/dev/null\nwhile [ ! -f '%s' ]; do sleep 0.2; done\n" % gate)
    os.chmod(hook, 0o755)
    subprocess.run(["git", "remote", "add", "origin", remote], cwd=m)
    wts = []
    for i in range(1, 5):
        w = "%s-w%d" % (m, i)
        subprocess.run(["git", "worktree", "add", "-q", w, "-b", "b%d" % i], cwd=m)
        wts.append(w)
    put(os.path.join(wts[2], "w.txt"))
    for w in wts[:3]:
        chat_in(m, w, ["@GIT_PUSH"])
    chat_in(m, wts[2], edit_of("w.txt", "two", "TWO-W3"))
    chat_in(m, wts[3], ["@GIT_PUSH"])
    raw = [""]

    def line():
        raw[0] = chat_in(m, m, ["@LIST_DIR /"])
        return items(tab_now(raw[0]))

    s = T.Screen([sys.executable, HARNESS, "--workspace", m, "--desk", "alpha"], BASE)
    try:
        if s.wait_for(("Install it now with pip", "waits for you"), 15) == "Install it now with pip":
            s.press("n")
            s.wait_for("waits for you", 15)
        for _ in range(2):
            s.pump(ARM)
            s.press("y")
            s.pump(2.0)
        lives = sorted(glob.glob(os.path.join(m, ".git", "terminal-only", "desk", "*.live")))
        # Comment: SILENT_S is 300s; only the time is simulated, by moving one run's live file back past it, which is the very mtime desk_state_line reads
        if lives:
            os.utime(lives[0], (time.time() - 400, time.time() - 400))
        now = line()
        kinds = [("stuck" if "may be stuck" in i else "running") if i.startswith("RUNNING") else i.split(" ")[0] for i in now]
        check("the DESK TAB NOW line shows a silent run (it may be stuck), a running one, one waiting for the user and one queued behind it", sorted(kinds) == ["QUEUED", "WAITS", "WAITS", "running", "stuck"] and any(i.startswith("QUEUED") and "w.txt" in i and i.endswith("answer that one first") for i in now), (len(lives), now))
        s.pump(ARM)
        s.press("y")
        s.pump(2.0)
        now = line()
        capped = [i for i in now if i.startswith("QUEUED") and "push" in i.split(" behind ")[0]]
        check("at most three run at once: with three pushes running, the fourth, which touches nothing of theirs, is queued and the user has nothing to do yet", sum(i.startswith("RUNNING") for i in now) == 3 and capped and capped[0].endswith("nothing for you to do yet"), now or raw[0])
        s.pump(ARM)
        s.since()
        s.press("y")
        s.pump(2.0)
        said = T.plain(s.since())
        pushed = subprocess.run(["git", "for-each-ref", "--format=%(refname)"], cwd=remote, capture_output=True, text=True).stdout
        check("a y on a queued request is not taken and says what it waits for; nothing more runs", "y not taken" in said and sum(i.startswith("RUNNING") for i in line()) == 3 and not pushed.strip(), (said[-400:], pushed))
        put(gate, "go")
        s.pump(6)
        pushed = subprocess.run(["git", "for-each-ref", "--format=%(refname)"], cwd=remote, capture_output=True, text=True).stdout
        check("once the runs end, their pushes land and nothing is left running", pushed.count("refs/heads/b") == 3 and not any(i.startswith("RUNNING") for i in line()), (pushed, line()))
    finally:
        put(gate, "go")
        s.close()


if T.AVAILABLE:
    running_section()
else:
    for name in ("the DESK TAB NOW line shows a silent run (it may be stuck), a running one, one waiting for the user and one queued behind it", "at most three run at once", "a y on a queued request is not taken", "once the runs end"):
        T.no_screen(name)
print("\ndesk channel: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
