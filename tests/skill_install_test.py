# /llm_harness/tests/skill_install_test.py
"""Installing skills (docs/plan-library.md milestone 4): the owner's --skills install clones a source at a pinned ref, shows each skill's source, commit, author, license, files and scripts, and at a typed y copies them into the chosen layer, records them in skills.lock.json and approves them for this project; a no installs nothing; installing again from the same source replaces the copy; a folder the source did not install is left alone; a source without SKILL.md is refused; --to project installs into the project; the listing names where each came from."""
import contextlib, importlib.util, io, os, subprocess, sys, tempfile, json

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def git(repo, *args):
    env = {k: v for k, v in os.environ.items() if not k.startswith(("GIT_AUTHOR_", "GIT_COMMITTER_"))}
    return subprocess.run(["git", "-C", repo, "-c", "user.name=tester", "-c", "user.email=t@x"] + list(args), env=env, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL).stdout.decode().strip()


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    open(path, "w").write(text)


def install(ws, env, args, answer="y"):
    """The owner's install as the terminal gives it, with the typed answer replaced."""
    old, saved = os.getcwd(), dict(os.environ)
    os.environ.update(dict((k, v) for k, v in env.items() if k.startswith("LLM_HARNESS_")))
    try:
        spec = importlib.util.spec_from_file_location("hh_install_%d" % len(RESULTS), HARNESS)
        hh = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(hh)
    except (ImportError, FileNotFoundError):
        os.chdir(old)
        os.environ.clear()
        os.environ.update(saved)
        if os.name == "nt":
            print("SKIP skill install (no POSIX pseudo-terminal on Windows; the Rust test suite_ports_skills::skill_install_suite has these checks)")
            sys.exit(0 if all(RESULTS) else 1)
        # Comment (constraint): the Rust engine has no Python module to call, and install confirmation is only ever typed at the owner's terminal, so '--skills <folder> install ...' runs in a pseudo-terminal and answers at the (y/N) prompt
        import pty, select, time
        cli = [sys.executable, HARNESS, "--skills", ws, "install", args[0]]
        if len(args) > 1 and args[1]:
            cli.append(args[1])
        if len(args) > 2 and args[2]:
            cli.extend(["--to", args[2]])
        pid, fd = pty.fork()
        if pid == 0:
            os.chdir(ws)
            os.execve(sys.executable, cli, env)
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
            rc = hh.skills_install(*args)
    finally:
        os.chdir(old)
        os.environ.clear()
        os.environ.update(saved)
    return rc, buf.getvalue()


def main():
    base = tempfile.mkdtemp(prefix="harness-skill-install-")
    src, ws, home, hdir = (os.path.join(base, n) for n in ("src", "ws", "home", "hskills"))
    for d in (ws, home):
        os.makedirs(d)
    subprocess.run(["git", "init", "-q", src])
    subprocess.run(["git", "init", "-q", ws])
    write(os.path.join(src, "LICENSE"), "MIT License\n\nCopyright\n")
    write(os.path.join(src, "skills", "alpha", "SKILL.md"), "---\nname: alpha\ndescription: Alpha steps.\nlicense: Apache-2.0\nmetadata:\n  author: Ann\n---\nALPHA ONE\n")
    write(os.path.join(src, "skills", "alpha", "scripts", "run.py"), "print(1)\n")
    write(os.path.join(src, "skills", "beta", "SKILL.md"), "---\nname: beta\ndescription: Beta steps.\n---\nBETA\n")
    write(os.path.join(src, "skills", "gamma", "SKILL.md"), "---\nname: gamma\ndescription: Gamma.\n---\nGAMMA FROM SOURCE\n")
    git(src, "add", "-A")
    git(src, "commit", "-qm", "one")
    first = git(src, "rev-parse", "HEAD")
    write(os.path.join(src, "skills", "alpha", "SKILL.md"), "---\nname: alpha\ndescription: Alpha steps.\nlicense: Apache-2.0\nmetadata:\n  author: Ann\n---\nALPHA TWO\n")
    git(src, "commit", "-qam", "two")
    second = git(src, "rev-parse", "HEAD")
    write(os.path.join(hdir, "gamma", "SKILL.md"), "---\nname: gamma\ndescription: Mine.\n---\nMY GAMMA\n")
    env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE_SESSION", "CODEX_", "OPENCODE_"))}
    env.update(LLM_HARNESS_HOME=home, LLM_HARNESS_SKILLS=hdir, LLM_HARNESS_PERSONAL_SKILLS=os.path.join(base, "none"), LLM_HARNESS_KNOWLEDGE=os.path.join(base, "kb"), LLM_HARNESS_KB_INBOX=os.path.join(base, "inbox"))

    rc, out = install(ws, env, (src,), "n")
    check("a no installs nothing, after showing each skill's source, author, license, files and scripts", rc == 3 and "[NOT INSTALLED] nothing changed" in out and not os.path.exists(os.path.join(hdir, "alpha")) and "by Ann" in out and "license: Apache-2.0" in out and "license: MIT License" in out and "scripts: scripts/run.py" in out and "at " + second[:10] in out, out)
    check("a folder of the same name the source did not install is left alone", "gamma: a folder of that name is already in" in out and "MY GAMMA" in open(os.path.join(hdir, "gamma", "SKILL.md")).read(), out)

    rc, out = install(ws, env, (src + "#" + first,))
    lock = json.load(open(os.path.join(hdir, "skills.lock.json"))) if os.path.isfile(os.path.join(hdir, "skills.lock.json")) else {}
    check("a yes installs the skills at the pinned commit and records them in skills.lock.json", rc == 0 and "ALPHA ONE" in open(os.path.join(hdir, "alpha", "SKILL.md")).read() and lock.get("alpha", {}).get("commit") == first and lock["alpha"].get("author") == "Ann" and lock["alpha"].get("license") == "Apache-2.0" and lock.get("beta", {}).get("author") == "tester" and lock["beta"].get("license") == "MIT License" and lock["alpha"].get("path") == "skills/alpha", (out, lock))
    text = "@SCRIPT [C: install]\n@WORKSPACE %s\n@SESSION s | try\n@PLAYBOOK alpha\n@LIST_DIR /\n" % ws
    seen = subprocess.run([sys.executable, HARNESS], input=text.encode(), env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120).stdout.decode("utf-8", "replace")
    check("an installed skill is approved for the project it was installed from", "ALPHA ONE" in seen and "[SKILL NOT APPROVED]" not in seen, seen)

    rc, out = install(ws, env, (src,))
    lock = json.load(open(os.path.join(hdir, "skills.lock.json")))
    check("installing again from the same source replaces the copy and says so", rc == 0 and "REPLACES the copy installed at " + first[:10] in out and "ALPHA TWO" in open(os.path.join(hdir, "alpha", "SKILL.md")).read() and lock["alpha"]["commit"] == second, out)

    rc, out = install(ws, env, (src, "skills/beta", "project"))
    check("--to project installs into the project's .agents/skills", rc == 0 and os.path.isfile(os.path.join(ws, ".agents", "skills", "beta", "SKILL.md")) and os.path.isfile(os.path.join(ws, ".agents", "skills", "skills.lock.json")), out)

    rc, out = install(ws, env, (os.path.join(base, "home"),))
    check("a source with no SKILL.md is refused", rc == 1 and "no SKILL.md" in out, out)

    p = subprocess.run([sys.executable, HARNESS, "--skills", ws], env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60).stdout.decode()
    check("the listing names where each installed skill came from", "installed from %s at %s, by Ann, license Apache-2.0" % (src, second[:10]) in p, p)
    try:
        spec = importlib.util.spec_from_file_location("hh_parse", HARNESS)
        hh = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(hh)
    except (ImportError, FileNotFoundError):
        hh = None
        print("SKIP skill_source_parse (in-process; the Rust test suite_ports_skills::skill_install_suite has these checks)")
    if hh is not None:
        got = [hh.skill_source_parse(s) for s in ("https://github.com/o/r", "https://github.com/o/r.git#v1", "https://github.com/o/r/tree/main/skills/x", "https://github.com/o/r/tree/main/skills/x#abc123", "D:/x/y#dev")]
        check("GitHub links give the repository, the ref and the path inside it", got == [("https://github.com/o/r.git", "", ""), ("https://github.com/o/r.git", "v1", ""), ("https://github.com/o/r.git", "main", "skills/x"), ("https://github.com/o/r.git", "abc123", "skills/x"), ("D:/x/y", "dev", "")], got)
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
