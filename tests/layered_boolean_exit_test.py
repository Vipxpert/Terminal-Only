# /llm_harness/tests/layered_boolean_exit_test.py
"""Combined exits of layered rules (all, any, none, xor, not over signals and words), on the Rust engine: a chat's report waits for what the code checks, says what is missing, keeps its number, moves the rule by itself once the rest holds (also when a commit in the same script makes it hold), and is forgotten after the move; a bad combination is refused at import."""
import json
from harness_source import project_dir
MEMORY_DIR = project_dir()
import os
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
EXE = "llm_harness_engine" + (".exe" if os.name == "nt" else "")
SPOTS = [os.environ.get("LLM_HARNESS_ENGINE", "")] + [os.path.join(d, p, EXE) for d in (os.path.dirname(os.path.dirname(os.environ.get("LLM_RUST_BIN", ""))), "/tmp/cargo-target", os.path.join(ROOT, "rust", "target")) for p in ("debug", "release")]
ENGINE = next((p for p in SPOTS if p and os.path.isfile(p)), None)
if not ENGINE or os.name == "nt":
    print("SKIP needs a built rust engine and a pseudo-terminal")
    sys.exit(0)
TMP = os.path.realpath(tempfile.mkdtemp(prefix="bool-exit-"))
WS = os.path.join(TMP, "ws")
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
ENV.update(LLM_HARNESS_HOME=os.path.join(TMP, "home"), LLM_HARNESS_PERSONAL_SKILLS=os.path.join(TMP, "personal"), LLM_HARNESS_SKILLS=os.path.join(TMP, "hskills"), LLM_HARNESS_FETCH="0", LLM_HARNESS_NO_REAL_TABS="1", LLM_HARNESS_DESK_TEST_TAB="1")
for who in ("AUTHOR", "COMMITTER"):
    ENV.update({"GIT_%s_NAME" % who: "t", "GIT_%s_EMAIL" % who: "t@t"})
AGENT = dict(ENV, LLM_HARNESS_AGENT="claude-code", CLAUDE_CODE_SESSION_ID="0a0a0a0a-0000-4000-8000-000000000002")
READY, SURE = "the work is ready to close", "the user agreed"
W = lambda text: {"words": text}
SKILL = {"id": "gates", "kind": "skill", "description": "combined exits", "rules": [
    {"id": "close", "layers": [{"id": "wait", "text": "", "exits": [{"when": {"all": [W(READY), {"not": "dirty"}]}, "go": "next"}]},
                               {"id": "steps", "text": "Write the closing note.", "exits": [{"when": W("it is closed"), "go": "first"}]}]},
    {"id": "both", "layers": [{"id": "ask", "text": "Two things first.", "exits": [{"when": {"all": [W(READY), W(SURE)]}, "go": "next"}]},
                              {"id": "go", "text": "Both are in.", "exits": [{"when": W("start over"), "go": "first"}]}]}]}
RESULTS = []
STEP = [0]


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n    " + str(out)[-2200:].replace("\n", "\n    ")))


def git(*a):
    return subprocess.run(["git"] + list(a), cwd=WS, env=ENV, check=True, capture_output=True, text=True).stdout.strip()


def cli(*a):
    r = subprocess.run([ENGINE, "--workspace", WS] + list(a), cwd=WS, env=ENV, capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=60)
    return r.stdout + r.stderr


def chat(*lines):
    STEP[0] += 1
    text = "\n".join(["@SCRIPT [C: step %d]" % STEP[0], "@SESSION worker | gate work", "@WORKSPACE " + WS] + list(lines) + [""])
    r = subprocess.run([ENGINE], input=text, cwd=WS, env=AGENT, capture_output=True, text=True, timeout=60)
    return r.stdout + r.stderr


def edit(old, new):
    return "@FILE /a.txt\n@HUNK TOP | edit\n=== OLD ===\n%s\n=== NEW ===\n%s\n=== END ===" % (old, new)


def commit(text):
    return "@GIT_COMMIT %s\n/a.txt\n@END_GIT_COMMIT\n@DESK --recommend k | a test" % text


def approve(name):
    import pty, select, time
    pid, fd = pty.fork()
    if pid == 0:
        os.chdir(WS)
        os.execve(ENGINE, [ENGINE, "--skills", WS, "approve", name], ENV)
    out, sent, end = b"", False, time.time() + 30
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
    os.waitpid(pid, 0)
    return sent, out.decode("utf-8", "replace")


def imported(skill):
    p = os.path.join(TMP, "skill.json")
    with open(p, "w") as f:
        json.dump(skill, f)
    r = subprocess.run([ENGINE, "--context-import", p], cwd=WS, env=ENV, capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=60)
    return r.stdout + r.stderr


INST = os.path.join(TMP, "install")
os.makedirs(INST)
with open(os.path.join(INST, "harness.py"), "w") as f:
    f.write("# the engine only takes the folder of this name\n")
with open(os.path.join(INST, "workflow_commands.txt"), "w", encoding="utf-8") as f:
    f.write("- **L1 Rule - `[L1-Alpha]`:** `the full alpha rule with every detail`\n")
for e in (ENV, AGENT):
    e["LLM_HARNESS_SELF"] = os.path.join(INST, "harness.py")
os.makedirs(os.path.join(WS, MEMORY_DIR))
with open(os.path.join(WS, "a.txt"), "w") as f:
    f.write("# /ws/a.txt\none\n")
with open(os.path.join(WS, MEMORY_DIR, "git.json"), "w") as f:
    f.write('{"version": 1, "work_mode": "solo"}\n')
git("init", "-q", "-b", "main")
bad = json.loads(json.dumps(SKILL))
bad["rules"][0]["layers"][0]["exits"][0]["when"] = {"all": [W("x"), "no-such-signal", {"any": ["dirty", {"all": ["dirty", "failed"]}]}]}
out = imported(bad)
check("an unknown signal and a third list level are refused at import", "no-such-signal, which the code never sends" in out and "more than 2 deep" in out and not os.path.exists(os.path.join(WS, ".agents", "skills", "gates")), out)
out = imported(SKILL)
md = os.path.join(WS, ".agents", "skills", "gates", "SKILL.md")
check("a combined exit is imported, and SKILL.md writes it out", os.path.isfile(md) and 'when "%s" and not dirty' % READY in open(md, encoding="utf-8").read(), out)
sent, said = approve("gates")
check("the user approves the skill", sent, said)
git("add", ".")
git("commit", "-qm", "start")
first = chat("@ROLE maker | delivers the change | ends when it is in", "@SCOPE gate work | a.txt")
check("the chat sees only the situation it can report", "gates/close: 1) " + READY in first and "not dirty" not in first, first)
out = cli("--trust", "worker", "--no-sandbox")
check("the chat is trusted", git("rev-parse", "--abbrev-ref", "HEAD").startswith("trust/"), out)

chat(edit("one", "two"), "@LIST_DIR /")
out = chat("@RULE_GO gates/close 1 | tests pass")
check("a report whose other half fails stays, and names the signal", "[RULE STAY] gates/close" in out and "waiting on signal(dirty)=true" in out and "[RULE MOVED]" not in out, out)
out = chat("@L1_REFRESH test | High")
check("the noted report keeps its number and shows as reported", "1) %s (reported; waiting on the rest)" % READY in out, out)
out = chat(commit("test: two"), "@LIST_DIR /")
check("the commit makes the rest true, and the rule moves by itself", "Write the closing note." in out and "now true: " in out, out)
out = chat("@RULE_GO gates/close 1 | closed")
check("its word exit goes back to the first layer", "[RULE MOVED] gates/close: from layer steps to layer wait" in out, out)
out = chat("@L1_REFRESH test | High")
check("the earlier report is forgotten after the move", "1) " + READY in out and "(reported" not in out and "Write the closing note." not in out, out)

out = chat(edit("two", "three"), "@LIST_DIR /")
out = chat("@RULE_GO gates/close 1 | ready again", commit("test: three"))
check("a report and the commit it waits for in one script still move the rule", "Write the closing note." in out, out)
chat("@RULE_GO gates/close 1 | closed")
out = chat("@RULE_GO gates/close 1 | nothing is open")
check("a report whose rest already holds moves at once", "[RULE MOVED] gates/close: from layer wait to layer steps" in out, out)

out = chat("@RULE_GO gates/both 1, 2 | both are true")
check("two situations of one exit can be reported together by their shown numbers", "[RULE STAY] gates/both" in out and "[RULE MOVED] gates/both: from layer ask to layer go" in out, out)
print("layered boolean exits: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
