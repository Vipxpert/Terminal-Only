# /llm_harness/tests/duty_read_hold_test.py
"""A code read in a handed-out area is held (docs/specs/duty-split.md, owner 2026-12-30, decision 3): after @DELEGATE, the origin's @PROBE or @GREP of a file another chat now holds prints no code but a ready @MESSAGE to its holder; the same read with '| why: <reason>' in its line goes on; other files, the holder's own reads, and every read after @RETURN go on as before. Written from the spec, not from the engine."""
import os, subprocess, sys, tempfile
from harness_source import project_dir
MEMORY_DIR = project_dir()

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
RESULTS = []
IDS = ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "CODEX_SESSION_ID", "CODEX_THREAD_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_SWARM_WORKER", "LLM_HARNESS_ROLE")
SECRET = "only-in-a-txt-7731"


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    ..." + str(detail)[-1500:].replace("\n", "\n    "))


def main():
    home, proj = tempfile.mkdtemp(prefix="rhold-home-"), os.path.realpath(tempfile.mkdtemp(prefix="rhold-"))
    os.makedirs(os.path.join(proj, MEMORY_DIR))
    for n, t in (("a.txt", SECRET + "\n"), ("b.txt", "b\n"), (os.path.join(MEMORY_DIR, "git.json"), '{"version": 1, "work_mode": "solo"}\n')):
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
        s = "@SCRIPT [P: rhold %d]\n@SESSION %s | %s's part\n@WORKSPACE %s\n%s\n" % (seq[0], name, name, proj, "\n".join(lines))
        try:
            return subprocess.run([sys.executable, HARNESS], input=s.encode(), cwd=proj, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, start_new_session=True).stdout.decode("utf-8", "replace")
        except subprocess.TimeoutExpired as e:
            return "[TIMEOUT] the run did not end in 60 s\n" + (e.output or b"").decode("utf-8", "replace")

    run("lead", "@ROLE developer", "@LIST_DIR /")
    run("dev", "@ROLE developer", "@LIST_DIR /")
    out = run("lead", "@SCOPE lead's part | /a.txt, /b.txt", "@PROBE /a.txt | Lines | all")
    check("before anything is handed out the read goes on", SECRET in out and "[READ HELD]" not in out, out)
    out = run("lead", "@DELEGATE dev | /a.txt | build a")
    check("the delegation goes through", "[DELEGATED]" in out, out)
    out = run("lead", "@PROBE /a.txt | Lines | all")
    check("a read of the handed-out file is held and shows no code", "[READ HELD]" in out and SECRET not in out, out)
    check("it comes with a ready @MESSAGE to the holder", "-> @MESSAGE dev | about /a.txt:" in out, out)
    out = run("lead", "@GREP %s | in a.txt" % SECRET)
    check("a search limited to the handed-out file is held too", "[READ HELD]" in out and out.count(SECRET) == 1, out)
    out = run("lead", "@PROBE /a.txt | Lines | all | why: checking the line dev asked about")
    check("a reason in the same line lets the read go on", "[READ LET THROUGH]" in out and SECRET in out, out)
    out = run("lead", "@PROBE /b.txt | Lines | all")
    check("a file that was not handed out is read as before", "[READ HELD]" not in out and "b.txt" in out, out)
    out = run("dev", "@PROBE /a.txt | Lines | all")
    check("the holder reads its own files", SECRET in out and "[READ HELD]" not in out, out)
    run("dev", "@RETURN lead | a is built")
    out = run("lead", "@PROBE /a.txt | Lines | all")
    check("after @RETURN the read goes on by itself", SECRET in out and "[READ HELD]" not in out, out)
    print("%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
