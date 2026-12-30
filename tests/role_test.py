# /llm_harness/tests/role_test.py
"""Roles: workflow_commands.txt defines them (worker, advisor, leader); @ROLE list describes them; a session with none is a worker and its [L1-Role] says so and names the others; @ROLE <name> picks one once and the rules print then carries only that definition; a change is refused with the user's --session-role to send, which changes it; '@SPLIT <name> as <role>' gives a new session its role and enforces the role's limits; a stored 'guide' reads as advisor."""
import json, os, re, subprocess, sys, tempfile
from harness_source import project_dir
MEMORY_DIR = project_dir()

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
# Comment (decision): every check runs the program except the limit parser (limit_paths, outside_paths) and the grant matrix with agent_mode replaced (role_grant_problem); those load harness.py only when it is the program under test
if os.path.basename(HARNESS) == "harness.py":
    sys.path.insert(0, os.path.dirname(HARNESS))
    import harness as hh  # noqa: E402
else:
    hh = None

RESULTS = []
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "CLAUDE_CODE", "CODEX", "OPENCODE"))}


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def run(ws, session, *lines):
    text = "\n".join(["@WORKSPACE " + ws, "@SESSION %s | role test" % session] + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def reg(ws):
    with open(os.path.join(ws, MEMORY_DIR, "sessions.json"), encoding="utf-8") as f:
        return json.load(f)


def main():
    ws = tempfile.mkdtemp(prefix="harness-role-")
    out = run(ws, "alpha", "@ROLE list")
    listed = out[out.find("[ROLES]"):]
    roles = dict(re.findall(r"^\s{4}(worker|advisor|leader)(?: \(([^)]*)\))?:", listed, re.M))
    check("workflow_commands.txt defines 3 primitives: worker, advisor (one per territory; no files; without l1-debug, l1-git gate), leader (no files; no reads)", list(roles) == ["worker", "advisor", "leader"] and "one per territory" in roles["advisor"] and "no files" in roles["advisor"] and "without l1-debug" in roles["advisor"] and "no reads" in roles["leader"], (roles, listed[:1500]))
    # Comment: a session stored with the old 'guide' role is read as an advisor; one with no role shows as a worker in the tree
    wsg = tempfile.mkdtemp(prefix="harness-role-guide-")
    run(wsg, "plain", "@LIST_DIR /")
    sessions = reg(wsg)
    sessions["g"] = {"aim": "old guide", "role": "guide"}
    with open(os.path.join(wsg, MEMORY_DIR, "sessions.json"), "w", encoding="utf-8") as f:
        json.dump(sessions, f)
    guide = run(wsg, "g", "@LIST_DIR /")
    tree = run(wsg, "plain", "@SESSIONS tree")
    check("a stored 'guide' reads as advisor, and no role is a worker", re.search(r"=== THIS SESSION: g \| aim: role test \| (role: [^|]+|NO ROLE: [^|]+) \| may: advisor", guide) and re.search(r"[|`]- plain  \w+  \[worker\]", tree), (guide[-1500:], tree[tree.find("SESSION TREE"):][:800]))
    # Comment (constraint): the same script again would be a replay, so the first @ROLE list's output serves these checks too
    check("@ROLE list describes each role with its limits", "[ROLES]" in out and "advisor (one per territory; no files; without l1-debug, l1-git gate):" in out and "    leader (no files; no reads; without l1-debug, l1-script, l1-git gate):" in out and "lens qa = advisor+worker" in out, out[:2500])
    check("a session with no role is told its default role set [worker+advisor] and how to narrow it", "[L1-Role] default role set [worker+advisor]" in out and "@ROLE" in out, out[-3000:])
    out = run(ws, "alpha", "@ROLE leader")
    check("@ROLE picks a role", "[ROLE] alpha now holds [leader]" in out and reg(ws)["alpha"].get("role") == "leader", out[:1500])
    out = run(ws, "alpha", "@L1_REFRESH test | High")
    check("the rules print then carries that role's definition, and no other's", "[L1-Role] you hold [leader]" in out and "default role set" not in out and "read-only epistemic role" not in out, out[-3000:])
    out = run(ws, "alpha", "@ROLE advisor")
    check("changing a picked role is refused, with the user's command to send", "[ROLE REFUSED] alpha picked [leader] earlier" in out and "'@DESK --session-role alpha advisor'" in out and reg(ws)["alpha"]["role"] == "leader", out[:1500])
    cli = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--session-role", "alpha", "advisor"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=ENV).stdout.decode("utf-8", "replace")
    check("the user's --session-role changes it", "SESSION ROLE: alpha now holds [advisor] (it held [leader])" in cli and reg(ws)["alpha"]["role"] == "advisor", cli)
    bad = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--session-role", "alpha", "boss"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=ENV).stdout.decode("utf-8", "replace")
    # Comment (decision): cli-redesign, PM-221 (2026-12-23): a role name the harness does not define is the user's own word for the job, as role_duty tests: it is taken and the privileges stay as they were (harness.py, the frozen reference, still refuses it)
    check("a role in the user's own words is taken and its privileges stay", "alpha is now 'boss', a role in your own words; its privileges stay [advisor]" in bad and reg(ws)["alpha"].get("job") == "boss" and reg(ws)["alpha"]["role"] == "advisor", (bad, reg(ws)["alpha"]))
    out = run(ws, "alpha", "@SPLIT helper as leader | help with the swarm | | the swarm needs a leader; Decisions: none yet; Left: everything")
    check("@SPLIT <name> as <role> gives the new session its role", reg(ws).get("helper", {}).get("role") == "leader" and reg(ws)["helper"].get("unclaimed"), out[:2000])
    out = run(ws, "alpha", "@SPLIT second as advisor | plan | | another planner; Decisions: none yet; Left: everything")
    check("a split refuses a role whose limit another session holds", "[SESSION REFUSED] second was not created: alpha is already the project's advisor (one per project)" in out and "second" not in reg(ws), out[:2000])
    ws2 = tempfile.mkdtemp(prefix="harness-role-leader-")
    with open(os.path.join(ws2, "a.py"), "w") as f:
        f.write("x = 1\n")
    run(ws2, "coder", "@SCOPE code | a.py")
    out = run(ws2, "coder", "@ROLE leader")
    check("a session holding files cannot become the leader", "[ROLE REFUSED] coder holds files (/a.py), and the leader holds none" in out, out[:1500])
    run(ws2, "boss", "@ROLE leader")
    out = run(ws2, "boss", "@SCOPE fix | a.py")
    check("the leader claims no files, so it changes none", "claims no files" in out and not (reg(ws2)["boss"].get("scope") or {}).get("paths"), out[:1500])
    out = run(ws2, "coder", "@DELEGATE coder2 | a.py | x", "@DELEGATE boss | a.py | fix it")
    check("work cannot be handed to the leader", "[DELEGATE REFUSED] session boss holds [leader], which holds no files" in out, out[:2000])
    out = run(ws2, "boss", "@L1_REFRESH test | High")
    check("the leader's rules print leaves out the rules for changing work", "[L1-Role] you hold [leader]" in out and "\n[L1-Debug]" not in out and "\n[L1-Script]" not in out and "\n[L1-Scope]" in out, out[-3000:])
    if hh is None:
        print("SKIP limits read as folders: none, no files, docs/ only, only <folders> (in-process: limit_paths; needs harness.py)")
        print("SKIP a path or glob outside a role's folders is outside them (in-process: outside_paths; needs harness.py)")
    else:
        check("limits read as folders: none, no files, docs/ only, only <folders>", hh.limit_paths("") is None and hh.limit_paths("no files; without l1-debug") == [] and hh.limit_paths("one per project; docs/ only") == ["docs/"] and hh.limit_paths("only tests/, docs/") == ["tests/", "docs/"], "")
        outside = hh.outside_paths(["tests/a_test.py", "tests", "src/a.py", "**/*.py"], ["tests/", "docs/"])
        check("a path or glob outside a role's folders is outside them", outside == ["src/a.py", "**/*.py"], outside)
    lenses = {n: (r.split("+")[0], t.split(";")[0]) for n, r, t in re.findall(r"^\s{4}lens (\w+) = ([\w+]+) \(([^)]*)\):", listed, re.M)}
    four = {k: lenses.get(k) for k in ("qa", "ba", "architect", "pm")}
    check("workflow_commands.txt defines the qa, ba, architect and pm lenses on the 3 primitives", four == {"qa": ("advisor", "testing"), "ba": ("advisor", "planning"), "architect": ("advisor", "review"), "pm": ("leader", "planning")}, (lenses, [l for l in listed.splitlines() if "lens " in l][:8]))
    ws3 = tempfile.mkdtemp(prefix="harness-role-qa-")
    for p in ("tests/t_test.py", "src/a.py"):
        os.makedirs(os.path.dirname(os.path.join(ws3, p)), exist_ok=True)
        with open(os.path.join(ws3, p), "w") as f:
            f.write("x = 1\n")
    run(ws3, "lead", "@SCOPE work | src/a.py, tests/t_test.py")
    out = run(ws3, "lead", "@SPLIT checker as qa | test it | src/a.py | qa brief; Decisions: none yet; Left: the tests")
    check("a split refuses to hand product code to the qa", "[SESSION REFUSED] checker was not created" in out and "checker" not in reg(ws3), out[:2000])
    out = run(ws3, "lead", "@SPLIT checker as qa | test it | tests/t_test.py | qa brief; Decisions: none yet; Left: the tests")
    check("a split hands tests to the qa", reg(ws3).get("checker", {}).get("lens") == "qa" and reg(ws3).get("checker", {}).get("roles") == ["advisor", "worker"] and "tests/t_test.py" in json.dumps(reg(ws3).get("checker")), out[:2000])
    out = run(ws3, "lead", "@SPLIT thinker as ba | settle the invite rules | | ba brief; Decisions: none yet; Left: the requirements")
    check("a split as a lens gives the session that lens's role", reg(ws3).get("thinker", {}).get("role") == "advisor", out[:2000])
    out = run(ws3, "lead", "@SESSIONS tree")
    page_path = os.path.join(ws3, MEMORY_DIR, "session_tree.html")
    page = open(page_path, encoding="utf-8").read() if os.path.exists(page_path) else ""
    check("@SESSIONS tree draws the goal line, then each split under the session that split it off, with status, roles, age, files and aim", "goal: " in out and re.search(r"`- lead  \w+  \[worker\]  \S+  1 file  role test  \(this chat\)", out) and re.search(r"\n\s+   [|`]- thinker  idle  \[advisor, worker\]  \S+  0 files  settle the invite rules", out) and re.search(r"\n\s+   [|`]- checker  idle  \[advisor, worker\]  \S+  1 file  test it", out) and "session_tree.html" in out, out[out.find("SESSION TREE"):][:1500])
    data_path = os.path.join(ws3, MEMORY_DIR, "session_tree_data.js")
    data = open(data_path, encoding="utf-8").read() if os.path.exists(data_path) else ""
    check("each registry save rewrites the page's data beside it", "checker" in data and "thinker" in data and '"advisor"' in data and data.startswith("treeData("), data[:1500])
    # Comment: a registry written as earlier runs would have left it (a creator that ended, a loop of creators), then drawn by @SESSIONS tree and its page
    ws6 = tempfile.mkdtemp(prefix="harness-role-tree-")
    run(ws6, "viewer", "@LIST_DIR /")
    # Comment (decision): owner 2026-12-29 (docs/specs/team-and-roles.md 1f): kid has a chat of its own, so it stands under the owner; part has none and stays under root, which set both up
    fake = {"root": {"aim": "a <b>", "last_active": 3}, "part": {"aim": "d", "created_by": "root", "last_active": 2.5}, "kid": {"aim": "b", "created_by": "root", "role": "qa", "last_active": 2, "link": "https://example.com/c/1"}, "orphan": {"aim": "c", "created_by": "gone", "last_active": 1}, "x": {"created_by": "y"}, "y": {"created_by": "x"}}
    sessions = reg(ws6)
    sessions.update(fake)
    with open(os.path.join(ws6, MEMORY_DIR, "sessions.json"), "w", encoding="utf-8") as f:
        json.dump(sessions, f)
    out = run(ws6, "viewer", "@SESSIONS tree")
    drawn = [(len(ind) // 3, n) for ind, n in re.findall(r"^  ((?:[| ]  )*)[|`]- (\S+)  ", out, re.M) if n != "viewer"]
    orphan = run(ws6, "viewer", "@SESSIONS tree orphan")
    check("the tree hangs a split under its creator, a chat the owner talks to under them, roots one whose creator ended, and survives a loop of creators", drawn == [(0, "root"), (1, "part"), (0, "kid"), (0, "orphan"), (0, "x"), (1, "y")] and "gone" in orphan, (drawn, orphan[:1200]))
    page = open(os.path.join(ws6, MEMORY_DIR, "session_tree.html"), encoding="utf-8").read()
    js = open(os.path.join(ws6, MEMORY_DIR, "session_tree_data.js"), encoding="utf-8").read()
    check("the page holds no data and reads it live, with no reload", page == open(page_path, encoding="utf-8").read() and "session_tree_data.js" in page and "http-equiv" not in page and "setInterval(poll,2000)" in page, page[-800:])
    check("the data carries the chat address and escapes text", "https://example.com/c/1" in js and "a \\u003cb>" in js and "a <b>" not in js, js[:800])
    ws4 = tempfile.mkdtemp(prefix="harness-role-territory-")
    for p in ("src/ui/a.py", "src/api/b.py"):
        os.makedirs(os.path.dirname(os.path.join(ws4, p)), exist_ok=True)
        with open(os.path.join(ws4, p), "w") as f:
            f.write("x = 1\n")
    run(ws4, "root", "@SCOPE work | src/ui/a.py, src/api/b.py")
    out = run(ws4, "root", "@SPLIT ui-ba as ba on src/ui/**, tests/ui/** | settle the ui | | ba brief; Decisions: none yet; Left: all")
    check("a split as an advisor on globs gives it that territory", reg(ws4).get("ui-ba", {}).get("territory") == ["src/ui/**", "tests/ui/**"] and reg(ws4)["ui-ba"].get("role") == "advisor", out[:2000])
    out = run(ws4, "root", "@SPLIT api-ba as advisor on src/api/** | settle the api | | ba brief; Decisions: none yet; Left: all")
    check("a second advisor on a territory that does not overlap is allowed", reg(ws4).get("api-ba", {}).get("territory") == ["src/api/**"], out[:2000])
    out = run(ws4, "root", "@SPLIT ui-ba2 as advisor on src/ui/game/** | x | | ba brief; Decisions: none yet; Left: all")
    check("an advisor whose territory overlaps another's is refused", "[SESSION REFUSED] ui-ba2 was not created: ui-ba is already the advisor of src/ui/**, tests/ui/** (one per territory)" in out and "ui-ba2" not in reg(ws4), out[:2000])
    out = run(ws4, "root", "@SPLIT whole as advisor | x | | ba brief; Decisions: none yet; Left: all")
    check("an advisor of the whole project overlaps every territory", "[SESSION REFUSED] whole was not created" in out and "whole" not in reg(ws4), out[:2000])
    out = run(ws4, "root", "@SPLIT dev as worker on tests/** | x | | worker brief; Decisions: none yet; Left: all")
    check("a role without advisor takes no territory", "[SESSION REFUSED] dev was not created: the worker takes no territory" in out, out[:2000])
    run(ws4, "root", "@SPLIT ui-dev | build the ui | src/ui/a.py | dev brief; Decisions: none yet; Left: all")
    out = run(ws4, "ui-dev", "@LIST_DIR /")
    check("a worker's footer names the advisor whose territory covers its files, and its parent first", "ADVISOR: ui-ba keeps the direction of src/ui/**, tests/ui/**" in out and "SPLIT FROM root" in out, out[-3000:])
    out = run(ws4, "root", "@LIST_DIR /")
    check("the parent hears the advisor of the files it kept, and has no parent line", "ADVISOR: api-ba keeps the direction of src/api/**" in out and "SPLIT FROM" not in out, out[-3000:])
    out = run(ws4, "root", "@SESSIONS tree ui-ba")
    check("@SESSIONS tree <name> shows one session in full, its territory too", "session: ui-ba" in out and "advises src/ui/**, tests/ui/**" in out and "split off by: root" in out and "roles: advisor" in out, out[:3000])
    run(ws4, "root", "@SPLIT dev2 | help | | dev brief; Decisions: none yet; Left: all")
    run(ws4, "root", "@DELEGATE ui-dev | src/api/b.py | wire the api")
    run(ws4, "ui-dev", "@DELEGATE dev2 | src/api/b.py | you take the api")
    card_from = run(ws4, "root", "@SESSIONS tree ui-dev")
    card_to = run(ws4, "root", "@SESSIONS tree dev2")
    check("a file handed on by the session it was handed to leaves that session, so it sits in one card", "src/api/b.py" not in card_from.split("=== THIS SESSION")[0] and "src/api/b.py" in card_to.split("=== THIS SESSION")[0], (card_from[:1200], card_to[:1200]))
    ws5 = tempfile.mkdtemp(prefix="harness-role-loose-")
    with open(os.path.join(ws5, "a.py"), "w") as f:
        f.write("x = 1\n")
    run(ws5, "coder", "@SCOPE code | a.py")
    run(ws5, "plain", "@LIST_DIR /")
    cli = subprocess.run([sys.executable, HARNESS, "--workspace", ws5, "--session-role", "plain", "ba"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=ENV).stdout.decode("utf-8", "replace")
    check("the user's --session-role takes a lens name and gives its role", "SESSION ROLE: plain now holds [advisor+worker]" in cli and reg(ws5)["plain"]["role"] == "advisor" and reg(ws5)["plain"]["worker_limit"] == ["docs/prototypes/", "docs/specs/"], cli)
    run(ws5, "boss", "@ROLE leader")
    out = run(ws5, "boss", "@BORROW coder")
    check("a leader cannot borrow work, since it holds no files", "[BORROW REFUSED] this session holds [leader]" in out and "a.py" in str(reg(ws5)["coder"].get("scope")), out[:2000])
    out = run(ws5, "plain", "@BORROW coder")
    check("a ba cannot borrow code outside docs/", "[BORROW REFUSED] this session holds [advisor+worker]" in out and "/a.py" in out, out[:2000])
    if hh is None:
        print("SKIP a run the user started may give any role (in-process: role_grant_problem; needs harness.py)")
        print("SKIP in a chat anyone spawns a worker, only a leader gives another role, and no chat makes itself the leader (in-process: role_grant_problem with agent_mode replaced; needs harness.py)")
        print("roles: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
        sys.exit(0 if all(RESULTS) else 1)
    reg5 = {"w": {"role": "worker"}, "lead": {"role": "leader"}}
    check("a run the user started may give any role", not hh.role_grant_problem(reg5, "w", "advisor") and not hh.role_grant_problem(reg5, "w", "leader", own=True), "")
    real = hh.agent_mode
    hh.agent_mode = lambda: True
    try:
        check("in a chat anyone spawns a worker, only a leader gives another role, and no chat makes itself the leader",
              not hh.role_grant_problem(reg5, "w", "worker") and "only a leader" in hh.role_grant_problem(reg5, "w", "advisor") and not hh.role_grant_problem(reg5, "lead", "advisor") and not hh.role_grant_problem(reg5, "lead", "leader") and "the user's" in hh.role_grant_problem(reg5, "w", "leader", own=True) and not hh.role_grant_problem(reg5, "w", "advisor", own=True), "")
    finally:
        hh.agent_mode = real
    print("roles: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
