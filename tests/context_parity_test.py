# /llm_harness/tests/context_parity_test.py
"""Output parity: the same chat's runs in the classic and the experimental context mode name the same sections and tags, so nothing the classic mode shows goes missing in the experimental one unless that run says where it went (held back, cut for @MORE). Nobody has to remember every part of the output: a section either side drops shows up here."""
import os
import re
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
RESULTS = []
SID = "55555555-2222-3333-4444-555555555555"
# Comment (decision): a section the experimental mode moves rather than drops must say so in the same run; these are the lines that say so
ACCOUNTED = ("=== OUTPUT CUT", "=== BRIEF HELD BACK", "=== BRIEF, CONTINUED", "=== UNREAD")


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-1500:])


def marks(text):
    """The names a run's output carries: each '=== NAME' section and each '[TAG]' at a line's start, without counts or paths."""
    out = set()
    for ln in text.splitlines():
        m = re.match(r"=== ([A-Z][A-Z0-9 ,'()-]*?)(?::| ===| \(|$)", ln)
        if m:
            out.add("=== " + re.sub(r"\s*\d+.*$", "", m.group(1)).strip())
        m = re.match(r"\s*\[([A-Z][A-Z0-9 _-]+)\]", ln)
        if m:
            out.add("[" + m.group(1) + "]")
        if "[LIBRARY]" in ln:
            out.update("knowledge " + k for k in re.findall(r"([a-z0-9][\w-]+) \([\w-]+\)", ln.split("new to this chat:")[-1]))
        out.update(re.findall(r"NOTE N\d+", ln))
    return out


def chat(mode):
    home = tempfile.mkdtemp(prefix="parity-home-")
    ws = tempfile.mkdtemp(prefix="parity-ws-")
    with open(os.path.join(ws, "big.txt"), "w") as f:
        f.write("\n".join("line %05d %s" % (i, "y" * 70) for i in range(60)) + "\n")
    with open(os.path.join(ws, "huge.txt"), "w") as f:
        f.write("\n".join("row %05d %s" % (i, "z" * 70) for i in range(500)) + "\n")
    env = {k: v for k, v in os.environ.items() if not k.startswith("LLM_HARNESS_") and k != "CLAUDE_CODE_SESSION_ID"}
    env.update(LLM_HARNESS_HOME=home, LLM_HARNESS_AGENT="claude-code", CLAUDE_CODE_SESSION_ID=SID, LLM_HARNESS_NO_REAL_TABS="1", LLM_HARNESS_EXPERIMENTAL_CONTEXT=mode)
    # Comment (decision): cli-redesign (PM-491): Claude Code's output is paged in every mode now (2b517db); the classic chat is the reference that gets everything in one output, so it runs unpaged
    if mode == "0":
        env["LLM_HARNESS_NO_PAGE"] = "1"
    subprocess.run(["git", "init", "-q", ws], capture_output=True)
    subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--new-turn", "ev-1"], env=env, capture_output=True, text=True, timeout=120)

    def run(body):
        p = subprocess.run([sys.executable, HARNESS], input="@WORKSPACE %s\n@SESSION p1 | parity test | tags: python\n%s\n" % (ws, body), env=env, capture_output=True, text=True, timeout=180)
        return p.stdout + p.stderr
    return run


SCRIPTS = [
    "@LIST_DIR /",
    "@NOTE_ADD own | Todo: parity check",
    "@PROBE /big.txt | Lines | 1-20",
    "@KB python",
    "@NOTE_LIST",
    "@RULES",
    "@PROBE /big.txt | Lines | 21-40",
    # Comment (decision): small results are always shown (2026-12-24), so only a run too big for the limit hides something behind @MORE, which the last check needs
    "@PROBE /huge.txt | Lines | all\n@VERDICTS",
]
classic, experimental = chat("0"), chat("1")
# Comment (decision): some output rides over several runs (knowledge batches, the brief's parts) and the experimental mode may deliver it on a different run, @MORE included, so the check is on everything the chat received by the end, not run by run
seen_a, seen_b, seen_unread = set(), set(), set()
for i, body in enumerate(SCRIPTS):
    a, b = classic(body), experimental(body)
    # Comment (decision): a run that says its results were cut is read to the end with @MORE, as the chat is told to, so a section counts as kept only when the chat can actually reach it, not because some line said "held back"
    got, reads = b, 0
    while any(x in got.split("=== THIS SESSION")[0] for x in ("=== OUTPUT CUT", "=== UNREAD")) and reads < 6:
        more = experimental("@MORE")
        got += more
        reads += 1
        if "nothing waits" in more:
            break
    seen_a |= marks(a)
    seen_b |= marks(got)
    seen_unread |= marks(b)
    if os.environ.get("PARITY_VERBOSE"):
        print("  run %d: classic %d marks, experimental %d after %d @MORE" % (i + 1, len(marks(a)), len(marks(got)), reads))
missing = sorted(seen_a - seen_b)
check("every section, tag, note and knowledge entry the classic chat received also reached the experimental chat (%d items)" % len(seen_a), not missing, "missing in experimental: %s" % missing)
check("the comparison saw knowledge entries, not just section names", any(m.startswith("knowledge ") for m in seen_a), sorted(seen_a))
check("and it can fail: a chat that never reads @MORE misses items the classic chat got", seen_a - seen_unread, sorted(seen_a - seen_unread))
print("context parity: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
