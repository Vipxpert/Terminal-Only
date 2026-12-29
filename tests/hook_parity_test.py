# /llm_harness/tests/hook_parity_test.py
"""Hook parity (PM-429, docs/specs/launchers-without-python.md step 3): the same Claude Code hook JSON goes to the Python hook chain (adapters/claude-code/*_hook.py) and to the Rust program's hook entries (--hook-turn, --hook-pretool); exit code, the answer and the files written are compared in a project folder, a git worktree of it and a folder that is no project. Every difference is either listed in WANTED (with why) or in GAPS (to close before the hooks switch to Rust); a difference in neither list, or a listed one that is gone, fails."""
import json, os, re, shutil, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HOOKS = os.path.join(ROOT, "adapters", "claude-code")
EXE = ".exe" if os.name == "nt" else ""
BIN = os.environ.get("LLM_HARNESS_BIN") or os.path.join(ROOT, "rust", "target", "debug", "llm_harness" + EXE)
ENGINE = os.environ.get("LLM_RUST_BIN") or os.path.join(ROOT, "rust", "target", "debug", "llm_harness_engine" + EXE)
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


def temp_root():
    # Comment (constraint): on Windows %TEMP% sits under %USERPROFILE%; overriding USERPROFILE in test subprocesses stops real_home from being skipped when walking ancestors
    sys.path.insert(0, HOOKS)
    from harness_project import harness_root
    real_home = os.path.normcase(os.path.abspath(os.path.expanduser("~")))
    candidates = [tempfile.gettempdir()]
    for env_k in ("PUBLIC", "PROGRAMDATA"):
        v = os.environ.get(env_k)
        if v:
            candidates.append(v)
    candidates.append(os.path.dirname(ROOT))
    for d in candidates:
        if not d or not os.path.isdir(d):
            continue
        nd = os.path.normcase(os.path.abspath(d))
        if os.name == "nt" and (nd == real_home or nd.startswith(real_home + os.sep)):
            continue
        if harness_root(d) is not None:
            continue
        try:
            probe = tempfile.mkdtemp(prefix="harness-hookpar-probe-", dir=d)
            os.rmdir(probe)
            return d
        except OSError:
            continue
    return tempfile.gettempdir()


def world(tag):
    base = tempfile.mkdtemp(prefix="harness-hookpar-%s-" % tag, dir=temp_root())
    home = os.path.join(base, "home")
    inst = os.path.join(home, ".llm_harness")
    os.makedirs(os.path.join(inst, "bin"))
    # the installed harness.py: a launcher that runs the suite's harness, so the Python hooks reach the same engine
    with open(os.path.join(inst, "harness.py"), "w", encoding="utf-8") as f:
        f.write("import runpy, sys\nsys.argv[0] = %r\nrunpy.run_path(%r, run_name='__main__')\n" % (HARNESS, HARNESS))
    shutil.copy(ENGINE, os.path.join(inst, "bin", "llm_harness_engine" + EXE))
    shutil.copy(BIN, os.path.join(inst, "bin", "llm_harness" + EXE))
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
                # Comment (constraint): both programs write this log only when a lock took 0.25 s or more, so it tells how busy the computer was, not how the hooks differ
                if n.startswith("lock_times.log"):
                    continue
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
    p = subprocess.run([os.path.join(w["inst"], "bin", "llm_harness" + EXE), flag, "claude-code"], input=json.dumps(payload).encode(), cwd=cwd, env=env_for(w), stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=120)
    return p.returncode, p.stdout.decode("utf-8", "replace"), p.stderr.decode("utf-8", "replace")


def answer(out, fix=lambda s: s):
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
        # Comment (order): the world's folder is replaced before the cut, or a path cut short stays unreplaced and two equal answers differ
        parts.append("context: " + fix(ctx).splitlines()[0][:110])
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
    ("turn end", "turn_end_hook.py", "--hook-stop", lambda w, cwd: {"hook_event_name": "Stop", "session_id": SID, "cwd": cwd}),
    ("after a compaction", "compact_hook.py", "--hook-compact", lambda w, cwd: {"hook_event_name": "SessionStart", "source": "compact", "session_id": SID, "cwd": cwd}),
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
                out[(folder, name)] = (r[0], norm(answer(r[1], lambda s: norm(s, w)), w), tuple(changed), norm(context(r[1]), w))
        shutil.rmtree(w["base"], ignore_errors=True)
    return out


TOOLS_IN = ("tool allowed (program form)", "tool allowed (python form)", "tool refused (Read)", "tool refused (other command)")

# Each entry: (folders, step, what) -> why. A difference must match one entry, and every entry must still match one.
WANTED = {
}
GAPS = {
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

    # Home and temp folders: silent on non-project events and unrelated tools, deny tools reaching into a project
    w = world("hometemp")
    temp_dir = os.path.join(w["base"], "temp")
    os.makedirs(temp_dir)
    ht_diffs = []
    for label, folder in (("home", w["home"]), ("temp", temp_dir)):
        for sname, hook, flag, payload in (
            ("prompt", "new_turn_hook.py", "--hook-turn", {"hook_event_name": "UserPromptSubmit", "session_id": SID, "cwd": folder, "prompt": "hi", "prompt_id": "ht1"}),
            ("compact", "compact_hook.py", "--hook-compact", {"hook_event_name": "SessionStart", "source": "compact", "session_id": SID, "cwd": folder}),
            ("stop", "turn_end_hook.py", "--hook-stop", {"hook_event_name": "Stop", "session_id": SID, "cwd": folder}),
            ("unrelated Read", "pretooluse_hook.py", "--hook-pretool", {"hook_event_name": "PreToolUse", "session_id": SID, "cwd": folder, "tool_name": "Read", "tool_input": {"file_path": os.path.join(folder, "x.txt")}}),
            ("reaching into project", "pretooluse_hook.py", "--hook-pretool", {"hook_event_name": "PreToolUse", "session_id": SID, "cwd": folder, "tool_name": "Read", "tool_input": {"file_path": os.path.join(w["proj"], "a.txt")}}),
        ):
            rp = run_py(w, hook, payload, folder)
            rr = run_rs(w, flag, payload, folder)
            ap = (rp[0], norm(answer(rp[1], lambda s: norm(s, w)), w))
            ar = (rr[0], norm(answer(rr[1], lambda s: norm(s, w)), w))
            if ap != ar:
                ht_diffs.append("%s/%s: py=%s rs=%s" % (label, sname, ap, ar))
    shutil.rmtree(w["base"], ignore_errors=True)
    check("home and temp folders match Python parity (silent outside, deny calls reaching into a project)", not ht_diffs, "\n".join(ht_diffs))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
