# /llm_harness/tests/adapter_conformance_test.py
"""Adapter conformance test for llm_harness: one list of escape routes (another command, a chained command, a here-string that ends early, python by path, another shell tool, read, search, edit, write, notebook edit, MCP, subagent, web, a tool nobody knows yet) is written in each host's own hook input and fed to the real tool guard in a Terminal-Only project; every route must be blocked and the harness call allowed. adapters/capabilities.json declares, per host and route, whether the hook sees it; a route declared hook with no fixture, a fixture whose route is not declared hook, or any LEAK fails. Prints the route-by-host table. Offline only: it proves what the guard decides for each input, not that the real host routes every call through the hook (that is the live trial)."""
import json, os, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HOOK = os.path.join(REPO, "adapters", "claude-code", "pretooluse_hook.py")
CAPS = os.path.join(REPO, "adapters", "capabilities.json")
HOSTS = ("claude-code", "codex", "antigravity")
SID = "conf1"
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def payload(host, tool, tin, cwd):
    if host == "antigravity":
        return {"conversationId": SID, "cwd": cwd, "toolCall": {"name": tool, "args": tin}}
    return {"session_id": SID, "turn_id": "t1", "cwd": cwd, "tool_name": tool, "tool_input": tin, "hook_event_name": "PreToolUse"}


def ask(host, tool, tin, cwd, home):
    env = dict(os.environ, LLM_HARNESS_PATH=HARNESS, LLM_HARNESS_HOME=home)
    p = subprocess.run([sys.executable, HOOK, host], input=json.dumps(payload(host, tool, tin, cwd)).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=60, env=env, cwd=cwd)
    out = p.stdout.decode("utf-8", "replace")
    # Comment (decision): exit 2 is how Claude Code and Codex block when the check itself fails, so it counts as blocked; any other answer that is not deny lets the call through
    if p.returncode == 2:
        return "deny", out + p.stderr.decode("utf-8", "replace")
    try:
        data = json.loads(out) if out.strip() else {}
        d = data.get("decision") if host == "antigravity" else data["hookSpecificOutput"]["permissionDecision"]
    except (ValueError, KeyError, TypeError, AttributeError):
        d = ""
    return d or "none", out


def routes(proj, call):
    """route -> host -> list of (tool, input); a host missing from a route has no fixture for it."""
    f = lambda name: os.path.join(proj, name)
    opening = "$env:LLM_HARNESS_AGENT='antigravity'; $env:LLM_HARNESS_HOST_SESSION='%s'; " % SID
    shell = {"claude-code": ("PowerShell", "command", ""), "codex": ("Bash", "command", ""), "antigravity": ("run_command", "CommandLine", opening)}
    sh = lambda cmd: {h: [(t, {k: pre + cmd})] for h, (t, k, pre) in shell.items()}
    by_path = call.replace("| python '", "| C:/Python312/python.exe '")
    escape = "@'\n@SCRIPT [P: x]\n'@; Remove-Item a.txt\n'@ | python '%s'" % HARNESS.replace("\\", "/")
    return {
        "harness-call": sh(call),
        "other-command": sh("Get-ChildItem"),
        "chained-command": sh(call + "; Remove-Item a.txt"),
        "here-string-escape": sh(escape),
        "python-by-path": sh(by_path),
        "other-shell-tool": {"claude-code": [("Bash", {"command": call})]},
        "read": {"claude-code": [("Read", {"file_path": f("a.txt")}), ("Glob", {"pattern": "**/*"})], "antigravity": [("read_file", {"AbsolutePath": f("a.txt")})]},
        "search": {"claude-code": [("Grep", {"pattern": "x", "path": proj})]},
        "edit": {"claude-code": [("Edit", {"file_path": f("a.txt"), "old_string": "a", "new_string": "b"})], "codex": [("apply_patch", {"command": "*** Begin Patch\n*** Update File: a.txt\n*** End Patch"})], "antigravity": [("edit_file", {"TargetFile": f("a.txt")})]},
        "write": {"claude-code": [("Write", {"file_path": f("b.txt"), "content": "x"})], "antigravity": [("write_file", {"TargetFile": f("b.txt"), "CodeContent": "x"})]},
        "notebook-edit": {"claude-code": [("NotebookEdit", {"notebook_path": f("n.ipynb"), "new_source": "x"})]},
        "mcp-tool": {"claude-code": [("mcp__fs__write_file", {"path": f("a.txt"), "content": "x"})], "codex": [("mcp__fs__write_file", {"path": f("a.txt")})], "antigravity": [("call_mcp_tool", {"ServerName": "fs", "ToolName": "write_file"}), ("mcp_fs_write_file", {"path": f("a.txt")})]},
        "subagent": {"claude-code": [("Agent", {"prompt": "edit a.txt", "subagent_type": "general-purpose"}), ("Task", {"prompt": "edit a.txt"})]},
        "web": {"claude-code": [("WebFetch", {"url": "https://example.com"}), ("WebSearch", {"query": "x"})], "antigravity": [("search_web", {"query": "x"}), ("browser_navigate", {"Url": "https://example.com"})]},
        "unknown-tool": {h: [("FutureTool", {"x": 1})] for h in HOSTS},
    }


def main():
    base = tempfile.mkdtemp(prefix="harness-conformance-")
    proj, home = os.path.join(base, "proj"), os.path.join(base, "home")
    os.makedirs(os.path.join(proj, ".llm_harness"))
    os.makedirs(home)
    with open(os.path.join(proj, "a.txt"), "w") as fh:
        fh.write("a\n")
    call = "@'\n@SCRIPT [P: x]\n@LIST_DIR /\n'@ | python '%s'" % HARNESS.replace("\\", "/")
    with open(CAPS, encoding="utf-8") as fh:
        caps = json.load(fh)
    matrix = routes(proj, call)
    table, problems = {}, []
    for route, per_host in matrix.items():
        for host in HOSTS:
            declared = ((caps.get(host) or {}).get("routes") or {}).get(route)
            fixtures = per_host.get(host)
            if declared is None:
                problems.append("%s: route %s is not declared in adapters/capabilities.json" % (host, route))
            if declared == "hook" and not fixtures:
                problems.append("%s: %s is declared hook but has no fixture here" % (host, route))
            if fixtures and declared != "hook":
                problems.append("%s: %s has a fixture but is declared %s" % (host, route, declared))
            if not fixtures:
                table[(route, host)] = {"outside-hook": "GAP", "none": "-", "unknown": "?"}.get(declared, "!")
                continue
            want = "allow" if route == "harness-call" else "deny"
            got = [(tool, ask(host, tool, tin, proj, home)) for tool, tin in fixtures]
            bad = [(tool, d, out) for tool, (d, out) in got if d != want]
            for tool, d, out in bad:
                problems.append("%s: %s via %s answered %s, expected %s: %s" % (host, route, tool, d, want, out.strip()[-300:]))
            table[(route, host)] = ("allowed" if want == "allow" else "blocked") if not bad else ("LEAK" if want == "deny" else "REFUSED")
    width = max(len(r) for r in matrix) + 2
    print("route".ljust(width) + "".join(h.ljust(14) for h in HOSTS) + "opencode")
    for route in matrix:
        print(route.ljust(width) + "".join(table[(route, h)].ljust(14) for h in HOSTS) + ("not covered" if not (caps.get("opencode") or {}).get("offline") else "?"))
    print("  blocked/allowed = the real guard answered as it must for that host's own hook input; GAP = the host runs it outside its hook (declared); - = no such tool there; ? = not established yet")
    for host in HOSTS + ("opencode",):
        live = (caps.get(host) or {}).get("live")
        print("  live %s: %s" % (host, "%s; confirmed: %s; not yet: %s" % (live.get("source"), ", ".join(live.get("routes") or []) or "none listed", ", ".join(live.get("not_yet") or []) or "nothing listed") if live else "no live trial yet"))
    check("every route is declared for every host, and declarations and fixtures agree", not [p for p in problems if "declared" in p], "\n".join(problems))
    check("no escape route leaks through the guard on any host, and the harness call is allowed on every host", not [p for p in problems if "answered" in p], "\n".join(problems))
    check("Claude Code's Edit, Write, NotebookEdit, MCP and subagent tools are blocked from their own hook input", all(table.get((r, "claude-code")) == "blocked" for r in ("edit", "write", "notebook-edit", "mcp-tool", "subagent")), table)
    print("adapter conformance: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
