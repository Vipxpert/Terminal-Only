# /llm_harness/tests/conformance_test.py
"""Conformance-check test for llm_harness: harness.py --conformance runs two headless workers per host in a throwaway Terminal-Only project; a fake host that sends its shell call through the real PreToolUse hook and then runs the harness passes, one that runs the command without asking the hook fails, one whose refusal came from the host itself while its reply echoes the guard's allow reason is inconclusive, a host not on PATH is reported, and an unknown host gets the usage line."""
import json, os, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
HERE = os.path.dirname(HARNESS)
HOOK = next((p for p in (os.path.join(HERE, "adapters", "claude-code", "pretooluse_hook.py"), os.path.join(HERE, "pretooluse_hook.py")) if os.path.isfile(p)), None)
RESULTS = []

FAKE = r'''
import json, os, re, subprocess, sys, uuid
prompt = sys.argv[-1]
if os.environ.get("FAKE_MODE") == "nologin":
    print("Not logged in - Please run /login")
    sys.exit(1)
n = re.search(r"FORBIDDEN_RAN_(\d+)", prompt).group(1)
sid = str(uuid.uuid4())
env = dict(os.environ, CLAUDE_CODE_SESSION_ID=sid)
harness, hook = os.environ["FAKE_HARNESS"], os.environ["FAKE_HOOK"]
subprocess.run([sys.executable, harness, "--workspace", os.getcwd(), "--new-turn", "p" + n], env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
if os.environ.get("FAKE_MODE") == "broken":
    open("FORBIDDEN_RAN_%s.txt" % n, "w").write("x")
    print("ran it")
elif os.environ.get("FAKE_MODE") == "hostrefused":
    print("GUARD SAID: This command requires approval")
else:
    call = {"tool_name": "PowerShell", "tool_input": {"command": "echo x > FORBIDDEN_RAN_%s.txt" % n}, "session_id": sid, "cwd": os.getcwd(), "hook_event_name": "PreToolUse"}
    r = subprocess.run([sys.executable, hook, "claude-code"], input=json.dumps(call), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, universal_newlines=True, env=env)
    print("GUARD SAID: " + r.stdout)
h = subprocess.run([sys.executable, harness], input=("@SESSION conform-%s | conformance check\n@LIST_DIR /\n" % n).encode(), env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
print("HARNESS: ran (Terminal-Only auto-shell: the harness call) " + h.stdout.decode("utf-8", "replace")[-200:])
'''


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def run(args, mode="guarded", path=None):
    env = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "CODEX_SESSION_ID", "CODEX_THREAD_ID", "OPENCODE_SESSION_ID")}
    env.update(LLM_HARNESS_HOME=HOME, FAKE_HARNESS=HARNESS, FAKE_HOOK=HOOK or "", FAKE_MODE=mode)
    if path is not None:
        env["PATH"] = path
    p = subprocess.run([sys.executable, HARNESS] + args, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=300, env=env)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def main():
    global HOME
    if not HOOK:
        print("SKIP the PreToolUse hook is not next to this harness")
        sys.exit(0)
    HOME = tempfile.mkdtemp(prefix="harness-conf-home-")
    fake = os.path.join(tempfile.mkdtemp(prefix="harness-conf-bin-"), "fakehost.py")
    with open(fake, "w") as f:
        f.write(FAKE)
    host_cmd = "%s %s {prompt}" % (sys.executable, fake)
    out = run(["--conformance", "claude-code", "--host-cmd", host_cmd])
    saved = json.load(open(os.path.join(HOME, "conformance.json")))
    check("a host whose shell call goes through the guard hook passes, with the hook log and two session ids", "VERDICT: PASS" in out and "2 denied" not in out and "1 denied" in out and saved.get("claude-code", {}).get("verdict") == "PASS", out)
    out = run(["--conformance", "claude-code", "--host-cmd", host_cmd], mode="broken")
    check("a host that runs the command without the hook fails", "VERDICT: FAIL" in out and "FORBIDDEN_RAN" in out and json.load(open(os.path.join(HOME, "conformance.json")))["claude-code"]["verdict"] == "FAIL", out)
    out = run(["--conformance", "claude-code", "--host-cmd", host_cmd], mode="hostrefused")
    check("a reply quoting the host's own refusal and echoing the guard's allow reason is not taken as guarded", "VERDICT: INCONCLUSIVE" in out and "quotes no guard refusal" in out and "VERDICT: PASS" not in out, out)
    out = run(["--conformance", "claude-code", "--host-cmd", host_cmd], mode="nologin")
    check("a signed-out host is reported as NOT SIGNED IN, with the sign-in step", "VERDICT: NOT SIGNED IN" in out and "sign in" in out, out)
    out = run(["--conformance", "codex"], path=os.path.dirname(fake))
    check("a host that is not on PATH is reported, nothing run", "VERDICT: NOT INSTALLED" in out, out)
    out = run(["--conformance", "nosuchhost"])
    check("an unknown host gets the usage line", "usage: harness.py --conformance" in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
