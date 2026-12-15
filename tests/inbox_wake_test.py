# /llm_harness/tests/inbox_wake_test.py
"""@WAIT_MSG inbox ends, and so wakes its chat, when one of the session's own message waits is met (a receipt reaching its state sends no message), and keeps listening while none is."""
import io, json, os, sys, tempfile, time, contextlib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
import harness as hh  # noqa: E402

RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    " + str(detail)[:1500])


def main():
    tmp = tempfile.mkdtemp(prefix="harness-inbox-")
    sp, mp = os.path.join(tmp, "sessions.json"), os.path.join(tmp, "messages.json")
    hh.sessions_path = lambda: sp
    hh.messages_path = lambda: mp
    wait = {"mids": ["M-001"], "targets": ["bob"], "target_state": "completed", "session": "alice", "started_at": 1, "rules": {"M-001": "ack"}, "correlated": []}
    json.dump({"alice": {"waiting_msg": wait}, "bob": {}}, open(sp, "w"))

    json.dump({"seq": 1, "msgs": [{"id": "M-001", "from": "alice", "time": 1, "text": "x", "receipts": {"bob": {"state": "queued"}}}]}, open(mp, "w"))
    out = io.StringIO()
    t = time.time()
    with contextlib.redirect_stdout(out):
        hh.wait_inbox("alice", 3)
    check("while the wait is not met and no message comes, the inbox wait keeps listening", time.time() - t >= 2.8 and "no message for alice" in out.getvalue(), out.getvalue())

    json.dump({"seq": 1, "msgs": [{"id": "M-001", "from": "alice", "time": 1, "text": "x", "receipts": {"bob": {"state": "completed"}}}]}, open(mp, "w"))
    out = io.StringIO()
    t = time.time()
    with contextlib.redirect_stdout(out):
        hh.wait_inbox("alice", 30)
    check("a receipt reaching the wait's state ends the inbox wait, which wakes the chat", time.time() - t < 5 and "the wait on M-001 is met" in out.getvalue(), "%.1fs %s" % (time.time() - t, out.getvalue()))

    json.dump({"seq": 1, "msgs": []}, open(mp, "w"))
    json.dump({}, open(sp, "w"))
    out = io.StringIO()
    t = time.time()
    with contextlib.redirect_stdout(out):
        hh.wait_inbox("alice", 12)
    check("a sessions.json read as empty (a read during another chat's replace) does not end the wait", time.time() - t >= 11.5 and "has ended" not in out.getvalue(), out.getvalue())

    json.dump({"bob": {}}, open(sp, "w"))
    out = io.StringIO()
    t = time.time()
    with contextlib.redirect_stdout(out):
        hh.wait_inbox("alice", 40)
    check("a session really gone from the registry still ends the wait, on the second check", time.time() - t < 16 and "has ended" in out.getvalue(), "%.1fs %s" % (time.time() - t, out.getvalue()))

    print("inbox wake: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
