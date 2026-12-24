# /llm_harness/tests/brief_size_test.py
"""Outputs under the host's limit: a run whose output would pass OUTPUT_BUDGET moves its once-per-chat sections (syntax card, workflow) to a spool, keeping its results and the rules footer; later runs carry the spool's next part before their footer while there is room, in whole lines, until it is empty. The first part runs the given harness as a host chat (Claude Code) sends it scripts; the rest calls harness.py's pager on made-up text and is skipped for a program that is not harness.py."""
import os, re, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="harness-brief-home-")
os.environ["LLM_HARNESS_EXPERIMENTAL_CONTEXT"] = "1"
for k in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION"):
    os.environ.pop(k, None)
# Comment (constraint): the host saves an output past about 30,000 characters to a file the chat cannot read (the harness names this limit in its OUTPUT CUT line); every output must stay under it
HOST_LIMIT = 30000
RESULTS = []
STEP = [0]


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-800:])


def chat(ws, line):
    STEP[0] += 1
    script = "@SCRIPT [R: step %d]\n@WORKSPACE %s\n@SESSION brief | output size\n%s\n" % (STEP[0], ws, line)
    env = dict(os.environ, CLAUDE_CODE_SESSION_ID="brief-host", LLM_HARNESS_NO_PROMPT="1")
    return subprocess.run([sys.executable, HARNESS], input=script.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=env, cwd=ws, timeout=180).stdout.decode("utf-8", "replace").replace("\r", "")


def program():
    ws = tempfile.mkdtemp(prefix="harness-brief-")
    with open(os.path.join(ws, "big.txt"), "w") as f:
        f.write("".join("result line %05d %s\n" % (i, "x" * 60) for i in range(600)))
    first = chat(ws, "@LIST_DIR /")
    check("a new chat's first run, rules and all, stays under the host's limit with its footer", len(first) <= HOST_LIMIT and "=== THIS SESSION: brief" in first, len(first))
    check("a new chat's first run keeps its own results, while the rest of the brief waits", "big.txt" in first.split("=== THIS SESSION")[0] and "=== OUTPUT CUT" not in first, first[:600])
    held = "RULES CONTINUED" in first or "BRIEF HELD BACK" in first
    parts, done, sizes = 0, not held, []
    while not done and parts < 10:
        out = chat(ws, "@LIST_DIR /")
        parts += 1
        sizes.append(len(out))
        at = out.find("BRIEF, CONTINUED")
        if at < 0 or at > out.find("=== THIS SESSION") or len(out) > HOST_LIMIT:
            break
        done = "this is its last part" in out
    check("what the first run held back comes on the next runs, each under the limit, its last part said", held and done, (held, parts, sizes))
    cut = chat(ws, "@PROBE /big.txt | Lines | all")
    shown = set(re.findall(r"result line (\d{5})", cut.split("=== OUTPUT CUT")[0]))
    check("results past the limit are cut at a line, the footer kept whole and the run told to send @MORE", len(cut) <= HOST_LIMIT and "=== OUTPUT CUT" in cut and "@MORE" in cut and "=== THIS SESSION: brief" in cut.split("=== OUTPUT CUT")[1] and 0 < len(shown) < 600, (len(cut), len(shown)))
    seen, rounds, last = list(shown), 0, False
    while rounds < 10 and not last:
        out = chat(ws, "@MORE")
        rounds += 1
        if len(out) > HOST_LIMIT or "nothing waits" in out:
            break
        seen += re.findall(r"result line (\d{5})", out)
        last = "this is the last part" in out
    check("@MORE gives the rest back in parts, each under the limit, until the last: every line once", last and rounds > 1 and sorted(seen) == ["%05d" % i for i in range(600)], (last, rounds, len(seen), len(set(seen))))
    check("after the last part @MORE says nothing waits", "nothing waits" in chat(ws, "@MORE"))


program()
# Comment: the pager's own checks on made-up text are the Rust tests suite_ports_install::brief_size_pages and brief_size_held_output
print("brief size: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
