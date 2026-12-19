# /llm_harness/tests/unsend_test.py
"""@UNSEND takes back a message no one has read and ends the wait on it, even while that wait holds the chat's scripts; a read message stays; 'last' and 'all' pick this session's own messages; a first output whose footer alone fills the budget is still kept under it."""
import json
import os
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-700:])


home = tempfile.mkdtemp(prefix="unsend-home-")
ws = tempfile.mkdtemp(prefix="unsend-ws-")
env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE_", "CODEX_", "OPENCODE_"))}
env.update(LLM_HARNESS_HOME=home, LLM_HARNESS_NO_REAL_TABS="1", LLM_HARNESS_WAIT_POLL="0.5", LLM_HARNESS_AUTO_WAIT_SECS="0.2")
n = [0]


def run(body):
    n[0] += 1
    p = subprocess.run([sys.executable, HARNESS], input="@WORKSPACE %s\n@SCRIPT [P: u%d]\n%s\n" % (ws, n[0], body), env=env, capture_output=True, text=True, timeout=120)
    return p.stdout + p.stderr


run("@SESSION a | sender")
run("@SESSION b | reader")
out = run("@SESSION a\n@MESSAGE b | wait-less first question")
reg_path = next(os.path.join(r, f) for r, _, fs in os.walk(ws) for f in fs if f == "sessions.json")
msg_path = os.path.join(os.path.dirname(reg_path), "messages.json")
mid = json.load(open(msg_path))["msgs"][-1]["id"]
reg = json.load(open(reg_path))
reg["a"]["waiting_msg"] = {"mids": [mid], "targets": ["b"], "rule": "ack", "target_state": "ack", "started_at": 0, "session": "a"}
json.dump(reg, open(reg_path, "w"))
out = run("@SESSION a\n@UNSEND last")
check("an unread message is taken back", "[UNSENT] [%s] to b" % mid in out, out)
check("and the wait on it ends", "the wait on %s ended" % mid in out and "waiting_msg" not in json.load(open(reg_path))["a"], out)
check("the message is gone, so the reader never sees it", all(m["id"] != mid for m in json.load(open(msg_path))["msgs"]))
out = run("@SESSION b\n@LIST_DIR /")
check("the reader's next run shows no message", "first question" not in out, out)
run("@SESSION a\n@MESSAGE b | wait-less second question")
mid2 = json.load(open(msg_path))["msgs"][-1]["id"]
out = run("@SESSION b\n@LIST_DIR /")
reg = json.load(open(reg_path))
reg["a"]["waiting_msg"] = {"mids": [mid2], "targets": ["b"], "rule": "reply", "target_state": "reply", "started_at": 0, "session": "a"}
json.dump(reg, open(reg_path, "w"))
out = run("@SESSION a\n@UNSEND %s" % mid2)
check("a message already read stays, and taking it back is left to the user", "[NOT UNSENT] [%s] was already read" % mid2 in out and "--unsend a %s" % mid2 in out and any(m["id"] == mid2 for m in json.load(open(msg_path))["msgs"]), out)
check("but the sender's own wait on it ends at once, so its scripts are not held", "the wait on %s ended: you took it back" % mid2 in out and "waiting_msg" not in json.load(open(reg_path))["a"] and "WAITING NOW" not in out, out)
p = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--unsend", "a", mid2], env=env, capture_output=True, text=True, timeout=120)
check("the user's --unsend takes back a read message", "[UNSENT] [%s] to b, already read" % mid2 in p.stdout and all(m["id"] != mid2 for m in json.load(open(msg_path))["msgs"]), p.stdout + p.stderr)
out = run("@SESSION b\n@LIST_DIR /")
check("and its reader is told to disregard it", "I took back my message [%s]" % mid2 in out and "disregard it" in out, out)
out = run("@SESSION a\n@UNSEND M-999")
check("an unknown id is named", "M-999: no message of yours" in out, out)
run("@SESSION a\n@MESSAGE b | wait-less third")
run("@SESSION a\n@MESSAGE b | wait-less fourth")
out = run("@SESSION a\n@UNSEND all")
check("all takes back every unread one and leaves the read one", out.count("[UNSENT]") == 2 and "[NOT UNSENT]" not in out, out)
out = run("@SESSION b\n@UNSEND all")
check("nothing of b's own to take back", "no unread message to take back" in out, out)
check("@HELP UNSEND has its syntax line", "@UNSEND <M-### or PM-###>" in run("@SESSION a\n@HELP UNSEND"))

sys.path.insert(0, os.path.dirname(HARNESS))
import harness as hh  # noqa: E402
footer = "\n=== THIS SESSION: s ===\n=== L1 CONTRACT (standing rules; apply, never echo) ===\n" + "".join("[L1-R%02d] %s\n" % (i, "r" * 900) for i in range(30)) + "=== UNFINISHED WORK: none ===\n"
text = "=== llm_harness ===\n" + "".join("result line %d %s\n" % (i, "x" * 60) for i in range(200)) + footer
shown, more = hh.cut_results(text)
check("results give way entirely when the footer alone nearly fills the budget", more and "=== OUTPUT CUT" in shown and "result line 199" not in shown, len(shown))
shown2, late = hh.split_footer_rules(shown)
check("the last rules move to the next run, so the output stays under the budget with its footer's end whole", len(shown2) <= hh.OUTPUT_BUDGET and "=== RULES CONTINUED" in shown2 and "[L1-R29]" in late and "[L1-R29]" not in shown2 and shown2.rstrip().endswith("=== UNFINISHED WORK: none ===") and "[L1-R00]" in shown2, len(shown2))
check("an output under the budget is left alone", hh.split_footer_rules("small\n") == ("small\n", ""))
print("unsend: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
