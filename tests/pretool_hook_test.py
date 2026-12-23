# /llm_harness/tests/pretool_hook_test.py
"""PreToolUse-hook test for the Claude Code auto-shell adapter: silent in an ordinary folder; in a Terminal-Only project it allows only the harness call (one here-string piped into python and the installed harness.py) and denies other tools, other commands, a here-string that ends early and python given by path; the harness install folder is not a project."""
import json, os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
HOOK = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "adapters", "claude-code", "pretooluse_hook.py")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def hook(cwd, tool, command=None, file_path="x.txt"):
    env = dict(os.environ, LLM_HARNESS_PATH=HARNESS)
    payload = {"cwd": cwd, "tool_name": tool, "tool_input": {"command": command} if command is not None else {"file_path": file_path}, "hook_event_name": "PreToolUse"}
    p = subprocess.run([sys.executable, HOOK], input=json.dumps(payload).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=60, env=env, cwd=payload["cwd"])
    out = p.stdout.decode("utf-8", "replace")
    try:
        decision = json.loads(out)["hookSpecificOutput"]["permissionDecision"]
    except (ValueError, KeyError, TypeError):
        decision = ""
    return p.returncode, out, decision


def main():
    base = tempfile.mkdtemp(prefix="harness-pretool-")
    plain, proj, inst = (os.path.join(base, n) for n in ("plain", "proj", "inst"))
    os.makedirs(plain)
    os.makedirs(os.path.join(proj, ".llm_harness"))
    os.makedirs(os.path.join(inst, ".llm_harness"))
    open(os.path.join(inst, ".llm_harness", "harness.py"), "w").close()
    call = "@'\n@SCRIPT [P: x]\n@LIST_DIR /\n'@ | python '%s'" % HARNESS.replace("\\", "/")
    code, out, d = hook(plain, "Read")
    check("an ordinary folder gets no answer at all, so Claude Code behaves as usual", code == 0 and not out.strip(), out)
    code, out, d = hook(proj, "PowerShell", call)
    check("in a Terminal-Only project the harness call is allowed", d == "allow", out)
    newproj = os.path.join(base, "newproj")
    os.makedirs(os.path.join(newproj, ".terminal-only"))
    code, out, d = hook(newproj, "PowerShell", call)
    check("a project whose memory folder has the new name (.terminal-only) is a Terminal-Only project too", d == "allow", out)
    code, out, d = hook(proj, "Read")
    check("in a Terminal-Only project the Read tool is denied", d == "deny" and "harness script" in out, out)
    renamed = os.path.join(base, "renamed")
    os.makedirs(os.path.join(renamed, ".terminal-only"))
    code, out, d = hook(renamed, "Read")
    check("a project whose memory folder has the new name .terminal-only is guarded the same way", d == "deny" and "harness script" in out, out)
    code, out, d = hook(proj, "PowerShell", "Get-ChildItem")
    check("another PowerShell command is denied", d == "deny", out)
    smuggle = "@'\n@SCRIPT [P: x]\n'@; Remove-Item x\n@'\n@LIST_DIR /\n'@ | python '%s'" % HARNESS.replace("\\", "/")
    code, out, d = hook(proj, "PowerShell", smuggle)
    check("a here-string that ends early to run a second command is denied", d == "deny" and "end the here-string early" in out, out)
    big = "@'\n@SCRIPT [P: x]\n" + "\n".join("@GREP /x%d/ | in /a" % i for i in range(2500)) + "\n'@ | python '%s'" % HARNESS.replace("\\", "/")
    code, out, d = hook(proj, "PowerShell", big)
    check("a script too long for one Windows command line is refused with the way to split it (allowed elsewhere)", (d == "deny" and "too long for one Windows command line" in out and "split it" in out) if os.name == "nt" else d == "allow", out[-600:])
    mid = "@'\n@SCRIPT [P: x]\n" + "\n".join("@GREP /x%d/ | in /a" % i for i in range(800)) + "\n'@ | python '%s'" % HARNESS.replace("\\", "/")
    code, out, d = hook(proj, "PowerShell", mid)
    check("a script well under the cap is still allowed", d == "allow", out[-600:])
    code, out, d = hook(proj, "PowerShell", call.replace("| python ", "| C:/evil/python.exe "))
    check("python given by path is denied", d == "deny" and "not given by path" in out, out)
    code, out, d = hook(inst, "Read")
    check("the harness install folder is not a Terminal-Only project", code == 0 and not out.strip(), out)
    tasks = tempfile.mkdtemp(prefix="claude-", dir=tempfile.gettempdir())
    os.makedirs(os.path.join(tasks, "claude", "s1", "tasks"))
    task = os.path.join(tasks, "claude", "s1", "tasks", "b1.output")
    open(task, "w").close()
    code, out, d = hook(proj, "Read", file_path=task)
    check("Claude Code's own background-task output can be read", d == "allow", out)
    other = os.path.join(tasks, "claude", "s1", "notes.txt")
    open(other, "w").close()
    code, out, d = hook(proj, "Read", file_path=other)
    check("any other file under the temp folder is still denied", d == "deny", out)
    code, out, d = hook(proj, "Write", file_path=task)
    check("writing a task output file is still denied", d == "deny", out)
    outside(base)
    sys.exit(0 if all(RESULTS) else 1)


def outside(base):
    """A chat whose folder is outside every project (the home folder, say) may not reach into a Terminal-Only project; everything else there is left alone."""
    home_dir = os.path.join(base, "harness-home")
    deep = os.path.join(base, "work", "app")
    os.makedirs(os.path.join(deep, ".llm_harness"))
    os.makedirs(home_dir)
    with open(os.path.join(home_dir, "projects.json"), "w", encoding="utf-8") as f:
        json.dump({"projects": {deep: {"last_used": 1}}}, f)

    def ask(tool, tin):
        env = dict(os.environ, LLM_HARNESS_PATH=HARNESS, LLM_HARNESS_HOME=home_dir)
        payload = {"cwd": base, "tool_name": tool, "tool_input": tin, "hook_event_name": "PreToolUse"}
        p = subprocess.run([sys.executable, HOOK], input=json.dumps(payload).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=60, env=env, cwd=payload["cwd"])
        out = p.stdout.decode("utf-8", "replace")
        try:
            return out, json.loads(out)["hookSpecificOutput"]["permissionDecision"]
        except (ValueError, KeyError, TypeError):
            return out, ""

    out, d = ask("Edit", {"file_path": os.path.join(deep, "main.py"), "old_string": "a", "new_string": "b"})
    check("from outside, an edit of a file inside a Terminal-Only project is denied", d == "deny" and "outside the Terminal-Only project" in out, out)
    out, d = ask("Read", {"file_path": os.path.join("work", "app", "main.py")})
    check("a relative path into the project is denied too", d == "deny", out)
    out, d = ask("PowerShell", {"command": "Set-Content '%s' x" % os.path.join(deep, "a.txt").replace("/", "\\")})
    check("a shell command naming the project's folder is denied", d == "deny", out)
    out, d = ask("Bash", {"command": "cd work/app && rm -rf src"})
    check("a shell command naming it relative to the chat's folder is denied", d == "deny", out)
    out, d = ask("Bash", {"command": "ls work/other && echo app"})
    check("other commands from outside get no answer, so Claude Code behaves as usual", not out.strip(), out)
    out, d = ask("Read", {"file_path": os.path.join(base, "notes.txt")})
    check("reading a file outside every project gets no answer", not out.strip(), out)


if __name__ == "__main__":
    main()
