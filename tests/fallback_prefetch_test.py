# /llm_harness/tests/fallback_prefetch_test.py
"""A session taken up by surprise, with no prepared prefetch, gets the reads of its open work from its own record: a new host chat, a claim after a bare @UNCLAIM, a take-over; work that landed gives only its words."""
import json
import os
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
RESULTS = []
# Comment: an untitled run gets its own number, since an identical paste is answered from the saved output
COUNT = [0]
base = os.path.realpath(tempfile.mkdtemp(prefix="fallback-prefetch-"))
proj, home = os.path.join(base, "proj"), os.path.join(base, "home")
os.makedirs(proj)
os.makedirs(home)
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("CLAUDE", "CODEX"))}
ENV.update(HOME=home, LLM_HARNESS_HOME=home, LLM_HARNESS_NO_COPY="1", LLM_SKIP_DOCKER="1", LLM_HARNESS_FETCH="0", LLM_HARNESS_NO_PROMPT="1",
           GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@example.com", GIT_COMMITTER_NAME="t", GIT_COMMITTER_EMAIL="t@example.com")


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        print("    " + str(out)[:2600].replace("\n", "\n    "))


def run(session, *lines, **kw):
    COUNT[0] += 1
    text = "\n".join(["@SCRIPT [C: %s]" % kw.get("title", "run %d" % COUNT[0]), "@WORKSPACE " + proj, "@SESSION %s | %s work" % (session, session)] + list(lines)) + "\n"
    env = dict(ENV, CLAUDE_CODE_SESSION_ID=kw["host"]) if kw.get("host") else ENV
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env, cwd=proj)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== L1 CONTRACT")[0]


def git(*a):
    subprocess.run(["git"] + list(a), cwd=proj, env=ENV, check=True, capture_output=True)


for n, mark in (("a.txt", "MARK-A"), ("b.txt", "MARK-B"), ("old.txt", "MARK-OLD")):
    with open(os.path.join(proj, n), "w", newline="\n") as f:
        f.write("one\n%s\nthree\n" % mark)
git("init", "-q", "-b", "main")
git("add", "a.txt", "b.txt", "old.txt")
git("commit", "-q", "-m", "chore: start")
EDIT = ["@TEXT_REPLACE /a.txt", "=== OLD ===", "one", "=== NEW ===", "ONE", "=== END ==="]

run("dev", "@PROBE /old.txt | Lines | 1-3", title="read the old part")
run("dev", "@SCOPE old | old.txt", "@TEXT_REPLACE /old.txt", "=== OLD ===", "one", "=== NEW ===", "ONE", "=== END ===", title="change the old part")
run("dev", "@GIT_COMMIT fix(old): the old part", "/old.txt", "@END_GIT_COMMIT", "@SCOPE_END", title="land the old part")
out = run("dev", "@HANDSHAKE")
check("after landed work a new chat gets the last words and no read", "=== FALLBACK PREFETCH" in out and "nothing was left open" in out and "land the old part" in out and "MARK-OLD" not in out, out)

run("dev", "@PROBE /b.txt | Lines | 1-3", title="look at b")
run("dev", "@PROBE /a.txt | Lines | 1-3", title="look at a")
run("dev", "@SCOPE a | a.txt", *EDIT, title="start on a")
out = run("dev", "@HANDSHAKE")
check("a new chat on open work gets its reads, changed file first", "MARK-A" in out and "MARK-B" in out and out.index("@PROBE /a.txt | Lines") < out.index("@PROBE /b.txt | Lines"), out)
check("nothing from before the work last landed is read", "MARK-OLD" not in out, out)
check("it says what the last runs were for", "look at b" in out and "start on a" in out and "land the old part" not in out, out)
out = run("dev", "@LIST_DIR /")
check("the same chat's next run gets no fallback", "FALLBACK PREFETCH" not in out, out)

run("dev", "@UNCLAIM Decisions: none; Left: everything")
out = run("dev", "@LIST_DIR /")
check("a claim after an unclaim with no block gets the fallback", "=== CLAIMED" in out and "=== FALLBACK PREFETCH" in out and "MARK-A" in out, out)
run("dev", "@UNCLAIM Decisions: none; Left: everything", "@PREFETCH", "@PROBE /b.txt | Lines | 2-2", "@END_PREFETCH")
out = run("dev", "@LIST_DIR /")
check("a prepared prefetch is used alone", "=== PREFETCHED: 1 read(s)" in out and "FALLBACK PREFETCH" not in out and "MARK-A" not in out, out)

run("app", "@PROBE /b.txt | Lines | 1-3", host="host-one", title="read b in the app")
out = run("app", "@LIST_DIR /", host="host-one")
check("the same host chat gets none", "FALLBACK PREFETCH" not in out, out)
out = run("app", "@LIST_DIR /", host="host-two")
check("another host chat that takes up the name does", "=== FALLBACK PREFETCH" in out and "MARK-B" in out and "read b in the app" in out, out)

run("heir", "@LIST_DIR /")
subprocess.run([sys.executable, HARNESS, "--workspace", proj, "--merge", "dev", "heir"], env=ENV, cwd=proj, capture_output=True, timeout=120)
out = run("heir", "@LIST_DIR /")
check("after a take-over the taker's next run gets the other session's reads", "FALLBACK PREFETCH: nobody prepared reads for session dev" in out and "MARK-A" in out, out)
print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
