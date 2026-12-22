# /llm_harness/tests/host_trim_test.py
"""Host trim test: a new turn in a Terminal-Only project adds to Claude Code's local project settings (.claude/settings.local.json) what keeps unusable tools and skill lists out of the chat's context: MCP tools denied and deferred, claude.ai connectors and bundled or synced skills off. The user's own values and rules stay, git ignores the file, a later turn changes nothing, LLM_HARNESS_HOST_TRIM=0 takes back exactly what was added, a file that is not JSON is left alone, and a host with no entry gets nothing. OpenCode gets deny policies for MCP and skills (never plugins, since the guard is one), Codex a marked block in .codex/config.toml, a file git tracks is left alone, and Antigravity gets nothing. Runs the given harness."""
import json, os, subprocess, sys, tempfile
from harness_source import project_dir
MEMORY_DIR = project_dir()

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    " + str(detail)[-1500:])


def project(base, name):
    p = os.path.join(base, name)
    os.makedirs(os.path.join(p, MEMORY_DIR))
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
    deny = d["permissions"]["deny"]
    check("with no settings file yet it is made, with tool search on", d.get("env", {}).get("ENABLE_TOOL_SEARCH") == "true" and deny[0] == "mcp__*", d)
    check("the built-in tools the hook refuses are denied, so their definitions stay out of the context, while the shell the harness call uses stays", all(t in deny for t in ("Read", "Edit", "Write", "Grep", "Glob", "Agent", "WebFetch")) and "PowerShell" not in deny and "EndConversation" not in deny and (("Bash" in deny) == (os.name == "nt")), deny)
    cfg = os.path.join(base, "claudecfg")
    os.makedirs(cfg)
    with open(os.path.join(cfg, "settings.json"), "w") as f:
        json.dump({"enabledPlugins": {"tools@market": True, "off@market": False, "dot.ted@m": True}}, f)
    pl = project(base, "plug")
    turn(pl, home, "claude-code", "p1", {"CLAUDE_CONFIG_DIR": cfg})
    d = json.load(open(os.path.join(pl, ".claude", "settings.local.json")))
    check("Claude Code: the plugins the user switched on are switched off in this project only; one already off, or with a dot in its id, is left alone", d.get("enabledPlugins") == {"tools@market": False}, d)
    bad = project(base, "bad")
    bfile = os.path.join(bad, ".claude", "settings.local.json")
    os.makedirs(os.path.dirname(bfile))
    with open(bfile, "w") as f:
        f.write("{not json")
    out = turn(bad, home, "claude-code", "b1")
    check("a settings file that is not JSON is left untouched", open(bfile).read() == "{not json" and "AGENT TURN" in out, out)
    oc = project(base, "oc")
    ofile = os.path.join(oc, ".opencode", "opencode.json")
    os.makedirs(os.path.dirname(ofile))
    own = {"policies": [{"action": "bash.use", "resource": "*", "effect": "allow"}], "theme": "x"}
    with open(ofile, "w") as f:
        json.dump(own, f)
    out = turn(oc, home, "opencode", "o1")
    d = json.load(open(ofile))
    acts = [(p["action"], p["effect"]) for p in d["policies"]]
    check("OpenCode: MCP servers and skills denied by policy, plugins left alone (the guard is a plugin), the user's own policy and keys kept", "HOST TRIM" in out and ("mcp.use", "deny") in acts and ("skill.use", "deny") in acts and not any(a == "plugin.use" for a, _ in acts) and ("bash.use", "allow") in acts and d.get("theme") == "x", (out, d))
    check("OpenCode: web search and the browser catalog are removed", d.get("websearch") is False and ("browser", "deny") in acts, d)
    turn(oc, home, "opencode", "o2", {"LLM_HARNESS_HOST_TRIM": "0"})
    check("OpenCode: taking it back leaves the user's file as it was", json.load(open(ofile)) == own, open(ofile).read())
    cx = project(base, "cx")
    chome = os.path.join(base, "codexhome")
    os.makedirs(chome)
    with open(os.path.join(chome, "config.toml"), "w") as f:
        f.write('[mcp_servers.github]\ncommand = "x"\n\n[mcp_servers."a.b"]\ncommand = "y"\n')
    cfile = os.path.join(cx, ".codex", "config.toml")
    os.makedirs(os.path.dirname(cfile))
    mine_toml = "[skills]\nfoo = 1\n"
    with open(cfile, "w") as f:
        f.write(mine_toml)
    out = turn(cx, home, "codex", "x1", {"CODEX_HOME": chome})
    text = open(cfile).read()
    import tomllib
    parsed = tomllib.loads(text)
    check("Codex: a marked block turns off apps, plugins and the user's MCP servers, and leaves out the [skills] table the user already has", "HOST TRIM" in out and parsed["apps"]["_default"]["enabled"] is False and parsed["plugins"]["_default"]["enabled"] is False and parsed["mcp_servers"]["github"]["enabled"] is False and "a.b" not in parsed["mcp_servers"] and parsed["skills"] == {"foo": 1}, (out, text))
    check("Codex: web search, view_image, multi-agent, update_plan and request_user_input are off, web_search at the top level", parsed.get("web_search") == "disabled" and parsed["features"] == {"view_image": False, "multi_agent": False} and parsed["tools"]["update_plan"]["enabled"] is False and parsed["tools"]["experimental_request_user_input"]["enabled"] is False and text.index("web_search") < text.index("[skills]"), text)
    out = turn(cx, home, "codex", "x2", {"CODEX_HOME": chome})
    check("Codex: a later turn changes nothing", "HOST TRIM" not in out and open(cfile).read() == text, out)
    turn(cx, home, "codex", "x3", {"CODEX_HOME": chome, "LLM_HARNESS_HOST_TRIM": "0"})
    check("Codex: taking it back removes the block and keeps the user's lines", open(cfile).read() == mine_toml, open(cfile).read())
    tr = project(base, "tracked")
    tfile = os.path.join(tr, ".opencode", "opencode.json")
    os.makedirs(os.path.dirname(tfile))
    with open(tfile, "w") as f:
        f.write('{"theme": "shared"}\n')
    subprocess.run(["git", "-C", tr, "add", ".opencode"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    subprocess.run(["git", "-C", tr, "-c", "user.email=t@t", "-c", "user.name=t", "commit", "-qm", "c"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    out = turn(tr, home, "opencode", "t1")
    out2 = turn(tr, home, "opencode", "t2")
    check("a host file git tracks is left alone, said once", open(tfile).read() == '{"theme": "shared"}\n' and "shared through git" in out and "HOST TRIM" not in out2, (out, out2))
    other = project(base, "other")
    turn(other, home, "antigravity", "c1")
    check("Antigravity has no blanket switch, so it gets nothing", not os.path.exists(os.path.join(other, ".agents")) and not os.path.exists(os.path.join(other, ".claude")))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
