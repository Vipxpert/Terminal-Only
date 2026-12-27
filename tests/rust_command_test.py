# /llm_harness/tests/rust_command_test.py
"""The harness call by the installed Rust program: '<home>/.llm_harness/bin/llm_harness(.exe) --engine' with the script piped in runs the same engine the launcher (harness.py) starts, with the same output, exit code and state files, also for non-ASCII text; the hooks name that form when the program is installed and the engine switch says rust, else the python form; the guards take exactly those two forms. Usage: python tests/rust_command_test.py [<rust target folder holding llm_harness and llm_harness_engine>]"""
import json, os, re, shutil, subprocess, sys, tempfile
from harness_source import project_dir
MEMORY_DIR = project_dir()

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
EXE = ".exe" if os.name == "nt" else ""
TARGET = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "rust", "target", "debug")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def make_install(base):
    """A scratch home whose .llm_harness holds the launcher as harness.py, the repository's harness.py as harness_core.py, the rules beside them and both built programs in bin, switched to the Rust engine, and a git project with a non-ASCII file."""
    home, proj = os.path.join(base, "home"), os.path.join(base, "proj")
    inst = os.path.join(home, ".llm_harness")
    os.makedirs(os.path.join(inst, "bin"))
    shutil.copy(os.path.join(ROOT, "harness_launcher.py"), os.path.join(inst, "harness.py"))
    shutil.copy(os.path.join(ROOT, "harness.py"), os.path.join(inst, "harness_core.py"))
    for name in ("workflow_commands.txt", "knowledge", "playbooks"):
        src = os.path.join(ROOT, name)
        if os.path.isdir(src):
            shutil.copytree(src, os.path.join(inst, name))
        elif os.path.isfile(src):
            shutil.copy(src, os.path.join(inst, name))
    for prog in ("llm_harness", "llm_harness_engine"):
        shutil.copy(os.path.join(TARGET, prog + EXE), os.path.join(inst, "bin", prog + EXE))
    with open(os.path.join(inst, "engine.txt"), "w", encoding="utf-8") as f:
        f.write("rust\n")
    os.makedirs(proj)
    subprocess.run(["git", "init", "-q", proj], check=True)
    with open(os.path.join(proj, "a.txt"), "w", encoding="utf-8") as f:
        f.write("caf\u00e9 na\u00efve \u00fc \u2014 \u65e5\u672c\n")
    return home, inst, proj


INSTALLED = {"bin", "harness.py", "harness_core.py", "engine.txt", "workflow_commands.txt", "knowledge", "playbooks", "__pycache__"}


def state(base):
    """Every state file the runs wrote, by path relative to the scratch base, with its text normalized."""
    found = {}
    for top in (os.path.join("proj", ".git", "terminal-only"), os.path.join("proj", MEMORY_DIR), os.path.join("home", ".llm_harness")):
        start = os.path.join(base, top)
        for d, dirs, files in os.walk(start):
            if os.path.normcase(d) == os.path.normcase(start):
                dirs[:] = [x for x in dirs if x not in INSTALLED]
                files = [x for x in files if x not in INSTALLED]
            for name in files:
                full = os.path.join(d, name)
                with open(full, "rb") as f:
                    found[os.path.relpath(full, base).replace("\\", "/")] = norm(f.read().decode("utf-8", "replace"), base)
    return found


def norm(text, base):
    """Text with the scratch folder, times, process ids and run durations made equal, so two runs compare by what they say."""
    for b in (base, base.replace("\\", "/"), base.replace("\\", "\\\\")):
        text = text.replace(b, "<BASE>")
    text = re.sub(r"\d{4}-\d\d-\d\d[T ]\d\d:\d\d:\d\d(\.\d+)?([+-]\d\d:?\d\d|Z)?", "<TIME>", text)
    text = re.sub(r"\b1[6-9]\d{8}(\.\d+)?\b", "<EPOCH>", text)
    text = re.sub(r"\d+(\.\d+)?s\b", "<DUR>", text)
    text = re.sub(r"\b\d+m ago\b", "<AGO>", text)
    return text


SCRIPTS = [
    "@SCRIPT [PN: proof caf\u00e9]\n@WORKSPACE <WS>\n@SESSION proof | pr\u00fcfe \u00dcn\u00efcode \u2014 caf\u00e9\n@NOTE_ADD own | Todo: caf\u00e9 na\u00efve \u00fc \u65e5\u672c\n@GREP caf\u00e9 | in a.txt\n@PROBE /a.txt | Lines | all\n",
    "@SCRIPT [P: missing]\n@WORKSPACE <WS>\n@SESSION proof | pr\u00fcfe \u00dcn\u00efcode \u2014 caf\u00e9\n@PROBE /missing.txt | Lines | all\n@NO_SUCH_DIRECTIVE x\n",
]


def run_all(base, argv_for, agent=False):
    """Every script and an unknown option through one way of starting the harness in a fresh scratch install; agent=True runs them as a hooked chat does: the agent and host session set and no @WORKSPACE line, so the project is the folder it runs in."""
    home, inst, proj = make_install(base)
    env = {k: v for k, v in os.environ.items() if not k.startswith("LLM_HARNESS")}
    env.update(HOME=home, USERPROFILE=home, PYTHONIOENCODING="utf-8")
    if agent:
        env.update(LLM_HARNESS_AGENT="claude-code", LLM_HARNESS_HOST_SESSION="host-1")
    runs = []
    for script in SCRIPTS:
        script = script.replace("@WORKSPACE <WS>\n", "") if agent else script.replace("<WS>", proj)
        p = subprocess.run(argv_for(inst), input=script.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.PIPE, cwd=proj, env=env, timeout=300)
        runs.append((p.returncode, norm(p.stdout.decode("utf-8", "replace"), base), norm(p.stderr.decode("utf-8", "replace"), base)))
    p = subprocess.run(argv_for(inst) + ["--no-such-option"], input=b"", stdout=subprocess.PIPE, stderr=subprocess.PIPE, cwd=proj, env=env, timeout=300)
    runs.append((p.returncode, norm(p.stdout.decode("utf-8", "replace"), base), norm(p.stderr.decode("utf-8", "replace"), base)))
    return runs, state(base)


def first_diff(a, b):
    la, lb = a.splitlines(), b.splitlines()
    for i, (x, y) in enumerate(zip(la, lb)):
        if x != y:
            return "line %d:\n  launcher: %s\n  direct:   %s" % (i + 1, x, y)
    return "lengths %d vs %d" % (len(la), len(lb))


def same_but_per_run(a, b, control):
    """Whether b says what a says, line by line, leaving out the lines where a second launcher run (control) already differs from a: ids and keys drawn afresh on every run (a footer anchor, a run's key)."""
    la, lb, lc = a.splitlines(), b.splitlines(), control.splitlines()
    if len(la) != len(lb):
        return False
    return all(x == y or (i < len(lc) and lc[i] != x) for i, (x, y) in enumerate(zip(la, lb)))


def engine_equivalence():
    if not all(os.path.isfile(os.path.join(TARGET, p + EXE)) for p in ("llm_harness", "llm_harness_engine")):
        print("SKIP the launcher-vs-direct comparison: no built llm_harness%s and llm_harness_engine%s in %s (build with cargo build --manifest-path rust/Cargo.toml --bins)" % (EXE, EXE, TARGET))
        return
    for agent in (False, True):
        compare_ways("as a hooked chat: " if agent else "at a terminal: ", agent)


def compare_ways(how, agent):
    """The launcher and 'llm_harness --engine' give the same exit codes, output and state files; a second launcher run tells which lines change on every run anyway."""
    a, b, c, k = (tempfile.mkdtemp(prefix="harness-direct-%s-" % n) for n in ("launcher", "engine", "bare", "control"))
    launcher = lambda inst: [sys.executable, os.path.join(inst, "harness.py")]
    runs_l, state_l = run_all(a, launcher, agent)
    runs_k, state_k = run_all(k, launcher, agent)
    runs_e, state_e = run_all(b, lambda inst: [os.path.join(inst, "bin", "llm_harness" + EXE), "--engine"], agent)
    for i, (rl, re_, rk) in enumerate(zip(runs_l, runs_e, runs_k)):
        what = how + ("script %d" % (i + 1) if i < len(SCRIPTS) else "an unknown option")
        check("%s: the same exit code through the launcher and llm_harness --engine (%s)" % (what, rl[0]), rl[0] == re_[0], "launcher %s, direct %s" % (rl[0], re_[0]))
        check("%s: the same output through both (lines that change on every run left out)" % what, same_but_per_run(rl[1], re_[1], rk[1]), first_diff(rl[1], re_[1]))
        check("%s: the same error output through both" % what, rl[2] == re_[2], "launcher:\n%s\ndirect:\n%s" % (rl[2][-700:], re_[2][-700:]))
    check(how + "the non-ASCII text came through whole (no '?' in its place)", "caf\u00e9 na\u00efve \u00fc \u2014 \u65e5\u672c" in runs_e[0][1], runs_e[0][1][-1500:])
    check(how + "the same state files through both", sorted(state_l) == sorted(state_e), "launcher only: %s\ndirect only: %s" % (sorted(set(state_l) - set(state_e)), sorted(set(state_e) - set(state_l))))
    for name in sorted(set(state_l) & set(state_e)):
        check(how + "state file %s says the same through both" % name, same_but_per_run(state_l[name], state_e[name], state_k.get(name, "")), first_diff(state_l[name], state_e[name]))
    runs_b, state_b = run_all(c, lambda inst: [os.path.join(inst, "bin", "llm_harness" + EXE)], agent)
    check(how + "a bare pipe into llm_harness (no --engine) is a different runner, which is why the guards refuse it", runs_b[0][1] != runs_e[0][1] or sorted(state_b) != sorted(state_e), runs_b[0][1][-600:])
    for d in (a, b, c, k):
        shutil.rmtree(d, ignore_errors=True)


ADAPTER = os.path.join(ROOT, "adapters", "claude-code")


def fake_install(base, program=True, switch="rust"):
    """A harness folder with a harness.py that answers a prompt turn, and, as asked, the Rust program in bin and an engine switch."""
    inst = os.path.join(base, "inst")
    os.makedirs(os.path.join(inst, "bin"))
    with open(os.path.join(inst, "harness.py"), "w", encoding="utf-8") as f:
        f.write("print('AGENT TURN 1 starts | harness session: none yet')\n")
    if program:
        open(os.path.join(inst, "bin", "llm_harness" + EXE), "w").close()
    if switch:
        with open(os.path.join(inst, "engine.txt"), "w", encoding="utf-8") as f:
            f.write(switch + "\n")
    proj = os.path.join(base, "proj")
    os.makedirs(os.path.join(proj, MEMORY_DIR))
    return os.path.join(inst, "harness.py"), os.path.join(inst, "bin", "llm_harness" + EXE), proj


def run_hook(name, harness, proj, payload, env_extra=None, args=()):
    env = {k: v for k, v in os.environ.items() if not k.startswith("LLM_HARNESS")}
    env.update(LLM_HARNESS_PATH=harness, **(env_extra or {}))
    payload = dict(payload, cwd=proj)
    p = subprocess.run([sys.executable, os.path.join(ADAPTER, name)] + list(args), input=json.dumps(payload).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.PIPE, cwd=proj, env=env, timeout=60)
    return p.stdout.decode("utf-8", "replace")


def guard(harness, proj, command):
    out = run_hook("pretooluse_hook.py", harness, proj, {"tool_name": "PowerShell", "tool_input": {"command": command}, "hook_event_name": "PreToolUse"})
    try:
        return json.loads(out)["hookSpecificOutput"]["permissionDecision"], out
    except (ValueError, KeyError, TypeError):
        return "", out


def hook_texts():
    """The hooks name '& <program> --engine' when the Rust program is installed and switched on, the python call otherwise; the guard takes exactly those two forms."""
    base = tempfile.mkdtemp(prefix="harness-rust-cmd-")
    harness, exe, proj = fake_install(os.path.join(base, "on"))
    rs_form = "& '%s' --engine" % exe
    py_form = "python '%s'" % harness
    turn = {"session_id": "s1", "prompt_id": "p1", "hook_event_name": "UserPromptSubmit", "prompt": "x"}
    out = run_hook("new_turn_hook.py", harness, proj, turn)
    check("the prompt briefing names the Rust program with --engine once it is installed and switched on", rs_form in out and "| python" not in out, out[-700:])
    out = run_hook("compact_hook.py", harness, proj, {"session_id": "s1", "source": "compact"})
    check("the compaction briefing names it too", rs_form in out, out[-700:])
    out = run_hook("pretooluse_hook.py", harness, proj, {"tool_name": "Read", "tool_input": {"file_path": "a.txt"}})
    check("a refused tool is told the same call", rs_form in out, out[-700:])
    out = run_hook("new_turn_hook.py", harness, proj, turn, {"LLM_HARNESS_ENGINE": "python"})
    check("LLM_HARNESS_ENGINE=python switches the text back to the python call", py_form in out and rs_form not in out, out[-700:])
    h2, _, p2 = fake_install(os.path.join(base, "off"), switch="python")
    out = run_hook("new_turn_hook.py", h2, p2, turn)
    check("with engine.txt saying python the text names the python call", "python '%s'" % h2 in out and "--engine" not in out, out[-700:])
    h3, _, p3 = fake_install(os.path.join(base, "none"), program=False)
    out = run_hook("new_turn_hook.py", h3, p3, turn)
    check("without the program in bin the text falls back to the python call", "python '%s'" % h3 in out and "--engine" not in out, out[-700:])
    body = "@'\n@SCRIPT [P: x]\n@LIST_DIR /\n'@ | "
    for runner, want, why in [
        (py_form, "allow", "the old python call stays accepted"),
        (rs_form, "allow", "the Rust program with --engine is accepted"),
        ("& '%s'" % exe, "deny", "a bare pipe into the program (its native runner) is refused"),
        ("'%s' --engine" % exe, "deny", "the program without the call operator is refused"),
        ("& %s --engine" % exe, "deny", "the program's path unquoted is refused"),
        ("& '%s' --engine --native" % exe, "deny", "another argument after --engine is refused"),
        ("& '%s' --native" % exe, "deny", "--native in place of --engine is refused"),
        ("& '%s' --engine; whoami" % exe, "deny", "a second command after the call is refused"),
        ("& '%s' --engine" % os.path.join(base, "other", "bin", "llm_harness" + EXE), "deny", "a program of that name elsewhere is refused"),
        ("& 'llm_harness%s' --engine" % EXE, "deny", "the program by name alone is refused"),
        ("& '%s' --engine" % harness, "deny", "harness.py run with the call operator is refused"),
        ("llm_harness%s --engine" % EXE, "deny", "the program on the PATH is refused"),
    ]:
        d, out = guard(harness, proj, body + runner)
        check(why, d == want, out[-500:])
        if want == "deny" and "llm_harness" in runner and "--engine" not in runner:
            check("  and the refusal names the right form", rs_form in out, out[-500:])
    shutil.rmtree(base, ignore_errors=True)


def main():
    hook_texts()
    engine_equivalence()
    print("%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
