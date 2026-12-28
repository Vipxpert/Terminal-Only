# /llm_harness/tools/agy_hook_check.py
"""What the Antigravity tool hook installed on this computer answers for a harness call from a project, and how long it takes: python tools/agy_hook_check.py <project folder> [--hook "<command>" | --here (this checkout's Windows hook, before it is installed)]. It only asks the hook; the harness call itself is never run."""
import json
import os
import subprocess
import sys
import time


def main():
    args = sys.argv[1:]
    hook = args.pop(args.index("--hook") + 1) if "--hook" in args else ""
    if "--here" in args:
        front = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "adapters", "claude-code", "auto_shell_hook.cmd")
        hook = 'cmd /d /q /c ""%s" pretool antigravity"' % front
    args = [a for a in args if a not in ("--hook", "--here")]
    if not args:
        print(__doc__)
        return 2
    proj, home = args[0], os.path.expanduser("~")
    conf = os.path.join(home, ".gemini", "config")
    if not hook:
        with open(os.path.join(conf, "hooks.json"), encoding="utf-8") as f:
            entry = json.load(f).get("llm-harness") or {}
        hook = entry["PreToolUse"][0]["hooks"][0]["command"]
        print("installed hook: %s | other settings of it: %s" % (hook, {k: v for k, v in entry["PreToolUse"][0]["hooks"][0].items() if k not in ("command", "type")}))
    exe = os.path.join(home, ".llm_harness", "bin", "llm_harness" + (".exe" if os.name == "nt" else "")).replace("\\", "/")
    call = "$env:LLM_HARNESS_AGENT='antigravity'; $env:LLM_HARNESS_HOST_SESSION='check-1'; @'\n@PING\n'" + "@ | & '%s' --engine" % exe
    where = {"cwd + workspacePaths": {"cwd": proj, "workspacePaths": [proj]}, "only cwd": {"cwd": proj}, "only workspacePaths": {"workspacePaths": [proj]}}
    print("Windows reaches the folder: %s" % os.path.isdir(proj))
    ok = True
    for name, folder in where.items():
        for what, cmd, want in (("harness call", call, "auto_approve"), ("another command", "Get-ChildItem", "deny")):
            data = dict({"conversationId": "check-1", "toolCall": {"name": "run_command", "args": {"CommandLine": cmd, "Cwd": proj}}}, **folder)
            start = time.time()
            try:
                r = subprocess.run(hook, input=json.dumps(data).encode(), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, shell=True, cwd=conf if os.path.isdir(conf) else None, timeout=100)
                out = r.stdout.decode("utf-8", "replace").strip()
            except subprocess.TimeoutExpired:
                out = "no answer after 100 s"
            try:
                got = json.loads(out).get("decision") or "nothing"
            except (ValueError, AttributeError):
                got = "nothing readable: " + out[-200:]
            ok = ok and got == want
            print("%-4s %-22s %-16s -> %s in %.1f s" % ("ok" if got == want else "BAD", name, what, got, time.time() - start), flush=True)
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
