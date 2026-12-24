# /llm_harness/tests/hook_parity_test.py
"""Hook parity (PM-429, docs/specs/launchers-without-python.md step 3): the same Claude Code hook JSON goes to the Python hook chain (adapters/claude-code/*_hook.py) and to the Rust program's hook entries (--hook-turn, --hook-pretool); exit code, the answer and the files written are compared in a project folder, a git worktree of it and a folder that is no project. Every difference is either listed in WANTED (with why) or in GAPS (to close before the hooks switch to Rust); a difference in neither list, or a listed one that is gone, fails."""
import json, os, re, shutil, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HOOKS = os.path.join(ROOT, "adapters", "claude-code")
BIN = os.environ.get("LLM_HARNESS_BIN") or os.path.join(ROOT, "rust", "target", "debug", "llm_harness")
ENGINE = os.environ.get("LLM_RUST_BIN") or os.path.join(ROOT, "rust", "target", "debug", "llm_harness_engine")
SID = "11111111-2222-3333-4444-555555555555"
REPORT = "--report" in sys.argv
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def git(cwd, *a):
    subprocess.run(["git", "-C", cwd] + list(a), stdout=subprocess.PIPE, stderr=subprocess.STDOUT)


def world(tag):
    base = tempfile.mkdtemp(prefix="harness-hookpar-%s-" % tag)
    home = os.path.join(base, "home")
    inst = os.path.join(home, ".llm_harness")
    os.makedirs(os.path.join(inst, "bin"))
    # the installed harness.py: a launcher that runs the suite's harness, so the Python hooks reach the same engine
    with open(os.path.join(inst, "harness.py"), "w", encoding="utf-8") as f:
        f.write("import runpy, sys\nsys.argv[0] = %r\nrunpy.run_path(%r, run_name='__main__')\n" % (HARNESS, HARNESS))
    shutil.copy(ENGINE, os.path.join(inst, "bin", "llm_harness_engine"))
    shutil.copy(BIN, os.path.join(inst, "bin", "llm_harness"))
    proj = os.path.join(base, "proj")
    os.makedirs(os.path.join(proj, ".terminal-only"))
    with open(os.path.join(proj, ".terminal-only", "goal.md"), "w", encoding="utf-8") as f:
        f.write("goal\n")
    with open(os.path.join(proj, "a.txt"), "w", encoding="utf-8") as f:
        f.write("a\n")
    git(proj, "init", "-q")
    git(proj, "config", "user.email", "t@t")
    git(proj, "config", "user.name", "t")
    git(proj, "add", "-A")
    git(proj, "commit", "-q", "-m", "first")
    wt = os.path.join(base, "wt")
    git(proj, "worktree", "add", "-q", wt, "-b", "side")
    plain = os.path.join(base, "plain")
    os.makedirs(plain)
    return {"base": base, "home": home, "inst": inst, "proj": proj, "wt": wt, "plain": plain}


def snapshot(w):
    snap = {}
    for top in (w["home"], w["proj"], w["wt"], w["plain"]):
        for r, dirs, files in os.walk(top):
            if ".git" in dirs and r != os.path.join(w["proj"]):
                dirs.remove(".git")
            if os.path.basename(r) == "objects" or "/objects/" in r.replace("\\", "/") or r.endswith("bin"):
                continue
            for n in files:
                p = os.path.join(r, n)
                try:
                    with open(p, "rb") as f:
                        snap[os.path.relpath(p, w["base"]).replace("\\", "/")] = f.read()
                except OSError:
                    pass
    return snap


def norm(text, w):
    for k in ("inst", "home", "proj", "wt", "plain", "base"):
        text = text.replace(w[k], "<%s>" % k).replace(w[k].replace("\\", "/"), "<%s>" % k)
    text = text.replace(HARNESS, "<suite-harness>").replace(SID, "<sid>")
    return re.sub(r"\d+\.\d+s", "<t>", text)


def env_for(w):
    env = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_HOST_SESSION", "LLM_HARNESS_PATH", "LLM_HARNESS_HOME")}
    env.update(HOME=w["home"], USERPROFILE=w["home"], LLM_HARNESS_FETCH="off")
    return env


def run_py(w, hook, payload, cwd):
    p = subprocess.run([sys.executable, os.path.join(HOOKS, hook), "claude-code"], input=json.dumps(payload).encode(), cwd=cwd, env=env_for(w), stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=120)
    return p.returncode, p.stdout.decode("utf-8", "replace"), p.stderr.decode("utf-8", "replace")


def run_rs(w, flag, payload, cwd):
    if flag is None:
        return None
    p = subprocess.run([os.path.join(w["inst"], "bin", "llm_harness"), flag, "claude-code"], input=json.dumps(payload).encode(), cwd=cwd, env=env_for(w), stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=120)
    return p.returncode, p.stdout.decode("utf-8", "replace"), p.stderr.decode("utf-8", "replace")


def answer(out):
    """The part of a hook's answer Claude Code acts on: the decision and the first line of any added context."""
    s = out.strip()
    if not s:
        return "(nothing)"
    try:
        v = json.loads(s)
    except ValueError:
        return "(not JSON) " + s.splitlines()[0][:120]
    h = v.get("hookSpecificOutput") or {}
    parts = []
    for k in ("decision", "permissionDecision"):
        if k in v or k in h:
            parts.append("%s=%s" % (k, v.get(k) or h.get(k)))
    ctx = h.get("additionalContext") or v.get("systemMessage") or v.get("reason") or h.get("permissionDecisionReason") or ""
    if ctx:
        parts.append("context: " + ctx.splitlines()[0][:110])
    return "; ".join(parts) or "(JSON) " + s[:120]


def context(out):
    """The whole text the hook adds to the chat, or ''."""
    try:
        v = json.loads(out.strip() or "{}")
    except ValueError:
        return ""
    h = v.get("hookSpecificOutput") or {}
    return h.get("additionalContext") or h.get("permissionDecisionReason") or v.get("reason") or ""


def first_difference(a, b):
    la, lb = a.splitlines(), b.splitlines()
    for i in range(max(len(la), len(lb))):
        x = la[i] if i < len(la) else "(end)"
        y = lb[i] if i < len(lb) else "(end)"
        if x != y:
            return "line %d: %s  <>  %s" % (i + 1, x[:150], y[:150])
    return ""


STEPS = [
    ("prompt start", "new_turn_hook.py", "--hook-turn", lambda w, cwd: {"hook_event_name": "UserPromptSubmit", "session_id": SID, "cwd": cwd, "prompt": "hello", "prompt_id": "p1"}),
    ("tool allowed (program form)", "pretooluse_hook.py", "--hook-pretool", lambda w, cwd: {"hook_event_name": "PreToolUse", "session_id": SID, "cwd": cwd, "tool_name": "PowerShell", "tool_input": {"command": "@'\n@PING\n'@ | & '%s' --engine" % os.path.join(w["inst"], "bin", "llm_harness")}}),
    ("tool allowed (python form)", "pretooluse_hook.py", "--hook-pretool", lambda w, cwd: {"hook_event_name": "PreToolUse", "session_id": SID, "cwd": cwd, "tool_name": "PowerShell", "tool_input": {"command": "@'\n@PING\n'@ | python '%s'" % os.path.join(w["inst"], "harness.py")}}),
    ("tool refused (Read)", "pretooluse_hook.py", "--hook-pretool", lambda w, cwd: {"hook_event_name": "PreToolUse", "session_id": SID, "cwd": cwd, "tool_name": "Read", "tool_input": {"file_path": os.path.join(cwd, "a.txt")}}),
    ("tool refused (other command)", "pretooluse_hook.py", "--hook-pretool", lambda w, cwd: {"hook_event_name": "PreToolUse", "session_id": SID, "cwd": cwd, "tool_name": "PowerShell", "tool_input": {"command": "Get-ChildItem"}}),
    ("tool reaching into the project from outside", "pretooluse_hook.py", "--hook-pretool", lambda w, cwd: {"hook_event_name": "PreToolUse", "session_id": SID, "cwd": cwd, "tool_name": "Read", "tool_input": {"file_path": os.path.join(w["proj"], "a.txt")}}),
    ("turn end", "turn_end_hook.py", None, lambda w, cwd: {"hook_event_name": "Stop", "session_id": SID, "cwd": cwd}),
    ("after a compaction", "compact_hook.py", None, lambda w, cwd: {"hook_event_name": "SessionStart", "source": "compact", "session_id": SID, "cwd": cwd}),
    ("next prompt", "new_turn_hook.py", "--hook-turn", lambda w, cwd: {"hook_event_name": "UserPromptSubmit", "session_id": SID, "cwd": cwd, "prompt": "again", "prompt_id": "p2"}),
]


def side(kind):
    """Runs every step in every folder on a fresh world; returns {(folder, step): (rc, answer, files changed)}."""
    out = {}
    for folder in ("proj", "wt", "plain"):
        w = world(kind + "-" + folder)
        for name, hook, flag, mk in STEPS:
            before = snapshot(w)
            payload = mk(w, w[folder])
            r = run_py(w, hook, payload, w[folder]) if kind == "py" else run_rs(w, flag, payload, w[folder])
            after = snapshot(w)
            changed = sorted(norm(k, w) for k in set(before) | set(after) if before.get(k) != after.get(k))
            if r is None:
                out[(folder, name)] = ("no hook", "", tuple(changed), "")
            else:
                out[(folder, name)] = (r[0], norm(answer(r[1]), w), tuple(changed), norm(context(r[1]), w))
        shutil.rmtree(w["base"], ignore_errors=True)
    return out


TOOLS_IN = ("tool allowed (program form)", "tool allowed (python form)", "tool refused (Read)", "tool refused (other command)")

# Each entry: (folders, step, what) -> why. A difference must match one entry, and every entry must still match one.
WANTED = {
    (("plain",), TOOLS_IN, ("answer",)): "outside every project Python prints nothing and Rust prints {}; Claude Code reads both as no decision, so the tool runs as it would without the hook",
    (("proj", "wt"), ("tool allowed (program form)", "tool allowed (python form)"), ("answer",)): "an allow with or without a reason text: Claude Code shows an allow's reason to the user only, so the chat and the call are the same",
}
GAPS = {
    (("proj", "wt", "plain"), ("turn end",), ("exit code", "answer", "files written")): "G1 Stop: Rust has no Stop hook entry, so the prompt turn is never closed (Python runs the engine's --turn-end, which updates agent_turn.json)",
    (("proj", "wt", "plain"), ("after a compaction",), ("exit code", "answer")): "G2 SessionStart compact: Rust has no hook entry, so a compaction is neither recorded (--compacted) nor told to the chat (the 'context was just compacted' text)",
    (("proj", "wt"), ("prompt start", "next prompt"), ("files written",)): "G3 --hook-turn keeps its own counter in agent_turn_rs.json and does not run the engine's --new-turn: agent_turn.json (what prompt_mark and footer_repeat read), host_trim.json, the .claude/settings.local.json trim and the .git/info/exclude line are not written",
    (("proj", "wt"), ("prompt start", "next prompt"), ("whole context",)): "G4 --hook-turn adds its own one-line turn header instead of the engine's --new-turn text (host session, what the next run brings, the rules brief)",
    (("proj", "wt"), ("tool refused (Read)", "tool refused (other command)", "tool reaching into the project from outside"), ("answer",)): "G5 deny reasons: Rust's are generic; Python's name the file or what is wrong with the command and give the exact call to send, which is what the chat corrects itself from",
    (("plain",), ("tool reaching into the project from outside",), ("answer",)): "G6 a chat outside every project that reads a file inside one: Python denies it (reached_project, known_projects), Rust lets it through",
}


def matches(entries, d):
    return [why for (folders, steps, whats), why in entries.items() if d[0] in folders and d[1] in steps and d[2] in whats]


def main():
    for p in (BIN, ENGINE):
        if not os.path.isfile(p):
            print("SKIP no Rust program at %s (build harness-cli and harness-core)" % p)
            sys.exit(0)
    py, rs = side("py"), side("rs")
    diffs = []
    for key in sorted(py):
        a, b = py[key], rs[key]
        for i, what in enumerate(("exit code", "answer", "files written")):
            if a[i] != b[i]:
                diffs.append((key[0], key[1], what, a[i], b[i]))
        if a[1] == b[1] and a[3] != b[3]:
            diffs.append((key[0], key[1], "whole context", first_difference(a[3], b[3]), "%d vs %d lines" % (len(a[3].splitlines()), len(b[3].splitlines()))))
    if REPORT:
        for d in diffs:
            print("DIFF %s | %s | %s\n    python: %s\n    rust:   %s" % d)
    unlisted = [d for d in diffs if not matches(WANTED, d) and not matches(GAPS, d)]
    check("every difference between the Python and the Rust hooks is listed as wanted or as a gap (%d difference(s))" % len(diffs), not unlisted, "\n".join("%s | %s | %s: python %s / rust %s" % d for d in unlisted))
    for entries, label in ((WANTED, "wanted"), (GAPS, "gap")):
        for key, why in entries.items():
            hit = any(matches({key: why}, d) for d in diffs)
            check("%s still seen: %s" % (label, why[:90]), hit, "closed or changed: remove or update this entry")
    same = [k for k in py if py[k][:3] == rs[k][:3] and py[k][3] == rs[k][3]]
    check("the rest agrees (%d of %d folder and step pairs)" % (len(same), len(py)), len(same) > 0)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
