# /llm_harness/tests/skills_test.py
"""Local skills (docs/plan-library.md milestone 2): @PLAYBOOK lists the skills of the project, personal and harness layers that fit the session's tags and opens one or one of its files (never outside it); a same-name skill in a lower layer is hidden with a note; a project skill's terminal-only-replaces hides a global one; the light quality check names a wrong name, a missing description and a missing referenced file; the footer's [LIBRARY] skills line uses the knowledge ledger (named once, again when the skill changes); the owner's --skills switches hide a layer or one global skill."""
import contextlib, importlib.util, io, os, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
RESULTS = []
TAGS = "stack python = py | *.py\nstack vue | *.vue\nworkflow debugging = debug\nworkflow review\n"


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def skill(base, name, desc="Use when testing.", tags="", extra="", body="Do the thing.\n", fm_name=None, files=()):
    d = os.path.join(base, name)
    os.makedirs(d, exist_ok=True)
    meta = ""
    if tags or extra:
        meta = "metadata:\n" + ("  terminal-only-tags: %s\n" % tags if tags else "") + extra
    fm = "---\nname: %s\n%s%s---\n" % (fm_name or name, "description: %s\n" % desc if desc else "", meta)
    open(os.path.join(d, "SKILL.md"), "w").write(fm + body)
    for rel, text in files:
        os.makedirs(os.path.dirname(os.path.join(d, rel)), exist_ok=True)
        open(os.path.join(d, rel), "w").write(text)


def run(ws, env, extra="@PLAYBOOK\n", tags="python"):
    text = "@SCRIPT [C: skills %d]\n@WORKSPACE %s\n@SESSION s | try skills | tags: %s\n%s@LIST_DIR /\n" % (len(RESULTS), ws, tags, extra)
    return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120).stdout.decode("utf-8", "replace")


def listing(out):
    lines, on = [], False
    for l in out.splitlines():
        if l.startswith("  skills"):
            on = True
        elif on and not l.startswith("    "):
            break
        if on:
            lines.append(l)
    return "\n".join(lines)


def skills_line(out):
    return "\n".join(l for l in out.splitlines() if l.startswith("[LIBRARY]") and "-> skills:" in l)


def approve(ws, env, what, answer="y"):
    """The owner's approval as the terminal gives it, with the typed answer replaced (the harness never takes it from the environment or a pipe)."""
    old, saved = os.getcwd(), dict(os.environ)
    os.environ.update(dict((k, v) for k, v in env.items() if k.startswith("LLM_HARNESS_")))
    try:
        spec = importlib.util.spec_from_file_location("hh_skills_%d" % len(RESULTS), HARNESS)
        hh = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(hh)
    except (ImportError, FileNotFoundError):
        os.chdir(old)
        os.environ.clear()
        os.environ.update(saved)
        if os.name == "nt":
            print("SKIP skills in-process approval checks (no POSIX pseudo-terminal on Windows; the Rust test suite_ports_skills::skills_suite has these checks)")
            sys.exit(0 if all(RESULTS) else 1)
        # Comment (constraint): the Rust engine has no Python module to call, and approval is only ever typed at the owner's terminal, so the owner's own '--skills <folder> approve <what>' runs in a pseudo-terminal and answers at the (y/N) prompt
        import pty, select, time
        pid, fd = pty.fork()
        if pid == 0:
            os.chdir(ws)
            os.execve(sys.executable, [sys.executable, HARNESS, "--skills", ws, "approve", what], env)
        out, sent, end = b"", False, time.time() + 60
        try:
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
                    os.write(fd, (answer + "\n").encode("utf-8"))
                    sent = True
        finally:
            os.close(fd)
        _, status = os.waitpid(pid, 0)
        return os.waitstatus_to_exitcode(status), out.decode("utf-8", "replace").replace("\r", "")
    hh.skill_answer = lambda names: answer
    buf = io.StringIO()
    try:
        os.chdir(ws)
        with contextlib.redirect_stdout(buf):
            rc = hh.skills_approve("approve", what)
    finally:
        os.chdir(old)
        os.environ.clear()
        os.environ.update(saved)
    return rc, buf.getvalue()


def main():
    base = tempfile.mkdtemp(prefix="harness-skills-")
    kdir, ws, home, hdir, pdir = (os.path.join(base, n) for n in ("knowledge", "ws", "home", "hskills", "pskills"))
    for d in (kdir, ws, home, hdir, pdir):
        os.makedirs(d)
    open(os.path.join(kdir, "tags.list"), "w").write(TAGS)
    subprocess.run(["git", "init", "-q", ws])
    skill(hdir, "py-debug", tags="python, debug")
    skill(hdir, "vue-style", tags="vue")
    skill(hdir, "shared", desc="harness copy", tags="python")
    skill(hdir, "old-tool", tags="python")
    skill(pdir, "shared", desc="personal copy", tags="python")
    skill(pdir, "bad-skill", desc="", fm_name="other", body="See [the guide](references/missing.md).\n")
    proj = os.path.join(ws, ".agents", "skills")
    skill(proj, "proj-flow", tags="python", extra="  terminal-only-replaces: old-tool\n", body="Follow `references/guide.md`.\n", files=[("references/guide.md", "GUIDE TEXT\n"), ("scripts/go.py", "print(1)\n")])
    skill(os.path.join(ws, ".claude", "skills"), "proj-flow", desc="lower project copy")
    open(os.path.join(base, "secret.txt"), "w").write("SECRET\n")
    env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE_SESSION", "CODEX_", "OPENCODE_"))}
    env.update(LLM_HARNESS_KNOWLEDGE=kdir, LLM_HARNESS_HOME=home, LLM_HARNESS_SKILLS=hdir, LLM_HARNESS_PERSONAL_SKILLS=pdir, LLM_HARNESS_KB_INBOX=os.path.join(base, "inbox"))

    out = run(ws, env)
    got = listing(out)
    check("@PLAYBOOK lists the skills that fit the session's tags, from every layer", all(n in got for n in ("proj-flow", "py-debug", "shared", "bad-skill")) and "do not fit these tags: vue-style" in got, out)
    check("a same-name skill in a lower layer is hidden with a note, the higher one kept", "personal copy" in got and "harness copy" not in got and "shared in %s is hidden by the personal skill" % hdir in out and "proj-flow in %s is hidden by the project skill" % os.path.join(".claude", "skills") in out, out)
    check("a project skill's terminal-only-replaces hides that global skill here", "old-tool (harness) is hidden: replaced here by the project skill proj-flow" in out and "old-tool  " not in got, out)
    check("the quality check counts its notes in the list", "bad-skill" in got and "check note(s)" in got.split("bad-skill", 1)[1].split("\n", 1)[0], got)
    line = skills_line(out)
    check("the footer names the fitting skills once, through the knowledge ledger", "skills: 4 relevant, 4 new to this chat" in line and "py-debug (harness)" in line and "vue-style" not in line, out)

    check("the footer says how many fitting skills wait for the owner's approval", "4 of them wait for the owner's approval" in line, line)
    out = run(ws, env, "@PLAYBOOK proj-flow\n")
    check("an unapproved skill does not open: its name, description and the owner's command only", "Follow `references/guide.md`." not in out and "[SKILL NOT APPROVED]" in out and "approve proj-flow" in out and "not approved yet" in listing(run(ws, env)), out)
    out = run(ws, env, "@PLAYBOOK proj-flow/references/guide.md\n")
    check("an unapproved skill's files do not open either", "GUIDE TEXT" not in out and "[SKILL NOT APPROVED]" in out, out)
    p = subprocess.run([sys.executable, HARNESS, "--skills", ws, "approve", "proj-flow"], env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60)
    txt = p.stdout.decode()
    check("approving shows the skill's files and scripts, and with no one at a terminal approves nothing", p.returncode == 3 and "scripts: scripts/go.py" in txt and "references/guide.md" in txt and "[NOT APPROVED]" in txt, txt)
    rc, txt = approve(ws, env, "proj-flow", "n")
    check("a no approves nothing", rc == 3 and "[NOT APPROVED]" in txt, txt)
    rc, txt = approve(ws, env, "project")
    out = run(ws, env, "@PLAYBOOK py-debug\n")
    check("the project's skills are approved together, and only they", rc == 0 and "[APPROVED] proj-flow" in txt and "py-debug" not in txt and "[SKILL NOT APPROVED]" in out, txt + out)
    rc, txt = approve(ws, env, "all")
    check("approving all asks only for those not approved yet", rc == 0 and "proj-flow (" not in txt and "py-debug" in txt and "bad-skill" in txt, txt)

    out = run(ws, env, "@PLAYBOOK bad-skill\n")
    check("opening a skill shows what the quality check found", "its name 'other' is not its folder's name 'bad-skill'" in out and "no description" in out and "it names files it does not have: references/missing.md" in out, out)
    check("a skill seen before is not named again", not skills_line(out), out)

    out = run(ws, env, "@PLAYBOOK proj-flow\n")
    check("opening a skill prints its instructions and lists its files for @PLAYBOOK and @RUN", "Follow `references/guide.md`." in out and "references/guide.md, scripts/go.py" in out and "@RUN" in out, out)
    out = run(ws, env, "@PLAYBOOK proj-flow/references/guide.md\n")
    check("@PLAYBOOK <skill>/<path> prints one of its files", "GUIDE TEXT" in out, out)
    out = run(ws, env, "@PLAYBOOK proj-flow/../../../../secret.txt\n")
    check("a path out of the skill's folder is refused", "SECRET" not in out and "has no file" in out, out)

    open(os.path.join(hdir, "py-debug", "SKILL.md"), "a").write("One more step.\n")
    out = run(ws, env, "")
    check("a changed skill is named again as updated", "py-debug (harness, updated)" in skills_line(out) and "proj-flow" not in skills_line(out), out)
    out = run(ws, env, "@PLAYBOOK py-debug\n")
    check("a skill changed since its approval does not open and says what changed", "One more step." not in out and "changed since the owner approved it" in out and "what changed: changed SKILL.md" in out, out)
    rc, txt = approve(ws, env, "py-debug")
    check("approving it again names it as changed", rc == 0 and "CHANGED since you approved it" in txt and "changed SKILL.md" in txt and "One more step." in run(ws, env, "@PLAYBOOK py-debug\n"), txt)

    p = subprocess.run([sys.executable, HARNESS, "--skills", ws, "off", "py-debug"], env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60).stdout.decode()
    out = run(ws, env)
    check("the owner can switch off one global skill for a project", "py-debug switched off" in p and "py-debug  " not in listing(out) and "py-debug (harness) is hidden: switched off for this project" in out, p + out)
    p = subprocess.run([sys.executable, HARNESS, "--skills", ws, "off", "personal"], env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60).stdout.decode()
    got = listing(run(ws, env))
    check("the owner can switch off the personal layer, and the harness copy of a skill takes its place", "the personal layer switched off" in p and "harness copy" in got and "personal copy" not in got and "bad-skill" not in got, p + got)
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
