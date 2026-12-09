# /llm_harness/tests/host_trim_test.py
"""Host trim test: a new turn in a Terminal-Only project adds to Claude Code's local project settings (.claude/settings.local.json) what keeps unusable tools and skill lists out of the chat's context: MCP tools denied and deferred, claude.ai connectors and bundled or synced skills off. The user's own values and rules stay, git ignores the file, a later turn changes nothing, LLM_HARNESS_HOST_TRIM=0 takes back exactly what was added, a file that is not JSON is left alone, and a host with no entry gets nothing. Runs the given harness."""
import json, os, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    " + str(detail)[-1500:])


def project(base, name):
    p = os.path.join(base, name)
    os.makedirs(os.path.join(p, ".llm_harness"))
    subprocess.run(["git", "init", "-q", p], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    return p


def turn(proj, home, agent, ev, extra=None):
    env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE_SESSION", "CODEX_", "OPENCODE_"))}
    env.update(LLM_HARNESS_HOME=home, LLM_HARNESS_AGENT=agent, LLM_HARNESS_HOST_SESSION="host-1")
    env.update(extra or {})
    p = subprocess.run([sys.executable, HARNESS, "--workspace", proj, "--new-turn", ev], cwd=proj, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
    return p.stdout.decode("utf-8", "replace")


def main():
    base = os.path.realpath(tempfile.mkdtemp(prefix="harness-trim-"))
    home = os.path.join(base, "home")
    os.makedirs(home)
    proj = project(base, "proj")
    sfile = os.path.join(proj, ".claude", "settings.local.json")
    os.makedirs(os.path.dirname(sfile))
    mine = {"env": {"ENABLE_TOOL_SEARCH": "auto"}, "permissions": {"deny": ["Bash(rm:*)"]}, "other": 1}
    with open(sfile, "w") as f:
        json.dump(mine, f)
    out = turn(proj, home, "claude-code", "e1")
    d = json.load(open(sfile))
    check("a new turn in a Terminal-Only project trims Claude Code: MCP tools denied, connectors and bundled and synced skills off", "AGENT TURN" in out and "HOST TRIM" in out and "mcp__*" in d["permissions"]["deny"] and d.get("disableClaudeAiConnectors") is True and d.get("disableBundledSkills") is True and d.get("syncClaudeAiSkills") is False and d.get("syncClaudeAiPlugins") is False, (out, d))
    check("the user's own settings stay: their tool-search value, their deny rule, other keys", d["env"]["ENABLE_TOOL_SEARCH"] == "auto" and "Bash(rm:*)" in d["permissions"]["deny"] and d.get("other") == 1, d)
    excl = os.path.join(proj, ".git", "info", "exclude")
    check("git ignores the local settings file", os.path.isfile(excl) and "/.claude/settings.local.json" in open(excl).read().split("\n"))
    out = turn(proj, home, "claude-code", "e2")
    check("a later turn changes nothing and says nothing", "HOST TRIM" not in out and json.load(open(sfile)) == d, out)
    out = turn(proj, home, "claude-code", "e3", {"LLM_HARNESS_HOST_TRIM": "0"})
    check("LLM_HARNESS_HOST_TRIM=0 takes back exactly what was added", "taken back" in out and json.load(open(sfile)) == mine, (out, open(sfile).read()))
    fresh = project(base, "fresh")
    turn(fresh, home, "claude-code", "f1")
    d = json.load(open(os.path.join(fresh, ".claude", "settings.local.json")))
    check("with no settings file yet it is made, with tool search on", d.get("env", {}).get("ENABLE_TOOL_SEARCH") == "true" and d["permissions"]["deny"] == ["mcp__*"], d)
    bad = project(base, "bad")
    bfile = os.path.join(bad, ".claude", "settings.local.json")
    os.makedirs(os.path.dirname(bfile))
    with open(bfile, "w") as f:
        f.write("{not json")
    out = turn(bad, home, "claude-code", "b1")
    check("a settings file that is not JSON is left untouched", open(bfile).read() == "{not json" and "AGENT TURN" in out, out)
    other = project(base, "other")
    turn(other, home, "codex", "c1")
    check("a host with no trim entry gets nothing", not os.path.exists(os.path.join(other, ".claude")))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
