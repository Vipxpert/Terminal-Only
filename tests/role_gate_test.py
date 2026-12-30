# /llm_harness/tests/role_gate_test.py
"""Role gate (docs/specs/team-and-roles.md 1b; the owner's case: no session goes on for even one edit without a role): a session with no recorded role is refused @SCOPE, edits, commits, merges, @SPLIT and @TEAM propose with '[REFUSED] ROLE NOT PICKED', in auto-shell, in manual chat, as a worker, with an old record that has no job, in a side or repeatable script and through the desk; @ROLE before the edit lets it through and after it does not; 'worker' is a privilege, answered with the hint developer; '@ROLE leader' records the role and keeps its privileges; reads and messages stay open; the role's duties print after the pick and on later runs; a name not of the form <area>-<role> gets a footer line with a suggestion."""
import json
import os
import re
import subprocess
import sys
import tempfile
from harness_source import project_dir
import tty_answer as T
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


def tags(out):
    """The harness's own report lines of a run ([TAG] lines and section heads), without the rules print, which drowned a failure."""
    if isinstance(out, (tuple, list)):
        return "\n----\n".join(tags(o) if isinstance(o, str) else str(o) for o in out)
    keep = [l for l in out.splitlines() if re.match(r"\s*(\[(REFUSED|OK|FAIL|DESK|SCOPE|ROLE|SIDE|REPEATABLE|TEAM|SESSION|WARNING|SENT|CREATED|NEW|SPLIT)|=== (EXECUTION|RUN:|L1-Role|ROLE))", l) or "ROLE" in l]
    return "\n".join(l[:260] for l in keep)


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + tags(out)[-1800:].replace("\n", "\n    "))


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
    return os.path.join(ws, ".git", "terminal-only", "sessions.json")


def who(ws, name):
    """The role fields of a session's record, for a failure's report."""
    rec = reg(ws).get(name, {})
    return {k: rec.get(k) for k in ("job", "role", "roles")}


def reg(ws):
    try:
        with open(reg_path(ws), encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return {}


def unclaimed(name, out):
    """True when the run set no scope for the session: no '[SCOPE] <name> scope set', and its footer says write scope: none."""
    # Comment (constraint): the harness keeps each script's text for replays, so a search of its records for the path finds the refused script itself
    # Comment: a script refused whole prints no session footer, which then says nothing either way
    return ("[SCOPE] %s scope set" % name) not in out and re.search(r"=== THIS SESSION: %s \|[^\n]*\| write scope: (?!none)" % re.escape(name), out) is None


def team(ws, ident):
    try:
        with open(os.path.join(ws, ".git", "terminal-only", "team.json"), encoding="utf-8") as f:
            return json.load(f).get("proposals", {}).get(ident)
    except (OSError, ValueError):
        return None


def queued(ws):
    d = os.path.join(ws, ".git", "terminal-only", "desk")
    return sorted(f for f in os.listdir(d) if f.endswith(".json") and not f.endswith(".done.json") and not f.startswith("_")) if os.path.isdir(d) else []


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
    check("manual chat: an edit without a role is refused and writes nothing", GATE in out and not made(ws, "m1") and unclaimed("m1", out), out)
    before = queued(ws)
    out = run(ws, "a1", *edit("a1"), env=agent("a1"))
    check("auto-shell: an edit without a role is refused, and nothing waits in the desk tab", GATE in out and not made(ws, "a1") and queued(ws) == before, out)
    out = run(ws, "w1", *edit("w1"), env=dict(ENV, LLM_HARNESS_SWARM_WORKER="w1"))
    check("a worker without a role is refused", GATE in out and not made(ws, "w1"), out)
    sessions = reg(ws)
    sessions["old"] = {"aim": "work from before the gate", "role": "worker"}
    with open(reg_path(ws), "w", encoding="utf-8") as f:
        json.dump(sessions, f)
    out = run(ws, "old", *edit("old"))
    check("a record from before the gate, with privileges and no job, is refused", GATE in out and not made(ws, "old") and not reg(ws)["old"].get("job"), out)
    out = run(ws, "s1", "@SIDE", "@SCOPE s1 | s1.txt")
    # Comment (decision): a side or repeatable script may not claim files at all, so its own refusal can come before the gate's; what the owner's rule needs is that nothing is claimed
    check("a side script claims nothing without a role", "[REFUSED]" in out and unclaimed("s1", out), out)
    out = run(ws, "r1", "@REPEATABLE", "@SCOPE r1 | r1.txt")
    check("nor does a repeatable script", "[REFUSED]" in out and unclaimed("r1", out), out)
    before = queued(ws)
    out = run(ws, "d1", "@DESK", "@DESK --recommend y | x", *edit("d1"), env=agent("d1"))
    check("the desk takes nothing from a chat without a role", GATE in out and queued(ws) == before and not made(ws, "d1"), out)
    head = git(ws, "rev-parse", "HEAD")
    with open(os.path.join(ws, "c1.txt"), "w") as f:
        f.write("c\n")
    out = run(ws, "c1", "@GIT_COMMIT feat: c1", "/c1.txt", "@END_GIT_COMMIT")
    check("a commit without a role is refused", GATE in out and git(ws, "rev-parse", "HEAD") == head, out)
    os.remove(os.path.join(ws, "c1.txt"))
    out = run(ws, "g1", "@GIT_MERGE side")
    check("a merge without a role is refused", GATE in out and git(ws, "rev-parse", "HEAD") == head, out)
    out = run(ws, "k1", "@SPLIT kid | help | | a helper; Decisions: none yet; Left: everything")
    check("@SPLIT without a role is refused", GATE in out and "kid" not in reg(ws), out)
    out = run(ws, "t1", "@TEAM propose ren | rename it", "new apps | worker | claude-code | rename the menu | cli/** | prefetch: none, it is new", "@END_TEAM")
    check("@TEAM propose without a role is refused", GATE in out and team(ws, "ren") is None, out)

    pick = run(ws, "p1", "@ROLE developer")
    out = run(ws, "p1", *edit("p1"))
    check("once a role is picked the same edit applies", GATE not in out and made(ws, "p1"), (pick, out))
    before = queued(ws)
    out = run(ws, "p2", "@ROLE developer", *edit("p2"), env=agent("p2"))
    check("@ROLE in the same script before the edit lets it through to the desk", GATE not in out and len(queued(ws)) == len(before) + 1, out)
    out = run(ws, "p3", *(edit("p3") + ["@ROLE developer"]))
    # Comment (decision): cli-redesign (PM-334, 2026-12-24): @ROLE counts anywhere in the script; what matters is that the role and its description stand in the output before any edit acts
    acts = out.find("[SCOPE] p3 scope set")
    check("@ROLE after the edit in the same script still comes first: the role and its description print before the edit acts", made(ws, "p3") and -1 < out.find("[ROLE] p3") < acts and -1 < out.find("delivers working code") < acts, out)
    out = run(ws, "two", "@ROLE leader+developer")
    check("one session can hold two roles, both described, and keeps its privileges", reg(ws).get("two", {}).get("job") == "leader+developer" and "[ROLE] two picked the role leader+developer" in out and "as leader: " in out and "as developer: delivers working code" in out and reg(ws)["two"].get("roles") in (None, [], ["worker", "advisor"]), (out, who(ws, "two")))
    out = run(ws, "h1", "@ROLE worker")
    check("'worker' is a privilege, not a role: answered with the hint developer, and not recorded", "developer" in out and reg(ws).get("h1", {}).get("job") != "worker", (out, who(ws, "h1")))
    had = who(ws, "l1")
    out = run(ws, "l1", "@ROLE leader")
    now = who(ws, "l1")
    # Comment: 'leader' is a role here with a delivery and an end of its own (team-and-roles.md 1); the privileges the session had stay as they were
    check("'@ROLE leader' records the role, and the session keeps the privileges it had", now["job"] == "leader" and (now["role"], now["roles"]) == (had["role"], had["roles"]) and "[ROLE] l1 picked the role leader" in out, (out, had, now))
    out = run(ws, "n1", "@PROBE /seed.txt | Lines | all")
    check("reads stay open without a role", GATE not in out and "On-Disk Lines" in out, out)
    out = run(ws, "n1", "@MESSAGE p1 | hello | wait none")
    check("messages stay open without a role", GATE not in out and "[SENT]" in out, out)
    # Comment: the duties are the spec's table (1b) as the role's rule prints them; a later prompt's rules print carries them again, which @L1_REFRESH stands in for here
    duty = ("delivers working code", "ends when its tests pass")
    later = run(ws, "p1", "@L1_REFRESH test | High")
    check("the role's duties print after the pick and again in a later rules print", all(d in pick for d in duty) and all(d in later for d in duty), (pick, later))
    check("a name not of the form <area>-<role> gets a footer line suggesting one", re.search(r"\b[\w+]+-developer\b", run(ws, "p1", "@GREP /x/ | in *.txt")) is not None, later)

    # Comment: cli-redesign's own try (PM-315): a session that took 'worker' first must still reach leader, never a dead end; and one with no role reads it in [L1-Role] itself
    run(ws, "h2", "@ROLE worker")
    out = run(ws, "h2", "@ROLE leader")
    check("'@ROLE worker' first and '@ROLE leader' after it ends with the role leader", reg(ws).get("h2", {}).get("job") == "leader" and "[ROLE REFUSED]" not in out, (out, who(ws, "h2")))
    out = run(ws, "q1", "@LIST_DIR /")
    role_line = next((l for l in out.splitlines() if l.startswith("[L1-Role]")), "")
    check("a session without a role is told in [L1-Role] itself that it has none yet", "NO ROLE PICKED YET" in role_line and "@ROLE <name>" in role_line, role_line or out)

    # Comment: the three cases rust-direct could not try live (PM-313)
    run(ws, "l1", "@SPLIT kid2 | build a part | | a member; Decisions: none yet; Left: everything")
    out = run(ws, "kid2", *edit("kid2"))
    check("a team member opened by @SPLIT without a role is refused its first edit", "kid2" in reg(ws) and GATE in out and not made(ws, "kid2"), out)
    run(ws, "q2", "@LIST_DIR /")
    out = run(ws, "p1", "@DELEGATE q2 | p1.txt | finish it")
    after = run(ws, "q2", "@GREP /x/ | in *.txt")
    check("@DELEGATE to a session with no role is refused, and it inherits nothing", "REFUSED] q2 has no role yet" in out and unclaimed("q2", after), (out, after))
    run(ws, "p4", "@ROLE developer")
    name = "the user's y at the terminal changes a picked role in manual chat"
    a = T.at_terminal([sys.executable, HARNESS], ("@WORKSPACE %s\n@SESSION p4 | gate test\n@ROLE qa\n" % ws).encode("utf-8"), [("Press Enter or y to agree", "y")], ENV, timeout=120)
    if T.typed(a, name):
        check(name, a.done and reg(ws).get("p4", {}).get("job") == "qa", (a.out[-1500:], who(ws, "p4")))

    # Comment (decision): the owner (cli-redesign, PM-328, 2026-12-24): the responsibility description appears correctly on the role received, for every way a role arrives: at once, in full, and no other role's shown as its own
    dev, qa = "delivers working code", "delivers findings and the tests"

    def describes(out, role, phrase, other):
        own = re.findall(r"YOUR ROLE is \[([^\]]+)\]", out)
        return bool(own) and set(own) == {role} and phrase in out and other not in out

    def owner_sets(name, role):
        return subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--session-role", name, role], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=ENV).stdout.decode("utf-8", "replace")

    out = run(ws, "rd", "@ROLE developer")
    check("@ROLE by the chat: the developer's description at once, and no other's", describes(out, "developer", dev, qa), out)
    run(ws, "rq", "@LIST_DIR /")
    given = owner_sets("rq", "qa")
    out = run(ws, "rq", "@LIST_DIR /")
    check("the owner's --session-role: the chat's next run shows the qa description, and no other's", describes(out, "qa", qa, dev), (given, out))
    run(ws, "ro", "@LIST_DIR /")
    given = owner_sets("ro", "translator")
    out = run(ws, "ro", "@LIST_DIR /")
    check("a role in the owner's own words shows as its own, and asks the chat to say what it delivers", describes(out, "translator", "@DUTY owes", dev) and qa not in out, (given, out))
    out = run(ws, "rd", "@L1_REFRESH test | High")
    check("after @L1_REFRESH the same description again", describes(out, "developer", dev, qa), out)
    owner_sets("rd", "qa")
    out = run(ws, "rd", "@LIST_DIR /")
    check("after a change the old description is gone and the new one is there", describes(out, "qa", qa, dev), out)
    run(ws, "tk-old", "@LIST_DIR /")
    owner_sets("tk-old", "qa")
    run(ws, "tk-new", "@LIST_DIR /")
    name = "a takeover: the chat that takes over shows the role it took, with its description"
    a = T.at_terminal([sys.executable, HARNESS], ("@WORKSPACE %s\n@SESSION tk-new | gate test\n@TAKEOVER tk-old\n" % ws).encode("utf-8"), [("asks to take over what session", "")], ENV, timeout=120)
    if T.typed(a, name):
        out = a.out + run(ws, "tk-new", "@GREP /x/ | in *.txt")
        check(name, describes(out, "qa", qa, dev), out)
    # Comment: an approved team's member: the leader proposes, the user's y in the desk tab approves, the leader opens the member, and the member's first run shows its role
    run(ws, "tl", "@ROLE leader")
    run(ws, "tl", "@TEAM propose t9 | check it", "new qa9 | qa | claude-code | check the tests | tests/** | prefetch: none, it knows the tests", "@END_TEAM")
    before = queued(ws)
    run(ws, "tl", "@TEAM approve t9", "@DESK --recommend y | as proposed", env=agent("tl"))
    new = [f for f in queued(ws) if f not in before]
    approved = ""
    if new:
        with open(os.path.join(ws, ".git", "terminal-only", "desk", new[0]), encoding="utf-8") as f:
            item = json.load(f)
        p = subprocess.run([sys.executable, HARNESS], input=item.get("script", "").encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=dict(ENV, LLM_HARNESS_DESK_SESSION="tl"))
        approved = p.stdout.decode("utf-8", "replace")
    opened = run(ws, "tl", "@SPLIT qa9 as qa | check the tests | | the approved member; Decisions: none yet; Left: everything")
    out = run(ws, "qa9", "@LIST_DIR /")
    check("an approved team member's first run shows its role's description, and no other's", "[TEAM APPROVED]" in approved and describes(out, "qa", qa, dev), (approved, opened, out))

    # Comment (decision): 2026-12-28: the owner's chat pushed main from the project's other folder: its role there counted as none, a plain git push was refused only after their y, and two requests in one script showed one reason
    wt = ws + "-wt"
    git(ws, "worktree", "add", "-q", "-b", "wtb", wt)
    for name in ("cr", "cx"):
        run(ws, name, "@ROLE qa", env=agent(name))
    out = run(wt, "cr", "@SCOPE cr | cr.txt", env=agent("cr"))
    check("the same chat keeps its role in another checkout of the project", GATE not in out and "keeps the role qa here" in out and not unclaimed("cr", out), out)
    out = run(wt, "cr", "@LIST_DIR /", env=agent("cr"))
    check("and it is said once", "keeps the role" not in out, out)
    out = run(wt, "cx", "@SCOPE cx | cx.txt", env=agent("someone-else"))
    check("another chat under the same session name does not get it", GATE in out and unclaimed("cx", out), out)
    before = queued(ws)
    out = run(ws, "cr", "@DESK --recommend y | x", "@DESK --run git push origin wtb", env=agent("cr"))
    check("a plain git push is refused before the user is asked, with the directive and the folder", queued(ws) == before and "were not asked" in out and "@GIT_PUSH wtb" in out and wt in out, out)
    out = run(ws, "cr", "@DESK --recommend y | x", "@DESK", "@GIT_PUSH wtb", env=agent("cr"))
    check("so is @GIT_PUSH of a branch this folder cannot push", queued(ws) == before and "[REFUSED]" in out and "@WORKSPACE " + wt in out, out)
    run(ws, "cr", "@DESK --recommend y | the first why", "@DESK --run echo one", "@DESK --recommend n | the second why", "@DESK --run echo two", env=agent("cr"))
    whys = {}
    for f in queued(ws):
        if f not in before:
            with open(os.path.join(ws, ".git", "terminal-only", "desk", f), encoding="utf-8") as fh:
                item = json.load(fh)
            whys["one" if "echo one" in item.get("script", "") else "two"] = item.get("recommend")
    check("two requests in one script each show their own recommendation", whys == {"one": {"key": "y", "why": "the first why"}, "two": {"key": "n", "why": "the second why"}}, str(whys))

    # Comment: the runner's stand-in (PM-317): it lets a suite's session through and is never written to its record
    out = run(ws, "sx", *edit("sx"), env=dict(ENV, LLM_HARNESS_ROLE="developer"))
    check("LLM_HARNESS_ROLE stands in for a role and is never recorded", GATE not in out and made(ws, "sx") and not reg(ws).get("sx", {}).get("job"), (out, who(ws, "sx")))
    print("role gate: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
