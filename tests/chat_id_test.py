# /llm_harness/tests/chat_id_test.py
"""A chat has a fixed ID, on the Rust engine, with two made-up projects: a message to a manual chat of another project names the address that opens it, a run of another manual chat of the same user says once where a message waits (never its text), the messages of every session one chat works as reach it under each name, mail to an older name follows the rename, and two auto-shell chats are never merged."""
import json
from harness_source import project_dir
MEMORY_DIR = project_dir()
import os
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SPOTS = [os.environ.get("LLM_HARNESS_ENGINE", ""), os.environ.get("LLM_RUST_BIN", "")] + [os.path.join(d, p, "llm_harness_engine") for d in (os.path.dirname(os.path.dirname(os.environ.get("LLM_RUST_BIN", ""))), "/tmp/cargo-target", os.path.join(ROOT, "rust", "target")) for p in ("debug", "release")]
ENGINE = next((p for p in SPOTS if p and os.path.isfile(p)), None)
if not ENGINE or os.name == "nt":
    print("SKIP needs a built rust engine on Linux or macOS")
    sys.exit(0)
base = os.path.realpath(tempfile.mkdtemp(prefix="chat-id-"))
alpha, beta, home, inst, peer = (os.path.join(base, n) for n in ("alpha", "beta", "home", "install", "peer"))
for d in (home, inst, peer):
    os.makedirs(d)
open(os.path.join(inst, "harness.py"), "w").write("# the engine only takes the folder of this name\n")
open(os.path.join(inst, "workflow_commands.txt"), "w").write("- **L1 Rule - `[L1-Alpha]`:** `one rule`\n")
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS", "CLAUDE", "CODEX", "OPENCODE"))}
ENV.update(HOME=home, LLM_HARNESS_HOME=home, LLM_HARNESS_PEER_DIR=peer, LLM_HARNESS_NO_COPY="1", LLM_SKIP_DOCKER="1", LLM_HARNESS_FETCH="0", LLM_HARNESS_SELF=os.path.join(inst, "harness.py"), GIT_CONFIG_GLOBAL=os.path.join(home, "gitconfig"))
OWNER = "ann@example.test"
PLA, HOOKS, BX = "https://chat.example.test/app/pla-0001", "https://chat.example.test/app/hooks-0002", "https://chat.example.test/app/bx-0003"
RESULTS, N = [], []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        print("    " + str(out)[:2400].replace("\n", "\n    "))


def run(where, who, *lines, host=None):
    N.append(1)  # the same text twice is taken for a repeated paste and only replayed
    env = dict(ENV, LLM_HARNESS_AGENT="claude-code", LLM_HARNESS_HOST_SESSION=host) if host else ENV
    r = subprocess.run([ENGINE], cwd=where, env=env, input="@WORKSPACE %s\n@SESSION %s | test %d\n%s\n" % (where, who, len(N), "\n".join(lines)), capture_output=True, text=True, timeout=90)
    return r.stdout + r.stderr


def regp(proj):
    return os.path.join(proj, ".git", "terminal-only", "sessions.json")


def set_records(proj, **fields):
    """Gives made-up chats their address and owner, as @CHAT_LINK and the user's account would."""
    reg = json.load(open(regp(proj)))
    for name, f in fields.items():
        reg.setdefault(name, {}).update(f)
    json.dump(reg, open(regp(proj), "w"))


def make(proj):
    subprocess.run(["git", "init", "-q", "-b", "main", proj], check=True, env=ENV)
    os.makedirs(os.path.join(proj, MEMORY_DIR))
    json.dump({"version": 1, "work_mode": "solo"}, open(os.path.join(proj, MEMORY_DIR, "git.json"), "w"))
    open(os.path.join(proj, "a.txt"), "w").write("one\n")
    subprocess.run(["git", "add", "-A"], cwd=proj, check=True, env=ENV)
    subprocess.run(["git", "commit", "-qm", "chore: start"], cwd=proj, check=True, env=ENV)


try:
    for k, v in (("user.name", "t"), ("user.email", OWNER)):
        subprocess.run(["git", "config", "--global", k, v], check=True, env=ENV)
    make(alpha)
    make(beta)
    json.dump({"peers": {"alpha": {"path": alpha}, "beta": {"path": beta}}}, open(os.path.join(peer, "peers.json"), "w"))
    for who in ("pla", "hooks", "qa", "lead"):
        run(alpha, who)
    run(alpha, "a1", host="host-one")
    run(alpha, "a2", host="host-two")
    run(beta, "bx")
    run(beta, "blead")
    set_records(alpha, pla={"link": PLA, "owner": OWNER}, hooks={"link": HOOKS, "owner": OWNER}, qa={"link": HOOKS, "owner": OWNER}, a1={"owner": OWNER}, a2={"owner": OWNER})
    set_records(beta, bx={"link": BX, "owner": OWNER}, blead={"owner": OWNER})
    run(alpha, "pla")
    ids = {n: r.get("chat_id") for n, r in json.load(open(regp(alpha))).items() if isinstance(r, dict)}
    check("every session gets a plain generated ID on its first run, each its own", all(re.fullmatch(r"[0-9a-f]{32}", i or "") for i in ids.values()) and len(set(ids.values())) == len(ids), ids)

    out = run(beta, "blead", "@MESSAGE alpha:pla | secret plan one | wait none")
    check("a message to a manual chat of another project names the address that opens it", "[SENT] peer message" in out and PLA in out, out)

    out = run(alpha, "hooks")
    check("a run in the wrong chat names the right one, with its address, never the text", "[MESSAGE IN ANOTHER CHAT]" in out and "pla" in out and PLA in out and "secret plan one" not in out, out)
    out = run(alpha, "hooks")
    check("it says so once per message", "[MESSAGE IN ANOTHER CHAT]" not in out, out)

    run(beta, "blead", "@MESSAGE alpha:pla | secret plan three | wait none")
    first = run(alpha, "a1", host="host-one")
    out = run(alpha, "hooks")
    check("an auto-shell run reads nothing for it, and the manual chat is still told", "[MESSAGE IN ANOTHER CHAT]" not in first and "[MESSAGE IN ANOTHER CHAT]" in out and PLA in out and "secret plan three" not in out, first + out)

    run(beta, "blead", "@MESSAGE alpha:pla | secret plan two | wait none")
    out = run(beta, "bx")
    check("across projects too: a chat of another project names where the message waits", "[MESSAGE IN ANOTHER CHAT]" in out and PLA in out and alpha in out and "secret plan two" not in out, out)

    run(alpha, "lead", "@MESSAGE qa | for the qa side | wait none")
    out = run(alpha, "hooks")
    check("a chat that works as several sessions gets the messages of each under its name", "[FOR qa, ALSO THIS CHAT]" in out and "for the qa side" in out, out)
    check("another session of the same chat is no other chat to point to", "[MESSAGE IN ANOTHER CHAT] a message waits for qa" not in out, out)
    again = run(alpha, "hooks")
    qa_left = [m["receipts"]["qa"].get("state") for d, _, fs in os.walk(alpha) if "messages.json" in fs for m in json.load(open(os.path.join(d, "messages.json"))).get("msgs", []) if m.get("text") == "for the qa side"]
    check("it is shown to this chat once and still waits for qa itself, so it can follow qa into a worktree", "for the qa side" not in again and qa_left == ["queued"], (qa_left, again))

    reg = json.load(open(regp(alpha)))
    rec = reg.pop("pla")
    rec["aliases"] = ["pla"]
    reg["pla-new"] = rec
    json.dump(reg, open(regp(alpha), "w"))
    run(beta, "blead", "@MESSAGE alpha:pla | after the rename | wait none")
    out = run(alpha, "pla-new")
    check("a rename loses no message: mail to the older name reaches the chat", "[MAIL FOLLOWS THE CHAT]" in out and "after the rename" in out, out)
    check("a rename keeps the session's ID", json.load(open(regp(alpha)))["pla-new"].get("chat_id") == ids["pla"], json.load(open(regp(alpha)))["pla-new"])

    run(alpha, "lead", "@MESSAGE a2 | only for a2 | wait none")
    out = run(alpha, "a1", host="host-one")
    check("two auto-shell chats are never merged", "only for a2" not in out and "[FOR a2" not in out, out)

    sent = run(beta, "blead", "@MESSAGE alpha:qa | please answer this | wait reply 1")
    pm = re.search(r"\[(PM-\d+)\] to alpha:qa", sent)
    out = run(alpha, "hooks")
    check("the chat reads qa's question under qa's name", "[FOR qa, ALSO THIS CHAT]" in out and "please answer this" in out, out)
    run(alpha, "hooks", "@MESSAGE beta:blead | re %s answered by the same chat | wait none" % (pm.group(1) if pm else "PM-0"))
    out = run(beta, "blead", "@WAIT_MSG %s | done | 3" % (pm.group(1) if pm else "PM-0"))
    check("a reply from that chat settles the wait on qa", pm and "[REPLY]" in out and "answered by the same chat" in out, sent + out)

    reg = json.load(open(regp(alpha)))
    rec = reg.pop("a1")
    rec["aliases"] = ["a1"]
    reg["a1-new"] = rec
    json.dump(reg, open(regp(alpha), "w"))
    run(beta, "blead", "@MESSAGE alpha:a2 | bus mail for a2 only | wait none")
    run(beta, "blead", "@MESSAGE alpha:a1 | to the old name of a1 | wait none")
    out = run(alpha, "a1-new", host="host-one")
    check("after a rename an auto-shell chat gets its own old mail and never another host session's", "to the old name of a1" in out and "bus mail for a2 only" not in out and "[FOR a2" not in out, out)
    out = run(alpha, "a2", host="host-two")
    check("and the other auto-shell chat keeps its own", "bus mail for a2 only" in out and "to the old name of a1" not in out, out)
    set_records(alpha, a2={"host_session_id": "host-two-continued", "link": HOOKS})
    run(alpha, "a2", host="host-two-continued")
    check("the fields that find a session may change, its ID does not", json.load(open(regp(alpha)))["a2"].get("chat_id") == ids["a2"], json.load(open(regp(alpha)))["a2"])
finally:
    shutil.rmtree(base, ignore_errors=True)

print("%d/%d passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if RESULTS and all(RESULTS) else 1)
