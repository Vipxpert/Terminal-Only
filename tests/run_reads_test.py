# /llm_harness/tests/run_reads_test.py
"""One run asks for the project's folder as rarely as it can, since on a network drive each request is a round trip, and the session page is still up to date when the run ends."""
import os, re, shutil, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else ""
if HARNESS.endswith(".py"):
    # Comment: tools/rust_suite.sh hands each test a .py file that starts the program, and names the program here
    HARNESS = os.environ.get("LLM_HARNESS_BIN", "")
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        print("    ..." + str(out)[-1800:].replace("\n", "\n    "))


def main():
    if not os.path.isfile(HARNESS) or not sys.platform.startswith("linux") or not shutil.which("cc"):
        print("SKIP counting needs the Rust program, Linux and a C compiler")
        return 0
    out = subprocess.run([sys.executable, os.path.join(ROOT, "tools", "file_calls.py"), HARNESS], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=120).stdout
    total = re.search(r"asked (\d+) times", out)
    opens = re.search(r"(\d+) open +\.git/terminal-only/sessions\.json\n", out)
    # Comment: before 2026-12-29 a run asked 659 times and opened the registry 99 times; the limits leave room for a new feature, not for a loop
    # Comment: about 37 of them are the size and time of each saved run, which Windows gives with the folder's listing
    check("a run asks fewer than 620 times", total and int(total.group(1)) < 620, out)
    check("a run opens the session registry fewer than 45 times", opens and int(opens.group(1)) < 45, out)

    carried = [int(n) for n in re.findall(r"(\d+) (?:open|look) +\.terminal-only/sessions/N\.json\n", out)]
    # Comment: 5 such files are there, and until 2026-12-29 every look at the registry read them all again, 155 requests in a run
    check("the session files carried from another computer are read once a run", carried and max(carried) <= 10, out)
    saved = re.search(r"(\d+) open +\.git/terminal-only/runs/N_S-N\.json\n", out)
    # Comment: over 30 are there; until 2026-12-29 each run opened them all to see whether the same script had run before
    check("a run opens only the saved runs that are new since the last one", not saved or int(saved.group(1)) <= 5, out)
    many = re.search(r"(\d+) look +many/N\.txt\n", out)
    # Comment: another session holds one file there, and the run around a command used to look at all 40 others twice
    check("a command makes it look only at the files another session holds", re.search(r"look +a\.py\n", out) and not many, out)

    base = os.path.realpath(tempfile.mkdtemp(prefix="harness-reads-"))
    ws = os.path.join(base, "proj")
    subprocess.run(["git", "init", "-q", "-b", "main", ws], check=True)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("CLAUDE", "CODEX", "OPENCODE", "LLM_HARNESS_"))}
    env.update(HOME=base, LLM_HARNESS_HOME=os.path.join(base, "home"), LLM_HARNESS_SELF=os.path.join(ROOT, "harness.py"))
    for n in range(3):
        text = "@SESSION s%d | aim number %d\n@WORKSPACE %s\n@LIST_DIR /\n" % (n, n, ws)
        out = subprocess.run([HARNESS, "--engine"], input=text, env=env, cwd=ws, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=60).stdout
        with open(os.path.join(ws, ".git", "terminal-only", "session_tree_data.js")) as f:
            check("the page names session s%d as soon as its run ends" % n, "aim number %d" % n in f.read(), out)

    # Comment: a git in front of the real one that takes 0.15 s longer, as on a network drive, and notes when each call began and ended
    slow, log = os.path.join(base, "bin"), os.path.join(base, "calls")
    os.makedirs(slow)
    with open(os.path.join(slow, "git"), "w") as f:
        f.write("#!%s\nimport subprocess, sys, time\nt = time.time()\ntime.sleep(0.15)\nr = subprocess.run([%r] + sys.argv[1:])\nopen(%r, 'a').write('%%f %%f %%s\\n' %% (t, time.time(), ' '.join(sys.argv[1:])))\nsys.exit(r.returncode)\n" % (sys.executable, shutil.which("git"), log))
    os.chmod(os.path.join(slow, "git"), 0o755)

    def calls(*lines, **more):
        if os.path.exists(log):
            os.remove(log)
        text = "@SESSION s0 | aim number 0\n@WORKSPACE %s\n%s\n" % (ws, "\n".join(lines))
        out = subprocess.run([HARNESS, "--engine"], input=text, env=dict(env, PATH=slow + os.pathsep + env["PATH"], **more), cwd=ws, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=90).stdout
        with open(log) as f:
            return out, [(float(a), float(b), c) for a, b, c in (line.rstrip("\n").split(" ", 2) for line in f)]

    for a in (["config", "user.name", "t"], ["config", "user.email", "t@example.com"], ["commit", "-q", "--allow-empty", "-m", "start"]):
        subprocess.run(["git", "-C", ws] + a, check=True)
    calls("@WORK_MODE solo")
    calls("@LIST_DIR / | 1")
    out, got = calls("@LIST_DIR / | 2")
    ahead = [c for c in got if c[2].startswith("--no-optional-locks ")]
    most = max([sum(1 for o in ahead if o[0] <= c[0] < o[1]) for c in ahead] or [0])
    check("the end of a run asks git several things side by side", most >= 3, got)
    asked = [c[2].replace("--no-optional-locks ", "") for c in ahead]
    began = min([c[0] for c in ahead] or [0])
    check("and none of them twice", len(set(asked)) == len(asked) and not [c for c in got if c[2] in asked and c[0] > began], "\n".join("%.2f %.2f %s" % (a - began, b - began, c) for a, b, c in sorted(got)))
    subprocess.run(["git", "-C", ws, "switch", "-qc", "other"], check=True)
    out, _ = calls("@LIST_DIR / | 3")
    check("what it prints is the state now, not the last run's", "on branch other" in out, out)

    def of_branches(got):
        return [c for a, b, c in got if a >= min([x[0] for x in got if "%(HEAD)" in x[2]] or [0]) and "%(HEAD)" not in c and c.replace("--no-optional-locks ", "").split(" ")[0] in ("log", "for-each-ref", "rev-list", "describe") and "%ar" not in c and "describe" not in c and "@{u}" not in c]

    calls("@LIST_DIR / | 1", "@LIST_DIR /.")
    out, got = calls("@LIST_DIR / | 2", "@LIST_DIR /.")
    # Comment: 'describe' fails in a project without a tag and '@{u}' in one without a remote, and a failed answer is never kept
    check("while no branch moves, git is not asked about branches again", [c for a, b, c in got if "%(HEAD)" in c] and not of_branches(got), of_branches(got))
    subprocess.run(["git", "-C", ws, "commit", "-q", "--allow-empty", "-m", "next"], check=True)
    out, got = calls("@LIST_DIR / | 3", "@LIST_DIR /.")
    check("after a commit it is", of_branches(got), got)

    began, stray = os.path.join(base, "began"), os.path.join(ws, "stray.txt")
    out, got = calls("@RUN date +%%s.%%N > %s; echo x > %s" % (began, stray), LLM_HARNESS_DESK_SESSION="s0")
    with open(began) as f:
        at = float(f.read())
    before = [c for a, b, c in got if b <= at]
    check("a command answered in the desk tab waits only for git to find the project and the user's name", before == ["rev-parse --git-dir --git-common-dir", "config user.email"], before)
    check("a file it leaves behind is still named", "[LEFT BEHIND]" in out and "stray.txt" in out, out)
    with open(os.path.join(ws, ".git", "terminal-only", "session_tree_data.js")) as f:
        check("and the page has that run", "S-%s" % re.findall(r"S-(\d+)", out)[0] in f.read(), out)
    shutil.rmtree(base, ignore_errors=True)
    print("run reads: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
