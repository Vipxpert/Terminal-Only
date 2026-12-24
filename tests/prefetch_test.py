# /llm_harness/tests/prefetch_test.py
"""@PREFETCH, end to end: read-only lines sent with a @SPLIT or @UNCLAIM print nothing for the sender, run once in the first script of the chat that claims the session, and a block that would change something is refused."""
import json, os, subprocess, sys, tempfile, time
from harness_source import approve_team, project_dir
MEMORY_DIR = project_dir()

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def run(ws, session, *lines):
    COUNT[0] += 1
    text = "\n".join(["@SCRIPT [C: prefetch %d]" % COUNT[0], "@WORKSPACE " + ws, "@SESSION %s | %s work" % (session, session)] + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== L1 CONTRACT")[0]


def worker_case(brief):
    """A leader opens a swarm worker (a stand-in host that does nothing); the worker's first script, in its own worktree, gets the reads."""
    sid = "11111111-2222-3333-4444-555555555555"
    home, base = tempfile.mkdtemp(prefix="harness-prefetch-home-"), os.path.realpath(tempfile.mkdtemp(prefix="harness-prefetch-swarm-"))
    proj = os.path.join(base, "proj")
    os.makedirs(os.path.join(proj, MEMORY_DIR))
    with open(os.path.join(proj, "a.txt"), "w") as f:
        f.write("WORKER-MARK\n")
    for c in (["init", "-q", "-b", "main"], ["config", "user.name", "t"], ["config", "user.email", "t@t"], ["config", "commit.gpgsign", "false"], ["add", "-A"], ["commit", "-q", "-m", "start"]):
        subprocess.run(["git"] + c, cwd=proj, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    clean = {k: v for k, v in os.environ.items() if not k.startswith(("CLAUDE", "LLM_HARNESS_SWARM", "LLM_HARNESS_SESSION"))}
    env = dict(clean, LLM_HARNESS_HOME=home, CLAUDE_CODE_SESSION_ID=sid, LLM_HARNESS_SWARM_HOST_CMD="true {prompt}", LLM_SKIP_DOCKER="1", LLM_HARNESS_SWARM_WATCH="0")

    def send(cwd, session, use, *lines):
        COUNT[0] += 1
        text = "\n".join(["@SCRIPT [P: worker %d]" % COUNT[0], "@SESSION %s | %s work" % (session, session), "@WORKSPACE " + cwd] + list(lines)) + "\n"
        p = subprocess.run([sys.executable, HARNESS], input=text.encode(), cwd=cwd, env=use, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
        return p.stdout.decode("utf-8", "replace")

    send(proj, "lead", env, "@LIST_DIR /")
    with open(os.path.join(home, "trust.json"), "w") as f:
        json.dump({os.path.normcase(os.path.realpath(proj)): {"session": "lead", "host_session_id": sid, "host": "claude-code", "since": time.time() + 3600, "until": None}}, f)
    with open(os.path.join(home, "conformance.json"), "w") as f:
        json.dump({"claude-code": {"verdict": "PASS"}}, f)
    subprocess.run([sys.executable, HARNESS, "--workspace", proj, "--session-role", "lead", "leader"], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=60)
    out = send(proj, "lead", env, "@SPLIT w0 | w0 work | a.txt | %s | run claude-code" % brief)
    check("a worker with files and no block is not opened, and the leader is told what to add", "[WORKER REFUSED] w0" in out and "@PREFETCH w0" in out and not os.path.exists(os.path.join(base, "proj.swarm", "w0")), out)
    approve_team(proj, ["w1"])
    out = send(proj, "lead", env, "@SPLIT w1 | w1 work | | %s | run claude-code" % brief, "@PREFETCH w1", "@PROBE /a.txt | Lines | 1-1", "@END_PREFETCH")
    wt = os.path.join(base, "proj.swarm", "w1")
    if not os.path.isdir(wt):
        check("a leader opens a worker with reads for it", False, out)
        return
    check("a leader opens a worker with reads for it", "[WORKER OPENED] w1" in out and "[PREFETCH] w1: 1 read(s)" in out, out)
    out = send(wt, "w1", dict(clean, LLM_HARNESS_HOME=home, CLAUDE_CODE_SESSION_ID=sid[::-1], LLM_SKIP_DOCKER="1", LLM_HARNESS_SWARM_WORKER="lead/w1"), "@HANDSHAKE")
    check("the worker gets them in its first run, in its own worktree", "=== PREFETCHED: 1 read(s)" in out and "WORKER-MARK" in out, out)


def main():
    ws = tempfile.mkdtemp(prefix="harness-prefetch-")
    with open(os.path.join(ws, "hello.txt"), "w") as f:
        f.write("one\nMARKER-42\nthree\n")
    brief = "Decisions: none; Left: everything"
    out = run(ws, "lead", "@SPLIT kid | kid work | | " + brief, "@PREFETCH kid", "@PROBE /hello.txt | Lines | 1-3", "@GREP MARKER", "@END_PREFETCH")
    check("the split keeps the reads for the new session and does not run them here", "[SESSION CREATED] kid" in out and "[PREFETCH] kid: 2 read(s)" in out and "MARKER-42" not in out, out)
    out = run(ws, "kid", "@HANDSHAKE")
    check("the chat that claims it gets their results in its first run", "=== CLAIMED" in out and "=== PREFETCHED: 2 read(s)" in out and out.count("MARKER-42") >= 2, out)
    out = run(ws, "kid", "@LIST_DIR /")
    check("they run once", "PREFETCHED" not in out and "MARKER-42" not in out, out)
    out = run(ws, "kid", "@UNCLAIM " + brief, "@PREFETCH", "@PROBE /hello.txt | Lines | 2-2", "@END_PREFETCH")
    check("@UNCLAIM takes a block without a name", "[PREFETCH] kid: 1 read(s)" in out and "MARKER-42" not in out, out)
    out = run(ws, "kid", "@LIST_DIR /")
    check("the next chat gets them beside its own reads", "=== PREFETCHED: 1 read(s)" in out and "MARKER-42" in out and "hello.txt" in out, out)
    # Comment (decision): rust-direct afa9477 (PM-223, 2026-12-23): a line that is not read-only drops alone and is named, and the split goes on; it used to drop the whole block as [MALFORMED], so one slip cost every read the chat had chosen
    out = run(ws, "lead", "@SPLIT kid2 | more work | | " + brief, "@PREFETCH kid2", "@RUN echo no > bad.txt", "@END_PREFETCH")
    check("a line that would change something is named, dropped alone and never runs; with no read left none is kept", "[PREFETCH LINE DROPPED]" in out and "'@RUN echo no > bad.txt' is not read-only" in out and "[SESSION CREATED] kid2" in out and "[PREFETCH] kid2" not in out and not os.path.exists(os.path.join(ws, "bad.txt")), out)
    out = run(ws, "lead", "@SPLIT kid3 | other work | | " + brief, "@PREFETCH kid3", "@PROBE /hello.txt | Lines | 2-2", "@RUN echo no > bad3.txt", "@END_PREFETCH")
    check("a good read beside the bad line is kept", "'@RUN echo no > bad3.txt' is not read-only" in out and "[PREFETCH] kid3: 1 read(s)" in out and not os.path.exists(os.path.join(ws, "bad3.txt")), out)
    out = run(ws, "kid3", "@HANDSHAKE")
    check("and the chat that claims it gets that read", "=== PREFETCHED: 1 read(s)" in out and "MARKER-42" in out and not os.path.exists(os.path.join(ws, "bad3.txt")), out)
    out = run(ws, "lead", "@PREFETCH nobody", "@LIST_DIR /", "@END_PREFETCH")
    check("a block for a session this script does not set up is said, not lost quietly", "[PREFETCH IGNORED] nobody" in out, out)
    if os.name != "nt":
        worker_case(brief)
    print("prefetch: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
