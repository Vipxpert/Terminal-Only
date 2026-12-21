# /llm_harness/tests/layered_skill_runtime_test.py
"""Layered skill runtime test: a layered skill imported into a project joins the rules print only once the owner approved it; it shows each rule at its layer with the word exits a chat reports, and waiting rules in one [L1-Layered] index; @RULE_GO moves a rule (a retained layer stays below a deeper one, back returns, the whole rule's exit resets), refuses an exit the rule does not show and a standing rule; a signal exit opens and closes a rule as a failure comes and goes; discard hides a rule for that session only; positions belong to each session; a changed skill waits for approval again and then starts from its first layer; a skill tagged for other work stays out; a standing rule's brief still opens on a failure; the user's --rules shows where each session's layered rules stand."""
import json, os, shutil, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
TMP = tempfile.mkdtemp(prefix="harness-layered-")
WS, INSTALL, HOME = os.path.join(TMP, "ws"), os.path.join(TMP, "install"), os.path.join(TMP, "home")
ENV = dict(os.environ, LLM_HARNESS_HOME=HOME, LLM_HARNESS_PERSONAL_SKILLS=os.path.join(TMP, "personal"), LLM_HARNESS_SKILLS=os.path.join(TMP, "hskills"), LLM_HARNESS_KB_INBOX=os.path.join(TMP, "inbox"))
RESULTS = []
STEP = [0]
W = lambda w, go: {"when": {"words": w}, "go": go}
S = lambda k, s, go: {"when": {k: s}, "go": go}
SKILL = {"id": "ladder", "kind": "skill", "description": "a test ladder", "rules": [
    {"id": "debug", "layers": [
        {"id": "brief", "text": "Fix directly when the cause is proven.", "exits": [W("the same bug survives 2 fixes", "next")]},
        {"id": "ledger", "retain": True, "text": "Keep a bug ledger.", "exits": [W("the test passes but the system still fails", "next")]},
        {"id": "clash", "text": "Bring the system in one feature at a time.", "exits": [W("the test itself was wrong", "back")]}],
     "exits": [W("the fix works in the system", "first")]},
    {"id": "trouble", "layers": [{"id": "quiet", "text": "", "exits": [S("any", ["failed"], "next")]}, {"id": "loud", "text": "Something failed: read the output before the next change.", "exits": [S("none", ["failed"], "first")]}]},
    {"id": "intro", "layers": [{"id": "hello", "text": "Welcome: read the README first.", "exits": [W("the README was read", "discard")]}]},
    {"id": "release", "layers": [{"id": "wait", "text": "", "exits": [W("a release is being prepared", "next")]}, {"id": "steps", "text": "Bump the version, then tag.", "exits": [W("it is released", "first")]}]}]}


def run(*lines, session="alpha"):
    STEP[0] += 1
    head = ["@SCRIPT [C: step %d]" % STEP[0], "@SESSION %s | try layered skills" % session, "@WORKSPACE " + WS]
    p = subprocess.run([sys.executable, os.path.join(INSTALL, "harness.py")], input="\n".join(head + list(lines) + [""]).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=ENV, timeout=60)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def footer(out):
    return out.split("=== L1 CONTRACT")[-1]


def approve(name):
    code = ("import importlib.util, sys\n"
            "spec = importlib.util.spec_from_file_location('hh', sys.argv[1]); hh = importlib.util.module_from_spec(spec); spec.loader.exec_module(hh)\n"
            "r = [x for x in hh.skills_all()[0] if x['name'] == sys.argv[2]][0]\n"
            "p = hh.skill_approvals_path(); d = hh.load_json(p, {}) or {}\n"
            "d.setdefault(hh.skill_project_key(), {})[sys.argv[2]] = {'hash': r['hash'], 'dir': r['dir'], 'files': r['files']}\n"
            "hh.save_json(p, d)\n")
    p = subprocess.run([sys.executable, "-c", code, os.path.join(INSTALL, "harness.py"), name], cwd=WS, env=ENV, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60)
    if p.returncode == 0:
        return
    # Comment (constraint): the Rust engine has no Python module to call, and approval is only ever typed at the owner's terminal, so the owner's own '--skills <folder> approve <name>' runs in a pseudo-terminal and answers y
    import pty, select, time
    pid, fd = pty.fork()
    if pid == 0:
        os.chdir(WS)
        os.execve(sys.executable, [sys.executable, os.path.join(INSTALL, "harness.py"), "--skills", WS, "approve", name], ENV)
    out, sent, end = b"", False, time.time() + 60
    while time.time() < end:
        if not select.select([fd], [], [], 0.5)[0]:
            continue
        try:
            chunk = os.read(fd, 4096)
        except OSError:
            break
        if not chunk:
            break
        out += chunk
        if not sent and b"(y/N)" in out:
            os.write(fd, b"y\n")
            sent = True
    _, status = os.waitpid(pid, 0)
    if not sent or status != 0:
        raise RuntimeError("approving %s at a terminal failed: %r" % (name, out.decode("utf-8", "replace")[-800:]))


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def main():
    for d in (WS, INSTALL, HOME):
        os.makedirs(d)
    shutil.copy(HARNESS, os.path.join(INSTALL, "harness.py"))
    with open(os.path.join(INSTALL, "workflow_commands.txt"), "w", encoding="utf-8") as f:
        f.write("- **L1 Rule - `[L1-Alpha]`:** `the full alpha rule with every detail`\n- **L1 Brief - `[L1-Alpha]` (failed):** `short alpha`\n")
    with open(os.path.join(WS, "a.txt"), "w") as f:
        f.write("one\n")
    subprocess.run([sys.executable, os.path.join(INSTALL, "harness.py"), "--workspace", WS, "--compact", "off"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=ENV, timeout=60)
    sp = os.path.join(TMP, "ladder.json")
    with open(sp, "w") as f:
        json.dump(SKILL, f)
    p = subprocess.run([sys.executable, os.path.join(INSTALL, "harness.py"), "--context-import", sp], cwd=WS, env=ENV, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60)
    tagged = os.path.join(WS, ".agents", "skills", "tagged")
    os.makedirs(tagged)
    with open(os.path.join(tagged, "SKILL.md"), "w") as f:
        f.write("---\nname: tagged\ndescription: for python work only\n---\nbody\n")
    with open(os.path.join(tagged, "layers.json"), "w") as f:
        json.dump({"id": "tagged", "tags": ["python"], "rules": [{"id": "only", "layers": [{"id": "a", "text": "Python only."}]}]}, f)
    out = footer(run("@GREP some"))
    check("an imported layered skill stays out of the rules print until the owner approves it", p.returncode == 0 and "[ladder/" not in out and "ladder/release" not in out, p.stdout.decode()[-600:] + out)
    approve("ladder")
    approve("tagged")
    out = footer(run("@GREP some"))
    check("once approved, a rule shows its layer, its text and the word exits a chat reports", "[ladder/debug] (layer brief, 1 of 3) Fix directly when the cause is proven. | when one of these holds, send @RULE_GO ladder/debug <n> | <why>: 1) the same bug survives 2 fixes; 2) the fix works in the system" in out, out)
    check("a rule waiting unseen for words is listed in the [L1-Layered] index, and one waiting on a signal is not shown", "[L1-Layered]" in out and "ladder/release: 1) a release is being prepared" in out and "ladder/trouble" not in out and "[ladder/intro] (layer hello, 1 of 1) Welcome" in out, out)
    check("a skill tagged for other work stays out", "Python only" not in out, out)
    full = run("@RULE_GO ladder/debug 1 | it survived two fixes")
    out = footer(full)
    check("@RULE_GO moves the rule, and the next layer replaces the brief", "[RULE MOVED] ladder/debug: from layer brief to layer ledger" in full and "(layer ledger, 2 of 3; moved by the chat: it survived two fixes) Keep a bug ledger." in out and "Fix directly" not in out, full[-2500:])
    out = footer(run("@RULE_GO ladder/debug 1 | the system still fails"))
    check("a retained layer stays visible below the deeper one, and the exits change with the layer", "(layer clash, 3 of 3; moved by the chat: the system still fails) Keep a bug ledger. || Bring the system in one feature at a time. | when one of these holds, send @RULE_GO ladder/debug <n> | <why>: 1) the test itself was wrong; 2) the fix works in the system" in out, out)
    out = footer(run("@RULE_GO ladder/debug 1 | the test was wrong"))
    check("back returns to the layer visited before", "(layer ledger, 2 of 3;" in out, out)
    full = run("@RULE_GO ladder/debug 7 | nope")
    check("an exit the rule does not show is refused and nothing moves", "[RULE ERROR] ladder/debug shows these exits: 1) the test passes but the system still fails; 2) the fix works in the system" in full and "(layer ledger, 2 of 3;" in footer(full), full[-2000:])
    full = run("@RULE_GO L1-Alpha 1 | try")
    check("a standing rule is refused", "[REFUSED] L1-Alpha is a standing rule" in full, full[-1500:])
    out = footer(run("@RULE_GO ladder/debug 2 | fixed"))
    check("the whole rule's exit resets it to its first layer", "[ladder/debug] (layer brief, 1 of 3; moved by the chat: fixed) Fix directly" in out, out)
    out = footer(run("@RUN exit 3"))
    check("a signal exit opens a rule while its signal holds, and a standing rule's brief still opens", "[ladder/trouble] (layer loud, 2 of 2; this run had a failure) Something failed" in out and "[L1-Alpha] (expanded: this run had a failure)" in out, out)
    out = footer(run("@GREP some"))
    check("and the rule goes back once the signal stops", "ladder/trouble" not in out and "[L1-Alpha] (brief; full rule: @HELP L1-Alpha) short alpha" in out, out)
    full = run("@RULE_GO ladder/intro 1 | read it")
    out2 = footer(run("@GREP some"))
    check("discard drops a rule for this session", "[RULE MOVED] ladder/intro: from layer hello to nothing: discarded for this session" in full and "[ladder/intro]" not in footer(full) and "[ladder/intro]" not in out2, full[-1500:])
    out = footer(run("@GREP some", session="beta"))
    check("positions belong to each session: another session starts every rule at its first layer", "[ladder/intro] (layer hello, 1 of 1) Welcome" in out and "[ladder/debug] (layer brief, 1 of 3) Fix directly" in out, out)
    run("@RULE_GO ladder/debug 1 | again")
    SKILL["rules"][0]["layers"][0]["text"] = "Fix directly when the cause is proven, then test."
    with open(os.path.join(WS, ".agents", "skills", "ladder", "layers.json"), "w") as f:
        json.dump(SKILL, f)
    out = footer(run("@GREP some"))
    check("a changed skill leaves the rules print until it is approved again", "[ladder/" not in out, out)
    approve("ladder")
    out = footer(run("@GREP some"))
    check("then a rule that changed while in use starts again from its first layer", "[ladder/debug] (layer brief, 1 of 3) Fix directly when the cause is proven, then test." in out, out)
    full = run("@RULES")
    check("@RULES lists the layered rules with where they stand", "[ladder/debug] layered: at layer brief" in full and "[ladder/intro] layered: discarded for this session" in full, full[-2000:])
    p = subprocess.run([sys.executable, os.path.join(INSTALL, "harness.py"), "--workspace", WS, "--rules"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=ENV, timeout=60)
    lst = p.stdout.decode("utf-8", "replace")
    check("the user's --rules shows where each session's layered rules stand", "[ladder/debug] alpha: at layer brief (path brief)" in lst and "[ladder/intro] alpha: discarded for this session" in lst and "[ladder/intro] beta: at layer hello" in lst, lst[-1500:])
    shutil.rmtree(TMP, ignore_errors=True)
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
