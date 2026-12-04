# /llm_harness/tests/auto_shell_launcher_test.py
"""Windows only: the real hook chain (auto_shell_hook.cmd, then auto_shell_hook.ps1, then the Python hook) denies a tool call from the home folder into a Terminal-Only project, blocks nothing in the home folder when Python is broken, and in compaction mode never blocks, even with a broken Python."""
import json, os, shutil, subprocess, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "harness.py"))
CMD = os.path.join(ROOT, "adapters", "claude-code", "auto_shell_hook.cmd")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def main():
    if os.name != "nt" or not shutil.which("powershell"):
        print("SKIP the hook launcher needs Windows cmd and PowerShell")
        return
    home = tempfile.mkdtemp(prefix="harness-launch-home-")
    hh = os.path.join(home, ".llm_harness-data")
    proj = os.path.join(home, "work", "app")
    os.makedirs(os.path.join(proj, ".llm_harness"))
    os.makedirs(hh)
    with open(os.path.join(hh, "projects.json"), "w", encoding="utf-8") as f:
        json.dump({"projects": {proj: {"last_used": 1}}}, f)

    def run(mode, payload, cwd, py=None):
        env = dict(os.environ, USERPROFILE=home, LLM_HARNESS_PATH=HARNESS, LLM_HARNESS_HOME=hh)
        if py:
            env["LLM_HARNESS_PYTHON"] = py
        p = subprocess.run(["cmd", "/d", "/q", "/c", CMD, mode], input=json.dumps(payload).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.PIPE, cwd=cwd, env=env, timeout=120)
        return p.returncode, p.stdout.decode("utf-8", "replace"), p.stderr.decode("utf-8", "replace")

    edit = {"cwd": home, "tool_name": "Edit", "tool_input": {"file_path": os.path.join(proj, "main.py")}, "hook_event_name": "PreToolUse"}
    code, out, err = run("pretool", edit, home)
    check("from the home folder, an edit inside a Terminal-Only project is denied", code == 0 and '"deny"' in out and "outside the Terminal-Only project" in out, (code, out, err))
    other = dict(edit, tool_input={"file_path": os.path.join(home, "notes.txt")})
    code, out, err = run("pretool", other, home)
    check("from the home folder, a call outside every project gets no answer", code == 0 and not out.strip(), (code, out, err))
    code, out, err = run("pretool", edit, home, py="no-such-python-here")
    check("in the home folder a broken Python blocks nothing", code == 0 and "deny" not in out, (code, out, err))
    comp = {"cwd": proj, "session_id": "h-launch", "source": "compact", "hook_event_name": "SessionStart"}
    code, out, err = run("compact", comp, proj)
    check("in a project the compaction mode returns the auto-shell context", code == 0 and "MODE: auto-shell" in out, (code, out, err))
    code, out, err = run("compact", comp, proj, py="no-such-python-here")
    check("the compaction mode never blocks, even with a broken Python", code == 0 and "deny" not in out and "not recorded" in err, (code, out, err))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
