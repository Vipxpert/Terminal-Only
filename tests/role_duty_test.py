# /llm_harness/tests/role_duty_test.py
"""A role ends correctly (docs/specs/team-and-roles.md, 1b): a session's duty moves with @DUTY (owes, waiting, delivered, handed, ended), the chat's word counts only with the owner's words beside it, the harness checks what it can (a known session to hand to, nothing uncommitted), and after handed or ended a new claim of files is refused, naming the way on, until the owner gives a role again; a session with no role is never blocked. Written from the spec, not from the engine."""
import json, os, subprocess, sys, tempfile
from harness_source import project_dir
MEMORY_DIR = project_dir()

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
RESULTS = []
IDS = ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "CODEX_SESSION_ID", "CODEX_THREAD_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_SWARM_WORKER")
ACCEPTED = "accepted: owner wrote 'the design is right, hand it to dev' (M-001)"


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    ..." + str(detail)[-1200:].replace("\n", "\n    "))


def tags(out):
    """The run's own tag lines, which say what was done or refused."""
    return "\n".join(l[:300] for l in out.splitlines() if l.lstrip().startswith(("[", "-> ")) and not l.lstrip().startswith(("[L1", "[R-", "[TAGS", "[LIBRARY", "[CHANGED", "[NEW]")))


def main():
    home, proj = tempfile.mkdtemp(prefix="duty-home-"), os.path.realpath(tempfile.mkdtemp(prefix="duty-"))
    os.makedirs(os.path.join(proj, MEMORY_DIR))
    # Comment (constraint): the qa role's privileges reach tests/ and docs/ only ("limits come from privileges and scope, as today", spec 1b), so qa's file lives in tests/
    os.makedirs(os.path.join(proj, "tests"))
    for n, t in (("a.txt", "a\n"), ("b.txt", "b\n"), (os.path.join("tests", "c.txt"), "c\n"), ("d.txt", "d\n"), (os.path.join(MEMORY_DIR, "git.json"), '{"version": 1, "work_mode": "solo"}\n')):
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
        # Comment (constraint): each run gets its own title, since the harness replays a paste identical to one it already ran ([REPLAY]) instead of running it again, and a claim retried after a new role is such a paste
        s = "@SCRIPT [P: duty %d]\n@SESSION %s | %s's part\n@WORKSPACE %s\n%s\n" % (seq[0], name, name, proj, "\n".join(lines))
        # Comment (constraint): a run in its own session has no terminal to ask, so a question the harness would put to the user fails at once instead of waiting until the suite times out
        try:
            return subprocess.run([sys.executable, HARNESS], input=s.encode(), cwd=proj, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, start_new_session=True).stdout.decode("utf-8", "replace")
        except subprocess.TimeoutExpired as e:
            return "[TIMEOUT] the run did not end in 60 s\n" + (e.output or b"").decode("utf-8", "replace")

    def registries():
        for root, _, files in os.walk(proj):
            if "sessions.json" in files:
                yield os.path.join(root, "sessions.json")

    def record(name):
        for p in registries():
            try:
                rec = json.load(open(p, encoding="utf-8")).get(name)
            except (OSError, ValueError, AttributeError):
                continue
            if isinstance(rec, dict):
                return rec
        return {}

    # Comment (decision): the owner sets a role the way the user does at the terminal, with --workspace <proj> --session-role <name> <role> (as role_kernel_test.py does), never by writing sessions.json, so the test sees what the engine itself records
    def owner_sets_role(name, job):
        try:
            return subprocess.run([sys.executable, HARNESS, "--workspace", proj, "--session-role", name, job], cwd=proj, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, start_new_session=True).stdout.decode("utf-8", "replace")
        except subprocess.TimeoutExpired as e:
            return "[TIMEOUT] --session-role did not end in 60 s\n" + (e.output or b"").decode("utf-8", "replace")

    def claimed(name, out):
        return ("[SCOPE] %s scope set" % name) in out

    for n in ("dev", "ui", "ba1", "qa1", "plain"):
        run(n, "@LIST_DIR /")

    # The case behind 1b: a UI advisor whose design the owner accepted hands over instead of building.
    owner_sets_role("ui", "ui-advisor")
    out = run("ui", "@SCOPE design | a.txt")
    check("before the hand-over, a UI advisor's claim of files is allowed, whatever its role", claimed("ui", out), tags(out))
    run("ui", "@SCOPE_END")
    out = run("ui", "@DUTY owes design and prototype of the page")
    check("@DUTY owes records what the role owes, and its state is working", record("ui").get("duty", {}).get("owes") == "design and prototype of the page" and record("ui")["duty"].get("state") == "working", (tags(out), record("ui")))
    out = run("ui", "@DUTY waiting | the owner's look at the prototype")
    check("@DUTY waiting records that it waits for the owner", record("ui").get("duty", {}).get("state") == "waiting", (tags(out), record("ui")))
    out = run("ui", "@DUTY handed dev | prototype in docs/prototypes/page.html | " + ACCEPTED)
    duty = record("ui").get("duty", {})
    check("a hand-over to a known session with the owner's words is recorded with whom and those words", duty.get("state") == "handed" and duty.get("to") == "dev" and "the design is right" in (duty.get("accepted") or ""), (tags(out), duty))
    out = run("ui", "@SCOPE build | b.txt")
    refusal = [l for l in tags(out).splitlines() if "REFUSED" in l]
    check("after the hand-over, its next claim of files is refused", not claimed("ui", out) and refusal, tags(out))
    check("the refusal names the way on: the owner gives it a role again", any("role" in l.lower() for l in refusal), tags(out))
    privileges = record("ui").get("roles")
    given = owner_sets_role("ui", "ui-developer")
    check("a role in the owner's own wording becomes the role's name, and the privileges stay as they were", record("ui").get("job") == "ui-developer" and record("ui").get("roles") == privileges, (given[-600:], privileges, record("ui").get("roles"), record("ui").get("job")))
    out = run("ui", "@SCOPE build | b.txt")
    check("a new role from the owner opens work again", claimed("ui", out), (given[-600:], tags(out), record("ui")))
    run("ui", "@SCOPE_END")

    owner_sets_role("ba1", "ba")
    out = run("ba1", "@DUTY delivered | requirements in docs/specs/x.md")
    check("delivered without the owner's words is refused", record("ba1").get("duty", {}).get("state") != "delivered" and "REFUSED" in tags(out), (tags(out), record("ba1")))
    out = run("ba1", "@DUTY handed nobody-here | requirements | " + ACCEPTED)
    check("handed to a session that does not exist is refused", record("ba1").get("duty", {}).get("state") != "handed" and "REFUSED" in tags(out), (tags(out), record("ba1")))

    owner_sets_role("qa1", "qa")
    run("qa1", "@SCOPE tests | tests/c.txt")
    out = run("qa1", "@FILE /tests/c.txt", "@HUNK TOP | edit", "=== OLD ===", "c", "=== NEW ===", "c changed", "=== END ===")
    with open(os.path.join(proj, "tests", "c.txt")) as f:
        edited = "c changed" in f.read()
    out = run("qa1", "@DUTY delivered | findings in tests/c.txt | " + ACCEPTED)
    check("uncommitted work blocks delivered", edited and record("qa1").get("duty", {}).get("state") != "delivered" and "REFUSED" in tags(out), (edited, tags(out), record("qa1")))
    out = run("qa1", "@DUTY handed dev | findings in tests/c.txt | " + ACCEPTED)
    check("uncommitted work blocks handed", record("qa1").get("duty", {}).get("state") != "handed" and "REFUSED" in tags(out), (tags(out), record("qa1")))

    out = run("plain", "@SCOPE odd job | d.txt")
    check("a session with no role claims files", claimed("plain", out) and not record("plain").get("job"), (tags(out), record("plain")))
    run("plain", "@SCOPE_END")
    run("plain", "@DUTY ended | no longer needed")
    out = run("plain", "@SCOPE odd job | d.txt")
    check("a session with no role is never blocked from claiming files", claimed("plain", out), (tags(out), record("plain")))
    print("%d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
