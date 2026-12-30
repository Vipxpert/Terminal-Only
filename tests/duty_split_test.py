# /llm_harness/tests/duty_split_test.py
"""A duty handed to another chat turns the first chat's "please do" into "don't do, <name> has it" (docs/specs/duty-split.md, owner 2026-12-30): after @DELEGATE the origin's rules print shows the don't-do with the holder's name, the files and the holder role's own duty text, filled in at print; once the holder gives the files back with @RETURN, the don't-do is gone by itself. Written from the spec, not from the engine."""
import os, subprocess, sys, tempfile
from harness_source import project_dir
MEMORY_DIR = project_dir()

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
RESULTS = []
IDS = ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "CODEX_SESSION_ID", "CODEX_THREAD_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_SWARM_WORKER", "LLM_HARNESS_ROLE")
DONT = "DON'T DO what you handed out"


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    ..." + str(detail)[-1500:].replace("\n", "\n    "))


def main():
    home, proj = tempfile.mkdtemp(prefix="dsplit-home-"), os.path.realpath(tempfile.mkdtemp(prefix="dsplit-"))
    os.makedirs(os.path.join(proj, MEMORY_DIR))
    for n, t in (("a.txt", "a\n"), ("b.txt", "b\n"), (os.path.join(MEMORY_DIR, "git.json"), '{"version": 1, "work_mode": "solo"}\n')):
        with open(os.path.join(proj, n), "w") as f:
            f.write(t)

    def git(*a):
        return subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"] + list(a), cwd=proj, stdout=subprocess.PIPE, stderr=subprocess.STDOUT).stdout.decode().strip()
    git("init", "-q", "-b", "main")
    git("add", "-A")
    git("commit", "-q", "-m", "start")
    env = {k: v for k, v in os.environ.items() if k not in IDS}
    env.update(LLM_HARNESS_HOME=home, LLM_SKIP_DOCKER="1")
    seq = [0]

    def run(name, *lines):
        seq[0] += 1
        # Comment (constraint): each run gets its own title, since the harness replays a paste identical to one it already ran instead of running it again
        s = "@SCRIPT [P: dsplit %d]\n@SESSION %s | %s's part\n@WORKSPACE %s\n%s\n" % (seq[0], name, name, proj, "\n".join(lines))
        try:
            return subprocess.run([sys.executable, HARNESS], input=s.encode(), cwd=proj, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, start_new_session=True).stdout.decode("utf-8", "replace")
        except subprocess.TimeoutExpired as e:
            return "[TIMEOUT] the run did not end in 60 s\n" + (e.output or b"").decode("utf-8", "replace")

    run("lead", "@ROLE developer", "@LIST_DIR /")
    run("dev", "@ROLE developer", "@LIST_DIR /")
    out = run("lead", "@SCOPE lead's part | /a.txt, /b.txt")
    check("before anything is handed out there is no don't-do", DONT not in out, out)
    out = run("lead", "@DELEGATE dev | /a.txt | build a")
    check("the delegation goes through", "[DELEGATED]" in out, out)
    # Comment (constraint): the rule moves in the run that hands the work out and prints there; later runs leave an unchanged rule out until a refresh, so the checks read that run and a refresh
    check("the origin's rules print shows the don't-do in the run that hands it out", "[duty/handed-out]" in out and DONT in out, out)
    out = run("lead", "@L1_REFRESH test | High")
    check("a refresh still gives the don't-do back", DONT in out, out)
    check("it names the holder, the files and the task", "dev has /a.txt (build a)" in out, out)
    check("it carries the holder role's own duty text, not a second one", "as developer: delivers working code" in out, out)
    check("the name is filled in at print, never left as a placeholder", "{{holders}}" not in out, out)
    out = run("dev", "@L1_REFRESH test | High")
    check("the holder gets no don't-do for what it was handed", DONT not in out and "[L1-Role]" in out, out)
    out = run("dev", "@RETURN lead | a is built")
    out = run("lead", "@L1_REFRESH test again | High")
    check("after @RETURN the don't-do is gone by itself", DONT not in out and "[L1-Role]" in out, out)
    print("%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
