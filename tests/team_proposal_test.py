# /llm_harness/tests/team_proposal_test.py
"""A chat's '@TEAM propose' saves named members where the web page reads them, also from a worktree; '@TEAM approve' shows them in the desk tab, and the user's y never approves members that changed after they were shown."""
import json, os, subprocess, sys, tempfile

ENGINE = os.environ.get("LLM_RUST_BIN", "")
if not os.path.isfile(ENGINE):
    print("SKIP team proposal: set LLM_RUST_BIN to a built llm_harness_engine")
    sys.exit(0)
RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        print("    " + str(detail)[-1500:].replace("\n", "\n    "))


def queued(folder):
    """The scripts waiting in any desk queue under folder that approve a team."""
    found = []
    for d, _, names in os.walk(folder):
        for f in names:
            if "desk" in d and f.endswith(".json"):
                with open(os.path.join(d, f), encoding="utf-8", errors="replace") as h:
                    try:
                        item = json.load(h)
                    except ValueError:
                        continue
                if isinstance(item, dict):
                    found += [v for v in item.values() if isinstance(v, str) and "@TEAM approve" in v and "@SESSION" in v]
    return found


with tempfile.TemporaryDirectory() as base:
    ws, wt = os.path.join(base, "proj"), os.path.join(base, "proj.lead")
    os.mkdir(ws)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
    # Comment: LLM_HARNESS_ROLE stands in for a recorded role, which the role gate asks of @TEAM propose (PM-292); role_gate_test checks the gate itself
    env.update(LLM_HARNESS_ROLE="developer", LLM_HARNESS_HOME=os.path.join(base, "home"), LLM_HARNESS_FETCH="0", LLM_HARNESS_DESK_TEST_TAB="1", LLM_HARNESS_NO_REAL_TABS="1", LLM_HARNESS_DESK_WAIT="1",
               GIT_AUTHOR_NAME="a", GIT_AUTHOR_EMAIL="a@example.com", GIT_COMMITTER_NAME="a", GIT_COMMITTER_EMAIL="a@example.com")
    agent = dict(env, LLM_HARNESS_AGENT="claude-code", LLM_HARNESS_HOST_SESSION="chat-1")
    user = dict(env, LLM_HARNESS_DESK_SESSION="lead")

    def send(text, e):
        return subprocess.run([ENGINE], input=text, cwd=wt, env=e, capture_output=True, text=True, timeout=60).stdout

    def chat(*lines):
        return send("\n".join(("@SESSION lead | plan", "@WORKSPACE " + wt) + lines) + "\n", agent)

    git = lambda *a: subprocess.run(["git"] + list(a), cwd=ws, env=env, check=True, capture_output=True)
    git("init", "-b", "main")
    git("commit", "--allow-empty", "-m", "init")
    git("worktree", "add", "-b", "lead", wt)
    record = os.path.join(ws, ".git", "llm_harness", "team.json")

    out = chat("@HELP TEAM", "@HELP DESK")
    check("@HELP shows the forms of @TEAM and @DESK", "no directive named" not in out and "propose <id> | <request>" in out and "--run <command>" in out, out)
    out = chat("@TEAM propose bare | rename it")
    check("a proposal without members is refused, with the form", "needs its members" in out and "@END_TEAM" in out and not os.path.exists(record), out)
    out = chat("@TEAM propose bad | rename it", "new w1 | developer | claude-code", "@END_TEAM")
    check("a member without an aim is refused", "[TEAM REFUSED] member line" in out and not os.path.exists(record), out)

    out = chat("@TEAM propose ren | rename the folder", "new apps | developer | claude-code | rename the menu and page | cli/**, desk/**", "reuse old-qa | qa | manual | check the tests | tests/** | prefetch: none, it knows the tests", "@END_TEAM")
    check("a member without first reads is refused by name, and one with a reason is not", "[TEAM REFUSED] no first reads for apps:" in out and not os.path.exists(record), out)
    out = chat("@TEAM propose ren | rename the folder", "new apps | developer | claude-code | rename the menu and page | cli/**, desk/** | prefetch: @GREP menu | in cli/**", "reuse old-qa | qa | manual | check the tests | tests/** | prefetch: none, it knows the tests", "@END_TEAM")
    prop = json.load(open(record))["proposals"]["ren"] if os.path.exists(record) else {}
    ms = prop.get("members", [])
    check("a worktree's proposal lands in the main folder's record, open, with aims and files", prop.get("status") == "proposed" and [m["name"] for m in ms] == ["apps", "old-qa"] and ms[0]["aim"] == "rename the menu and page" and ms[0]["files"] == ["cli/**", "desk/**"], out)
    check("the chat is told where the user sees it", "web page shows it" in out and "@TEAM approve ren" in out, out)

    out = chat("@TEAM approve ren", "@DESK --recommend y | the members are as proposed")
    q = queued(base)
    check("the desk tab gets the members with the approval", len(q) == 1 and "new apps | developer | claude-code | rename the menu and page | cli/**, desk/**" in q[0] and "@END_TEAM" in q[0], out + str(q))
    check("nothing is approved before the y", json.load(open(record))["proposals"]["ren"]["status"] == "proposed")

    doc = json.load(open(record))
    doc["proposals"]["ren"]["members"][0]["aim"] = "something else"
    json.dump(doc, open(record, "w"))
    out = send(q[0], user) if q else ""
    check("a y on members changed since is refused", "was changed after" in out and json.load(open(record))["proposals"]["ren"]["status"] == "proposed", out)
    doc["proposals"]["ren"]["members"][0]["aim"] = "rename the menu and page"
    json.dump(doc, open(record, "w"))
    out = send(q[0], user) if q else ""
    check("a y on the shown members approves them and names the next step", "[TEAM APPROVED]" in out and "@SPLIT" in out and json.load(open(record))["proposals"]["ren"]["status"] == "approved", out)

    out = chat("@TEAM propose ren | one more worker", "new apps | developer | claude-code | rename the menu and page | cli/**, desk/**", "new docs-dev | writer | claude-code | write the docs | docs/** | prefetch: @GREP title | in docs/**", "@END_TEAM")
    props = json.load(open(record))["proposals"]
    grown = props.get("ren-2", {})
    check("growing an approved team is a review of its own, with only the added member", grown.get("status") == "proposed" and [m["name"] for m in grown.get("members", [])] == ["docs-dev"] and grown.get("extends") == "ren", out)
    check("the approved team stays approved while the addition waits", props["ren"]["status"] == "approved" and [m["name"] for m in props["ren"]["members"]] == ["apps", "old-qa"], props)
    check("the review names the team it adds to and who is in it", "adds to the approved team 'ren'" in out and "apps, old-qa" in out and "@TEAM approve ren-2" in out, out)
    out = chat("@TEAM drop ren | apps") + chat("@TEAM swap ren | apps | reuse")
    check("a leader cannot change an approved team without the user", out.count("[TEAM REFUSED] 'ren' is approved as it stands") == 2 and json.load(open(record))["proposals"]["ren"] == props["ren"], out)

print("team proposal: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
