# /llm_harness/tests/msg_redirect_test.py
"""Messages follow a chat into its git worktree, on the Rust engine: the same host chat under the same session name in a sibling worktree gets the main folder's messages (the queued ones move along once each), its replies go back to the sender's folder, @MSG_REDIRECT sets and clears it by hand in auto-shell and in a manual chat alike, and a folder that is gone keeps the message in the old mailbox."""
import json
from harness_source import project_dir
MEMORY_DIR = project_dir()
import os
import shutil
import subprocess
import sys
import tempfile
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SPOTS = [os.environ.get("LLM_HARNESS_ENGINE", ""), os.environ.get("LLM_RUST_BIN", "")] + [os.path.join(d, p, "llm_harness_engine") for d in (os.path.dirname(os.path.dirname(os.environ.get("LLM_RUST_BIN", ""))), "/tmp/cargo-target", os.path.join(ROOT, "rust", "target")) for p in ("debug", "release")]
ENGINE = next((p for p in SPOTS if p and os.path.isfile(p)), None)
if not ENGINE or os.name == "nt":
    print("SKIP needs a built rust engine on Linux or macOS")
    sys.exit(0)
base = os.path.realpath(tempfile.mkdtemp(prefix="msg-redirect-"))
proj, home, inst, peer = (os.path.join(base, n) for n in ("proj", "home", "install", "peer"))
wt = proj + ".wt"
for d in (home, inst, peer):
    os.makedirs(d)
open(os.path.join(inst, "harness.py"), "w").write("# the engine only takes the folder of this name\n")
open(os.path.join(inst, "workflow_commands.txt"), "w").write("- **L1 Rule - `[L1-Alpha]`:** `one rule`\n")
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS", "CLAUDE", "CODEX", "OPENCODE"))}
ENV.update(HOME=home, LLM_HARNESS_HOME=home, LLM_HARNESS_PEER_DIR=peer, LLM_HARNESS_NO_COPY="1", LLM_SKIP_DOCKER="1", LLM_HARNESS_FETCH="0", LLM_HARNESS_SELF=os.path.join(inst, "harness.py"), GIT_CONFIG_GLOBAL=os.path.join(home, "gitconfig"))
CHAT = dict(LLM_HARNESS_AGENT="claude-code", LLM_HARNESS_HOST_SESSION="chat-one")
RESULTS, N = [], []


def git(*a, cwd=proj):
    return subprocess.run(["git"] + list(a), cwd=cwd, env=ENV, check=True, capture_output=True, text=True).stdout.strip()


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        print("    " + str(out)[:2400].replace("\n", "\n    "))


def run(where, who, *lines, chat=False):
    N.append(1)  # the same text twice is taken for a repeated paste and only replayed
    env = dict(ENV, **CHAT) if chat else ENV
    r = subprocess.run([ENGINE], cwd=where, env=env, input="@WORKSPACE %s\n@SESSION %s | test %d\n%s\n" % (where, who, len(N), "\n".join(lines)), capture_output=True, text=True, timeout=90)
    return r.stdout + r.stderr


def bus():
    p = os.path.join(peer, "peer_messages.json")
    return json.load(open(p)).get("msgs", []) if os.path.isfile(p) else []


def main_record(name):
    return json.load(open(os.path.join(proj, ".git", "terminal-only", "sessions.json"))).get(name, {})


try:
    subprocess.run(["git", "init", "-q", "-b", "main", proj], check=True, env=ENV)
    for k, v in (("user.name", "t"), ("user.email", "t@example.com")):
        git("config", "--global", k, v)
    os.makedirs(os.path.join(proj, MEMORY_DIR))
    json.dump({"version": 1, "work_mode": "solo"}, open(os.path.join(proj, MEMORY_DIR, "git.json"), "w"))
    open(os.path.join(proj, "a.txt"), "w").write("one\n")
    git("add", "-A")
    git("commit", "-qm", "chore: start")
    git("worktree", "add", "-q", "-b", "wt", wt)

    run(proj, "s1", chat=True)
    run(proj, "lead")
    out = run(proj, "lead", "@MESSAGE s1 | first while away | wait none")
    check("a message to a chat still in the main folder waits in its mailbox", "[SENT] message [M-001] to s1" in out, out)
    run(proj, "boss2", "@MESSAGE s1 | answer me later | wait reply 1")

    regp = os.path.join(proj, ".git", "terminal-only", "sessions.json")
    run(proj, "c1", chat=True)
    run(proj, "lead", "@MESSAGE c1 | before the new id | wait none")
    old_chat, CHAT["LLM_HARNESS_HOST_SESSION"] = CHAT["LLM_HARNESS_HOST_SESSION"], "chat-one-continued"
    out = run(wt, "c1", chat=True)
    check("another id under the same name takes nothing while the first chat was just active", "[REDIRECT AUTO]" not in out and not main_record("c1").get("mail_to"), out)
    reg = json.load(open(regp))
    reg["c1"]["last_active"] -= 7200
    json.dump(reg, open(regp, "w"))
    out = run(wt, "c1", chat=True)
    check("a chat its host continued under a new id is followed, with what waited", "[REDIRECT AUTO]" in out and "before the new id" in out and main_record("c1").get("mail_to"), out)
    out = run(wt, "c1", "@MSG_REDIRECT off", chat=True)
    check("off clears that one too", not main_record("c1").get("mail_to"), out)
    CHAT["LLM_HARNESS_HOST_SESSION"] = old_chat

    out = run(wt, "s1", chat=True)
    check("automatic: the same host chat under the same name in a worktree takes the main folder's messages", "[REDIRECT AUTO]" in out and os.path.realpath(main_record("s1").get("mail_to", "")) == os.path.realpath(wt), out)
    check("a queued message moves along and shows in the worktree in that same run", "M-001 -> PM-" in out and "first while away" in out.split("PEER MESSAGES FOR THIS SESSION", 1)[-1], out)
    out = run(wt, "s1", chat=True)
    check("it moves once: no second redirect and one copy on the bus", "[REDIRECT AUTO]" not in out and sum(1 for m in bus() if m.get("text") == "first while away") == 1, (out, bus()))
    out = run(proj, "lead", "@PING")
    old = json.load(open(os.path.join(proj, ".git", "terminal-only", "messages.json")))["msgs"][0]["receipts"]["s1"]
    check("the moved message leaves the old mailbox, and its sender sees where it went", old.get("moved_to", "").startswith("PM-") and "s1=delivered(moved to PM-" in out, (old, out))

    out = run(proj, "lead", "@MESSAGE s1 | second one | wait none")
    check("a new message from the main folder goes to the worktree", "(redirected to its folder %s)" % wt in out, out)
    pm = next(m["id"] for m in bus() if m.get("text") == "second one")
    out = run(wt, "s1", chat=True)
    check("the worktree chat gets it", "second one" in out, out)
    out = run(wt, "s1", "@MESSAGE lead | re %s got it | wait none" % pm, chat=True)
    check("a reply goes back to the sender's folder, also in auto-shell", "(back to its folder %s)" % proj in out, out)
    out = run(proj, "lead")
    check("the sender reads the reply in its own folder", "got it" in out, out)

    out = run(proj, "s1", chat=True)
    check("the chat back in the main folder ends the redirect away from it, and the worktree's points back", "runs s1 here again" in out and not main_record("s1").get("mail_to"), out)
    out = run(proj, "lead", "@MESSAGE s1 | back home | wait none")
    check("so a message to it stays in the main folder", "[SENT] message [M-" in out and "redirected" not in out, out)
    out = run(proj, "s1", chat=True)
    check("and reaches it there", "back home" in out, out)
    out = run(wt, "s1", chat=True)
    check("in the worktree again the redirect comes back", "[REDIRECT AUTO]" in out and main_record("s1").get("mail_to"), out)

    out = run(proj, "boss", "@MESSAGE s1 | need an answer | wait reply 1")
    check("a sender's wait on a redirected message is held on its PM id", "WAITING_MSG" in out and "msgs=PM-" in out, out)
    pm2 = next(m["id"] for m in bus() if m.get("text") == "need an answer")
    out = run(wt, "s1", "@MESSAGE boss | re %s here it is" % pm2, chat=True)
    check("a reply to a PM id holds nothing up for the chat that answers", "(back to its folder %s)" % proj in out and "WAITING NOW" not in out, out)
    out = run(proj, "boss", "@GREP nothing-here")
    check("the answer ends the sender's wait", "here it is" in out and "WAIT_LOCKED" not in out and not main_record("boss").get("waiting_msg"), out)
    pm3 = next(m["id"] for m in bus() if m.get("text") == "answer me later")
    out = run(wt, "s1", "@MESSAGE boss2 | re %s later it is" % pm3, chat=True)
    check("a message moved along is answered back to its sender's folder", "(back to its folder %s)" % proj in out, out)
    out = run(proj, "boss2", "@GREP nothing-here")
    check("and that answer ends a wait held on its old M id", "later it is" in out and "WAIT_LOCKED" not in out and not main_record("boss2").get("waiting_msg"), out)

    out = run(wt, "s1", "@MSG_REDIRECT off", chat=True)
    check("off in the worktree ends the main folder's redirect into it", "[REDIRECT OFF]" in out and "sent from %s stay there again" % proj in out and not main_record("s1").get("mail_to"), out)
    out = run(proj, "lead", "@MESSAGE s1 | third one | wait none")
    check("after off a message stays in the main mailbox", "[SENT] message [M-" in out and "redirected" not in out, out)
    out = run(wt, "s1", chat=True)
    check("the automatic redirect does not come back after off", "[REDIRECT AUTO]" not in out and not main_record("s1").get("mail_to"), out)

    out = run(proj, "s1", "@MSG_REDIRECT %s" % wt, chat=True)
    check("set by hand, and what waits moves along", "[REDIRECT SET]" in out and "moved 1 waiting there" in out, out)
    out = run(wt, "s1", chat=True)
    check("the worktree chat gets the moved message", "third one" in out, out)

    out = run(proj, "s1", "@MSG_REDIRECT %s" % os.path.join(base, "nowhere"), chat=True)
    check("a folder that does not exist is refused", "[REDIRECT REFUSED]" in out, out)
    gone = os.path.join(base, "gone")
    os.makedirs(gone)
    run(proj, "s1", "@MSG_REDIRECT %s" % gone, chat=True)
    os.rmdir(gone)
    out = run(proj, "lead", "@MESSAGE s1 | fourth one | wait none")
    check("a redirect to a folder that is gone says so and keeps the message here", "[REDIRECT BROKEN]" in out and "[SENT] message [M-" in out, out)

    run(proj, "m1")
    out = run(proj, "m1", "@MSG_REDIRECT %s" % wt)
    check("a manual chat sets it the same way", "[REDIRECT SET]" in out, out)
    out = run(proj, "lead", "@MESSAGE m1 | to the manual chat | wait none")
    check("its messages go to the worktree", "(redirected to its folder %s)" % wt in out, out)
    out = run(wt, "m1")
    check("and reach it there", "to the manual chat" in out, out)
    out = run(proj, "m1", "@MSG_REDIRECT off")
    check("a manual chat clears it", "[REDIRECT OFF]" in out and not main_record("m1").get("mail_to"), out)

    # Comment: 2026-12-29: a message to llm_harness:harness-leader waited in the main folder, which never had a session of that name; its chat works in a worktree
    other = os.path.join(base, "other")
    subprocess.run(["git", "init", "-q", "-b", "main", other], check=True, env=ENV)
    json.dump({"peers": {"proj": {"path": proj}, "other": {"path": other}}}, open(os.path.join(peer, "peers.json"), "w"))
    sent_to = lambda text: next((os.path.realpath(m["to_ws"]) for m in bus() if text in m.get("text", "")), None)
    run(wt, "only-wt", chat=True)
    out = run(other, "asker", "@MESSAGE proj:only-wt | from another project | wait none")
    check("a message from another project goes to the worktree its reader works in", sent_to("from another project") == wt and "no chat works as" not in out and wt in out, out)
    out = run(wt, "only-wt", chat=True)
    check("and reaches it there", "from another project" in out, out)
    out = run(other, "asker", "@MESSAGE proj:late | sent too early | wait reply 1")
    check("with no such chat anywhere it waits in the folder it was sent to", sent_to("sent too early") == proj and "no chat works as" in out, out)
    out = run(wt, "late")
    check("a chat that takes that name in a worktree finds it, also a manual one", "[MAIL FOUND]" in out and "sent too early" in out.split("[MAIL FOUND]", 1)[-1], out)
    pm4 = next(m["id"] for m in bus() if "sent too early" in m.get("text", ""))
    run(wt, "late", "@MESSAGE other:asker | re %s here now" % pm4)
    out = run(other, "asker", "@GREP nothing-here")
    check("its answer from the worktree ends the sender's wait", "here now" in out and "WAIT_LOCKED" not in out, out)
    box = os.path.join(proj, ".git", "terminal-only", "messages.json")
    store = json.load(open(box))
    store["msgs"].append({"id": "M-900", "from": "you", "text": "left by an older page", "key": "k", "time": 1.0, "broadcast": False, "receipts": {"late": {"state": "queued", "note": "", "time": 1.0}}})
    json.dump(store, open(box, "w"))
    out = run(wt, "late")
    check("one left in the main folder's own mailbox is found too", "M-900 -> PM-" in out and "left by an older page" in out, out)
    run(proj, "both")
    run(wt, "both")
    run(other, "asker", "@MESSAGE proj:both | for the main one | wait none")
    out = run(wt, "both")
    check("a name the addressed folder knows keeps its mail there", sent_to("for the main one") == proj and "[MAIL FOUND]" not in out, out)
    beat = os.path.join(proj, ".git", "terminal-only", "listeners", "both.json")
    os.makedirs(os.path.dirname(beat), exist_ok=True)
    json.dump({"at": time.time(), "pid": 1}, open(beat, "w"))
    out = run(other, "asker", "@MESSAGE proj:both | while it listens | wait none")
    check("a chat that listens in another project needs nobody to type there", "that chat is listening" in out and "the user wakes it" not in out, out)
    json.dump({"at": time.time() - 300, "pid": 1}, open(beat, "w"))
    out = run(other, "asker", "@MESSAGE proj:both | after it stopped | wait none")
    check("one whose listener stopped is still woken by the user", "that chat is listening" not in out and "the user wakes it by typing there" in out, out)
finally:
    shutil.rmtree(base, ignore_errors=True)
print("msg redirect: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) and RESULTS else 1)
