# /llm_harness/tests/friction_1215_test.py
"""A scope the same chat released lapses at once for its other sessions, another chat's does not; a --trust review whose checkpoint branch is gone clears the record instead of switching to it."""
import json, os, subprocess, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
import harness as hh  # noqa: E402

RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    " + str(detail)[:800])


hh.host_session_id = lambda: "H1"
hh.own_uncommitted = lambda name: False
now = time.time()
check("a scope this chat released lapses at once", hh.scope_lapsed("s", {"unclaimed": True, "host_session_id": "H1", "last_active": now}))
check("one another chat released does not", not hh.scope_lapsed("s", {"unclaimed": True, "host_session_id": "H2", "last_active": now}))
check("a claimed session of this chat does not", not hh.scope_lapsed("s", {"host_session_id": "H1", "last_active": now}))
hh.host_session_id = lambda: ""
_sess = os.path.join(tempfile.mkdtemp(prefix="fr1215s-"), "sessions.json")
with open(_sess, "w") as f:
    json.dump({"me": {"host_session_id": "H1"}}, f)
hh.sessions_path = lambda: _sess
hh.CURRENT_SESSION = "me"
check("at the desk (no host id) the session record names the chat", hh.scope_lapsed("s", {"unclaimed": True, "host_session_id": "H1", "last_active": now}))
check("at the desk another chat's released scope still holds", not hh.scope_lapsed("s", {"unclaimed": True, "host_session_id": "H2", "last_active": now}))

tmp = tempfile.mkdtemp(prefix="fr1215-")
hh.trust_path = lambda: os.path.join(tmp, "trust.json")
src = os.path.join(tmp, "src")
os.makedirs(src)
run = lambda *a: subprocess.run(["git", "-C", src] + list(a), capture_output=True, text=True).stdout.strip()
run("init", "-q")
run("config", "user.email", "t@t")
run("config", "user.name", "t")
with open(os.path.join(src, "a.txt"), "w") as f:
    f.write("a\n")
run("add", "a.txt")
run("commit", "-qm", "a")
key = "k"
data = {key: {"checkpoint": {"branch": "trust/gone-1", "base_branch": "main", "base_sha": run("rev-parse", "HEAD"), "since": now}}}
with open(hh.trust_path(), "w") as f:
    json.dump(data, f)
os.chdir(src)
os.environ["LLM_HARNESS_REVIEW_CHOICE"] = "q"
try:
    hh.checkpoint_review(data, key)
    err = ""
except Exception as e:
    err = repr(e)
saved = json.load(open(hh.trust_path()))
check("a review of a gone checkpoint branch clears its record", not err and "checkpoint" not in saved.get(key, {}), err or saved)
print("friction 1215: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
