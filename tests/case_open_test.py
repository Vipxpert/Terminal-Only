# /llm_harness/tests/case_open_test.py
"""Cases the harness opens by itself: a case line may name signals ('(top; opens on: <signal>, ...)'), and while one holds the footer opens that case, once per rules window, as @HELP CASE would; the AI no longer has to notice the trigger."""
import importlib.util, json, os, subprocess, sys, tempfile
from harness_source import project_dir
MEMORY_DIR = project_dir()

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(REPO, "harness.py")
RESULTS = []
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
ENV["LLM_HARNESS_FETCH"] = "off"


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        print("    " + repr(out)[-1500:])


def run(ws, session, body):
    script = "@SESSION %s | %s work\n@WORKSPACE %s\n%s\n" % (session, session, ws, body)
    p = subprocess.run([sys.executable, HARNESS], input=script, text=True, capture_output=True, encoding="utf-8", env=ENV, timeout=120)
    return p.stdout + p.stderr


def returned_goes_back_to_its_brief():
    """N066: the rule behind "I'm back" is open while its procedure is being done; after the pull, from the next prompt on, only its condition is left."""
    def git(cwd, *args):
        subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@t", "-c", "init.defaultBranch=main"] + list(args), cwd=cwd, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    with tempfile.TemporaryDirectory() as root:
        here, other = os.path.join(root, "here"), os.path.join(root, "other")
        git(root, "init", "-q", "--bare", "r.git")
        git(root, "clone", "-q", "r.git", "here")
        with open(os.path.join(here, "f.txt"), "w") as f:
            f.write("1\n")
        git(here, "add", "f.txt")
        git(here, "commit", "-qm", "one")
        git(here, "push", "-q", "-u", "origin", "HEAD:main")
        git(root, "clone", "-q", "r.git", "other")
        moved = "[RULE MOVED] case/returned: back to its brief"
        run(here, "solo", "@LIST_DIR /")
        run(here, "solo", "@GIT_PULL")
        run(here, "solo", "@LIST_DIR /")
        out = run(here, "solo", "@RULE_GO case/returned 1 | the user is back")
        check("the user's words open the rule with its procedure", "[RULE MOVED] case/returned: from layer" in out and "@GIT_PULL" in out, out[-3000:])
        out = run(here, "solo", "@LIST_DIR /")
        check("a pull from before the break does not close it", moved not in out, out[-3000:])
        with open(os.path.join(other, "g.txt"), "w") as f:
            f.write("2\n")
        git(other, "add", "g.txt")
        git(other, "commit", "-qm", "two")
        git(other, "push", "-q", "origin", "HEAD:main")
        git(here, "fetch", "-q", "origin")
        out = run(here, "solo", "@GIT_PULL\n@RUN_BLOCK\necho \"read after the pull: $(cat g.txt)\"\n@END_RUN_BLOCK")
        check("a read in the same script sees what the pull brought in", "read after the pull: 2" in out, out[-3000:])
        check("the run that pulls leaves it open: what came in is not told yet", os.path.exists(os.path.join(here, "g.txt")) and moved not in out, out[-3000:])
        out = run(here, "solo", "@LIST_DIR /")
        check("the next prompt finds it back at its brief, with the reason", moved in out, out[-3000:])
        out = run(here, "solo", "@L1_REFRESH test | High")
        check("a refresh then gives back no open layer of it", "=== CASE case/returned" not in out, out[-3000:])
        out = run(here, "solo", "@RULE_GO case/returned 1 | back again")
        check("its condition opens it again the next time", "[RULE MOVED] case/returned: from layer" in out, out[-3000:])


def main():
    spec = importlib.util.spec_from_file_location("harness_under_test", HARNESS)
    h = importlib.util.module_from_spec(spec)
    try:
        spec.loader.exec_module(h)
    except ImportError:
        print("SKIP the case signal checks (in-process; the Rust test suite_ports::case_open_signals has them)")
        h = None
    text = "- **L1 Case - `[a]` (top; opens on: deadlock, work-lent) when x happens:** `do A`\n- **L1 Case - `[b]` (a) when y:** `do B`\n"
    if h is not None: check("a case line with signals still parses into name, parent, trigger and body", h.l1_cases(text) == [("a", "top", "x happens", "do A"), ("b", "a", "y", "do B")], h.l1_cases(text))
    if h is not None: check("case_signals reads the signals of the cases that name them", h.case_signals(text) == {"a": ["deadlock", "work-lent"]}, h.case_signals(text))
    # Comment (constraint): the frozen harness.py stands in archive/, away from the rules it reads by itself, so it is given them
    with open(os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "workflow_commands.txt"), encoding="utf-8") as f:
        rules = f.read()
    real = h.case_signals(rules) if h is not None else {}
    unknown = sorted({s for sigs in real.values() for s in sigs if s not in h.LAYER_SIGNALS}) if h is not None else []
    if h is not None: check("every signal a real case opens on is in the signal table", real and not unknown, (real, unknown))
    if h is not None: check("the coordination cases open on the session signals", "work-inherited" in real.get("coordination", []) and "work-borrowed" in real.get("coordination-borrow", []), real)
    with tempfile.TemporaryDirectory() as ws:
        run(ws, "alpha", "@LIST_DIR /")
        out = run(ws, "beta", "@LIST_DIR /")
        check("no case opens while none of its signals holds", "[CASE OPENED]" not in out, out[-2500:])
        path = os.path.join(ws, MEMORY_DIR, "sessions.json")
        with open(path, encoding="utf-8") as f:
            reg = json.load(f)
        reg["beta"]["inherited"] = [{"paths": ["/x.txt"], "task": "fix x", "from": "alpha"}]
        with open(path, "w", encoding="utf-8") as f:
            json.dump(reg, f)
        out = run(ws, "beta", "@LIST_DIR /")
        check("while beta holds inherited work, the footer opens the coordination case with its reason", "[CASE OPENED] the harness opened case coordination, since this chat holds inherited work" in out and "=== CASE coordination: when" in out and "@RETURN" in out, out[-3000:])
        check("its sub-cases are named, not opened", "coordination-borrow:" in out and "=== CASE coordination-borrow" not in out, out[-3000:])
        out = run(ws, "beta", "@LIST_DIR /")
        check("it is not opened again in the same rules window", "[CASE OPENED]" not in out and "=== CASE coordination" not in out, out[-2500:])
        out = run(ws, "alpha", "@LIST_DIR /")
        check("another session without the signal does not get it", "[CASE OPENED]" not in out, out[-2500:])
        out = run(ws, "beta", "@L1_REFRESH test | High\n@LIST_DIR /")
        check("a full rules print starts a new window, so the case opens again", "[CASE OPENED] the harness opened case coordination" in out, out[-3000:])
        with open(path, encoding="utf-8") as f:
            reg = json.load(f)
        reg["alpha"]["role"] = "advisor"
        with open(path, "w", encoding="utf-8") as f:
            json.dump(reg, f)
        out = run(ws, "gamma", "@LIST_DIR /")
        check("a worker in a project with an advisor gets only the short advisor case, not the whole coordination case", "[CASE OPENED] the harness opened case coordination-advisor, since alpha is the project's advisor" in out and "never wait on it for local work" in out and "=== CASE coordination: when" not in out, out[-3000:])
        out = run(ws, "alpha", "@LIST_DIR /")
        check("the advisor itself gets it with its own reason", "[CASE OPENED] the harness opened case coordination-advisor, since this chat is the project's advisor" in out and "change no product code" in out, out[-3000:])
    returned_goes_back_to_its_brief()
    print("case open: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
