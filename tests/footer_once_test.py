# /llm_harness/tests/footer_once_test.py
"""Long footer lines and waiting messages print in full once per prompt, again whenever they change (also back to an older text), in a new prompt and after @L1_REFRESH, and otherwise as one short line; '@GREP text | <file>' searches that file."""
import os, shutil, subprocess, sys, tempfile

ENGINE = os.environ.get("LLM_RUST_BIN", "")
if not os.path.isfile(ENGINE):
    print("SKIP footer once: set LLM_RUST_BIN to a built llm_harness_engine")
    sys.exit(0)
RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        print("    " + str(detail)[-1500:].replace("\n", "\n    "))


def line(out, start):
    return next((l for l in out.split("\n") if l.startswith(start)), "")


with tempfile.TemporaryDirectory() as base:
    # Comment (constraint): which lines a chat has seen is kept per print of the standing rules, so the engine needs workflow_commands.txt beside it, as an install has
    inst = os.path.join(base, "inst")
    os.mkdir(inst)
    ENGINE = shutil.copy(ENGINE, inst)
    shutil.copy(os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "workflow_commands.txt"), inst)
    ws = os.path.join(base, "proj")
    os.mkdir(ws)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
    env.update(LLM_HARNESS_HOME=os.path.join(base, "home"), LLM_HARNESS_FETCH="0", LLM_HARNESS_DESK="0", LLM_HARNESS_NO_REAL_TABS="1",
               GIT_AUTHOR_NAME="a", GIT_AUTHOR_EMAIL="a@example.com", GIT_COMMITTER_NAME="a", GIT_COMMITTER_EMAIL="a@example.com")
    agent = dict(env, LLM_HARNESS_AGENT="claude-code", LLM_HARNESS_HOST_SESSION="chat-1")

    def run(name, *lines, e=agent):
        text = "\n".join(("@SESSION %s | aim" % name, "@WORKSPACE " + ws) + lines) + "\n"
        return subprocess.run([ENGINE], input=text, cwd=ws, env=e, capture_output=True, text=True, timeout=60).stdout

    def prompt(n):
        subprocess.run([ENGINE, "--workspace", ws, "--new-turn", n], cwd=ws, env=agent, capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=60)

    subprocess.run(["git", "init", "-q", "-b", "main"], cwd=ws, env=env, check=True)
    for n in ("a.txt", "b.txt"):
        with open(os.path.join(ws, n), "w") as f:
            f.write("needle\n")
    run("other", "@WORK_MODE solo", "@CAMPAIGN sweep | done = LEGENDWORD; keep = stays", e=env)
    prompt("p1")
    run("me", "@LIST_DIR /")
    long_text = "START " + "word " * 60 + "TAILWORD"
    sent = run("other", "@MESSAGE me | " + long_text + " | wait none", e=env)

    prompt("p2")
    one, two = run("me", "@LIST_DIR /"), run("me", "@LIST_DIR /")
    check("the first run of a prompt has the legend, the message and the open work in full", "LEGENDWORD" in line(one, "=== CAMPAIGN") and "TAILWORD" in one and "changed by no session" in one, sent + one)
    check("the second run gives each as one short line", "legend is unchanged, in full earlier" in line(two, "=== CAMPAIGN") and "LEGENDWORD" not in two and "TAILWORD" not in two and "START word" in two and "unchanged since they were listed" in line(two, "=== UNFINISHED WORK"), two)
    check("the second run is shorter", len(two) < len(one), (len(one), len(two)))

    with open(os.path.join(ws, "c.txt"), "w") as f:
        f.write("x\n")
    b = run("me", "@LIST_DIR /")
    check("changed work prints in full again", "/c.txt" in b, b)
    os.remove(os.path.join(ws, "c.txt"))
    back = run("me", "@LIST_DIR /")
    check("work that went back to an older state prints in full, not as unchanged", "unchanged since" not in line(back, "=== UNFINISHED WORK") and "changed by no session" in back, back)

    fresh = run("me", "@L1_REFRESH test | High")
    check("a refresh prints them in full", "LEGENDWORD" in fresh and "TAILWORD" in fresh, fresh[:3000])
    prompt("p3")
    third = run("me", "@LIST_DIR /")
    check("a new prompt prints them in full", "LEGENDWORD" in third and "TAILWORD" in third, third)
    prompt("p4")
    run("me", "@WAIT_MSG inbox | 1")
    after = run("me", "@LIST_DIR /")
    check("what only a waiting run printed does not count as shown", "LEGENDWORD" in after and "TAILWORD" in after, after)

    m1 = run("man", "@LIST_DIR /", e=env)
    m2 = run("man", "@LIST_DIR /", e=env)
    check("a manual chat's user always gets the open work in full", "changed by no session" in m1 and "changed by no session" in m2, m2)

    g = run("me", "@GREP needle | /a.txt")
    check("@GREP with a file searches that file only", "/a.txt:1" in g and "/b.txt" not in g.split("=== GREP")[-1].split("match(es)")[0], g)

print("footer once: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
