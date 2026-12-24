# /llm_harness/tests/role_gate_test.py
"""Role gate (docs/specs/team-and-roles.md 1b; the owner's case: no session goes on for even one edit without a role): a session with no recorded role is refused @SCOPE, edits, commits, merges, @SPLIT and @TEAM propose with '[REFUSED] ROLE NOT PICKED', in auto-shell, in manual chat, as a worker, with an old record that has no job, in a side or repeatable script and through the desk; @ROLE before the edit lets it through and after it does not; 'worker' is a privilege, answered with the hint developer; '@ROLE leader' records the role and keeps its privileges; reads and messages stay open; the role's duties print after the pick and on later runs; a name not of the form <area>-<role> gets a footer line with a suggestion."""
import json
import os
import re
import subprocess
import sys
import tempfile
from harness_source import project_dir
MEMORY_DIR = project_dir()

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
GATE = "[REFUSED] ROLE NOT PICKED"
RESULTS = []
# Comment (constraint): LLM_HARNESS_ROLE=developer is the runner's stand-in for a recorded role (cli-redesign, PM-292), so this suite drops it with every other harness variable; the work mode is set so WORK MODE NOT SET never refuses in the gate's place
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS", "CLAUDE", "CODEX", "OPENCODE"))}
ENV.update(LLM_HARNESS_HOME=tempfile.mkdtemp(prefix="harness-gate-home-"), LLM_HARNESS_WORK_MODE="collab", LLM_HARNESS_FETCH="0", LLM_HARNESS_NO_REAL_TABS="1", LLM_SKIP_DOCKER="1",
           GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@example.com", GIT_COMMITTER_NAME="t", GIT_COMMITTER_EMAIL="t@example.com")
for k in ("LLM_HARNESS_SELF", "LLM_HARNESS_BIN", "LLM_RUST_BIN", "LLM_RUST_REF", "LLM_RUST_STRICT"):
    if os.environ.get(k):
        ENV[k] = os.environ[k]


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def agent(name):
    """An auto-shell chat of its own, with a desk tab this test can read."""
    return dict(ENV, LLM_HARNESS_AGENT="claude-code", LLM_HARNESS_HOST_SESSION="host-" + name, LLM_HARNESS_DESK_TEST_TAB="1", LLM_HARNESS_DESK_WAIT="0.3")


def run(ws, name, *lines, env=None):
    text = "\n".join(["@WORKSPACE " + ws, "@SESSION %s | gate test" % name] + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env or ENV)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def git(ws, *a):
    return subprocess.run(["git"] + list(a), cwd=ws, env=ENV, capture_output=True, text=True).stdout.strip()


def reg_path(ws):
    # Comment (constraint): a git project keeps its sessions in the shared folder under .git, so worktrees see one registry
    return os.path.join(ws, ".git", "llm_harness", "sessions.json")


def reg(ws):
    try:
        with open(reg_path(ws), encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return {}


def mentions(ws, text):
    """True when any record the harness keeps for the project names text (a claimed path, a team)."""
    for top in (os.path.join(ws, MEMORY_DIR), os.path.join(ws, ".git", "llm_harness")):
        for d, _, names in os.walk(top):
            for f in names:
                if f.endswith(".json"):
                    with open(os.path.join(d, f), encoding="utf-8", errors="replace") as h:
                        if text in h.read():
                            return True
    return False


def queued(ws):
    d = os.path.join(ws, ".git", "llm_harness", "desk")
    return sorted(f for f in os.listdir(d) if f.endswith(".json") and not f.endswith(".done.json") and not f.startswith("_tab_")) if os.path.isdir(d) else []


def edit(name):
    return ["@SCOPE %s | %s.txt" % (name, name), "@NEW_FILE /%s.txt" % name, "x", "@END_NEW_FILE"]


def made(ws, name):
    return os.path.exists(os.path.join(ws, name + ".txt"))


def main():
    ws = os.path.realpath(tempfile.mkdtemp(prefix="harness-gate-"))
    git(ws, "init", "-q", "-b", "main")
    with open(os.path.join(ws, "seed.txt"), "w") as f:
        f.write("seed\n")
    git(ws, "add", "-A")
    git(ws, "commit", "-qm", "chore: seed")
    git(ws, "branch", "side")
    run(ws, "reader", "@LIST_DIR /")

    out = run(ws, "m1", *edit("m1"))
    check("manual chat: an edit without a role is refused and writes nothing", GATE in out and not made(ws, "m1") and not mentions(ws, "m1.txt"), out[-1500:])
    before = queued(ws)
    out = run(ws, "a1", *edit("a1"), env=agent("a1"))
    check("auto-shell: an edit without a role is refused, and nothing waits in the desk tab", GATE in out and not made(ws, "a1") and queued(ws) == before, out[-1500:])
    out = run(ws, "w1", *edit("w1"), env=dict(ENV, LLM_HARNESS_SWARM_WORKER="w1"))
    check("a worker without a role is refused", GATE in out and not made(ws, "w1"), out[-1500:])
    sessions = reg(ws)
    sessions["old"] = {"aim": "work from before the gate", "role": "worker"}
    with open(reg_path(ws), "w", encoding="utf-8") as f:
        json.dump(sessions, f)
    out = run(ws, "old", *edit("old"))
    check("a record from before the gate, with privileges and no job, is refused", GATE in out and not made(ws, "old") and not reg(ws)["old"].get("job"), out[-1500:])
    out = run(ws, "s1", "@SIDE", "@SCOPE s1 | s1.txt")
    check("a side script cannot claim files without a role", GATE in out and not mentions(ws, "s1.txt"), out[-1500:])
    out = run(ws, "r1", "@REPEATABLE", "@SCOPE r1 | r1.txt")
    check("nor can a repeatable script", GATE in out and not mentions(ws, "r1.txt"), out[-1500:])
    before = queued(ws)
    out = run(ws, "d1", "@DESK", "@DESK --recommend y | x", *edit("d1"), env=agent("d1"))
    check("the desk takes nothing from a chat without a role", GATE in out and queued(ws) == before and not made(ws, "d1"), out[-1500:])
    head = git(ws, "rev-parse", "HEAD")
    with open(os.path.join(ws, "c1.txt"), "w") as f:
        f.write("c\n")
    out = run(ws, "c1", "@GIT_COMMIT feat: c1", "/c1.txt", "@END_GIT_COMMIT")
    check("a commit without a role is refused", GATE in out and git(ws, "rev-parse", "HEAD") == head, out[-1500:])
    os.remove(os.path.join(ws, "c1.txt"))
    out = run(ws, "g1", "@GIT_MERGE side")
    check("a merge without a role is refused", GATE in out and git(ws, "rev-parse", "HEAD") == head, out[-1500:])
    out = run(ws, "k1", "@SPLIT kid | help | | a helper; Decisions: none yet; Left: everything")
    check("@SPLIT without a role is refused", GATE in out and "kid" not in reg(ws), out[-1500:])
    out = run(ws, "t1", "@TEAM propose ren | rename it", "new apps | worker | claude-code | rename the menu | cli/** | prefetch: none, it is new", "@END_TEAM")
    check("@TEAM propose without a role is refused", GATE in out and not mentions(ws, "rename the menu"), out[-1500:])

    pick = run(ws, "p1", "@ROLE developer")
    out = run(ws, "p1", *edit("p1"))
    check("once a role is picked the same edit applies", GATE not in out and made(ws, "p1"), (pick[-800:], out[-800:]))
    before = queued(ws)
    out = run(ws, "p2", "@ROLE developer", *edit("p2"), env=agent("p2"))
    check("@ROLE in the same script before the edit lets it through to the desk", GATE not in out and len(queued(ws)) == len(before) + 1, out[-1500:])
    out = run(ws, "p3", *(edit("p3") + ["@ROLE developer"]))
    check("@ROLE after the edit in the same script does not let the edit through", GATE in out and not made(ws, "p3"), out[-1500:])
    out = run(ws, "h1", "@ROLE worker")
    check("'worker' is a privilege, not a role: answered with the hint developer, and not recorded", "developer" in out and reg(ws).get("h1", {}).get("job") != "worker", (out[-1200:], reg(ws).get("h1")))
    out = run(ws, "l1", "@ROLE leader")
    rec = reg(ws).get("l1", {})
    check("'@ROLE leader' records the role and keeps the leader's privileges", rec.get("job") == "leader" and "leader" in str(rec.get("role", "")), (out[-1200:], rec))
    out = run(ws, "n1", "@PROBE /seed.txt | Lines | all")
    check("reads stay open without a role", GATE not in out and "On-Disk Lines" in out, out[-1200:])
    out = run(ws, "n1", "@MESSAGE p1 | hello | wait none")
    check("messages stay open without a role", GATE not in out and "[SENT]" in out, out[-1200:])
    # Comment: the duties are the spec's own table (1b): a developer delivers working code
    later = run(ws, "p1", "@LIST_DIR /")
    check("the role's duties print after the pick and again on a later run", "working code" in pick and "working code" in later, (pick[-1200:], later[-1200:]))
    check("a name not of the form <area>-<role> gets a footer line suggesting one", re.search(r"\b[\w+]+-developer\b", later) is not None, later[-1500:])
    print("role gate: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
