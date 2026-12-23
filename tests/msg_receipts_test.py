# /llm_harness/tests/msg_receipts_test.py
"""Message receipts, broadcast *, auto-shell @WAIT_MSG, and manual @PING test for llm_harness."""
import os, re, subprocess, sys, tempfile, threading, time
from harness_source import project_dir
MEMORY_DIR = project_dir()

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []
COUNT = [0]
AGENT = dict(os.environ, LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION="h1")
# Comment (workaround): run from a host chat the environment carries that chat's host markers, which other tests' run() drop; the chat flow here drops them too
CHAT = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "CLAUDE_CODE"))}


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def run(ws, session, env, *lines):
    COUNT[0] += 1
    text = "\n".join(["@SCRIPT [P: msg %d]" % COUNT[0], "@WORKSPACE " + ws, "@SESSION %s | %s work" % (session, session)] + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def main():
    # Comment (decision): a message waits for a reply by default since the reply-wait change (_queue_auto_wait), which made this test's first @MESSAGE wait out its 120s timeout; the messages here end with '| wait none', since the test drives the waits itself with @WAIT_MSG
    ws = tempfile.mkdtemp(prefix="harness-msgrec-")
    run(ws, "alpha", CHAT, "@LIST_DIR /")
    run(ws, "beta", CHAT, "@LIST_DIR /")
    run(ws, "gamma", CHAT, "@LIST_DIR /")

    sent = run(ws, "alpha", CHAT, "@MESSAGE beta | please review | wait none")
    m = re.search(r"\[M-\d+\]", sent)
    mid = m.group(0).strip("[]") if m else ""
    check("@MESSAGE assigns a stable M-### ID", bool(mid) and "[SENT] message [%s] to beta: please review" % mid in sent, sent)

    deliv = run(ws, "beta", CHAT, "@LIST_DIR /")
    # Comment (decision): the engine tags each incoming message with what it asks of the reader (README, Messages); a '| wait none' message is '[FYI -- @MSG_ACK only]', which harness.py, frozen before the tag, leaves out
    check("recipient sees [M-###] message and marks it delivered", re.search(r"\[%s\] (\[FYI -- @MSG_ACK only\] )?message from alpha: please review" % re.escape(mid), deliv) is not None, deliv)

    ack = run(ws, "beta", CHAT, "@MSG_ACK %s | accept | on it" % mid)
    check("@MSG_ACK transitions state to accepted with note", "[MSG_ACK] %s -> accepted (by beta): on it" % mid in ack, ack)

    ping = run(ws, "alpha", CHAT, "@REPEATABLE", "@PING")
    check("@PING shows sent receipt and suppresses L1 footer", ("[%s]" % mid) in ping and "beta=accepted(on it)" in ping and "=== L1 CONTRACT" not in ping, ping)

    bcast = run(ws, "alpha", CHAT, "@MESSAGE * | sync up | wait none")
    bm = re.search(r"broadcast \[(M-\d+)\]", bcast)
    bmid = bm.group(1) if bm else ""
    check("@MESSAGE * broadcasts to beta and gamma", bool(bmid) and "beta, gamma" in bcast, bcast)

    def ack_later():
        time.sleep(0.4)
        run(ws, "beta", CHAT, "@MSG_ACK %s | done | beta ok" % bmid)
        run(ws, "gamma", CHAT, "@MSG_ACK %s | done | gamma ok" % bmid)

    t = threading.Thread(target=ack_later)
    t.start()
    waited = run(ws, "alpha", CHAT, "@WAIT_MSG %s | done | 5" % bmid)
    t.join()
    check("chat-mode @WAIT_MSG blocks until both broadcast recipients reach done", "[WAIT_MSG] reached" in waited and "beta: completed (beta ok)" in waited and "gamma: completed (gamma ok)" in waited, waited)

    stamps = {}

    def reply_later():
        # Comment (order): reply only once alpha's question is stored; a fixed sleep let the reply race ahead of the question when the full parallel run slowed alpha's start, and the reply then answered nothing alpha waited on
        box = os.path.join(ws, MEMORY_DIR, "messages.json")
        deadline = time.time() + 30
        while time.time() < deadline:
            try:
                with open(box, encoding="utf-8") as f:
                    if "quick question" in f.read():
                        break
            except OSError:
                pass
            time.sleep(0.1)
        stamps["reply_start"] = time.time()
        stamps["reply_out"] = run(ws, "beta", CHAT, "@MESSAGE alpha | answer from beta | wait none")
        stamps["reply_end"] = time.time()

    stamps["alpha_start"] = time.time()
    t2 = threading.Thread(target=reply_later)
    t2.start()
    # Comment (workaround): beta's reply is a whole new harness process; during the full parallel run starting one can take seconds, so a 4s wait failed about one run in two; the wait returns on the reply, so a long limit costs nothing when it arrives fast
    sw = run(ws, "alpha", CHAT, "@MESSAGE beta | quick question | wait none", "@WAIT_MSG last | done | 20")
    t2.join()
    check("same-turn @MESSAGE + @WAIT_MSG last wakes on reply and delivers it", "[REPLY]" in sw and "answer from beta" in sw and "[WAIT_MSG] reached" in sw, "TIMING alpha_end=%.1f reply_start=%.1f reply_end=%.1f (seconds after alpha started)\nALPHA: %s\nBETA: %s" % (time.time() - stamps["alpha_start"], stamps.get("reply_start", 0) - stamps["alpha_start"], stamps.get("reply_end", 0) - stamps["alpha_start"], " / ".join(l.strip() for l in sw.splitlines() if re.search(r"WAIT|REPLY|M-\d|answer|SENT|reached|timed", l)), " / ".join(l.strip() for l in stamps.get("reply_out", "").splitlines() if re.search(r"M-\d|SENT|reply|REPLY", l))))

    to_out = run(ws, "alpha", CHAT, "@MESSAGE beta | hang test | wait none", "@WAIT_MSG last | done | 0.2")
    hm = re.search(r"\[(M-\d+)\]", to_out)
    hmid = hm.group(1) if hm else ""
    check("timed-out @WAIT_MSG persists waiting_msg on session", bool(hmid) and "WAITING_MSG" in to_out, to_out)

    locked = run(ws, "alpha", dict(CHAT, LLM_HARNESS_WAIT_BREAK_CMD="BREAK M-999"), "@LIST_DIR /")
    check("wrong BREAK ID keeps session locked in WAITING_MSG", "[WAIT_LOCKED]" in locked and "WAITING_MSG" in locked, locked)

    broken = run(ws, "alpha", dict(CHAT, LLM_HARNESS_WAIT_BREAK_CMD="BREAK %s" % hmid), "@LIST_DIR /")
    check("exact BREAK <id> clears persisted wait and reports [WAIT_BROKEN] to the AI", "[WAIT_BROKEN]" in broken and hmid in broken and "WAITING_MSG" not in broken, broken)

    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
