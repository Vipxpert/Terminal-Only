# /llm_harness/tests/note_layers_test.py
"""Notes are layered rules: a note with ' || ' prints its brief with how to open it; @RULE_GO note/<id> 1 opens it, shows the whole note at once and in every footer after, until @RULE_GO <id> 1 folds it back; a note without ' || ' has no exit to report; another session keeps its own place; an edited note starts again from its brief."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "harness.py")
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def run(ws, session, *lines):
    COUNT[0] += 1
    text = "\n".join(["@SCRIPT [C: layers %d]" % COUNT[0], "@WORKSPACE " + ws, "@SESSION %s | %s work" % (session, session)] + list(lines)) + "\n"
    env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "CLAUDE_CODE"))}
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=env, timeout=120)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== L1 CONTRACT")[0]


def main():
    ws = tempfile.mkdtemp(prefix="harness-notelayers-")
    subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--compact", "off"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    run(ws, "alpha", "@NOTE_ADD Env: SHORT-PART || LONG-DETAIL")
    run(ws, "alpha", "@NOTE_ADD PLAIN-NOTE in one piece")
    foot = run(ws, "alpha", "@LIST_DIR /")
    check("a brief note shows its brief and how to open it", "SHORT-PART (more: @RULE_GO note/N001 1 | <why>" in foot and "LONG-DETAIL" not in foot, foot)
    moved = run(ws, "alpha", "@RULE_GO note/N001 1 | I need the detail")
    check("@RULE_GO opens it and shows the whole note at once", "[RULE MOVED] note/N001: from layer brief to layer full" in moved and "=== NOTE N001, now: Env: SHORT-PART LONG-DETAIL ===" in moved, moved)
    foot = run(ws, "alpha", "@LIST_DIR /")
    check("the next footer shows the whole note with how to fold it back", "SHORT-PART LONG-DETAIL (opened; once it is no longer needed: @RULE_GO note/N001 1" in foot, foot)
    other = run(ws, "beta", "@LIST_DIR /")
    check("another session still sees the brief", "SHORT-PART (more:" in other and "LONG-DETAIL" not in other, other)
    back = run(ws, "alpha", "@RULE_GO N001 1 | done with it")
    foot = run(ws, "alpha", "@LIST_DIR /")
    check("the bare id folds it back to the brief", "from layer full to layer brief" in back and "SHORT-PART (more:" in foot and "LONG-DETAIL" not in foot, (back, foot))
    none = run(ws, "alpha", "@RULE_GO note/N002 1 | nothing")
    check("a note in one piece has no exit to report", "[RULE ERROR] note/N002 shows no exit a chat reports" in none and "PLAIN-NOTE in one piece ===" in foot, (none, foot))
    run(ws, "alpha", "@RULE_GO note/N001 1 | again")
    run(ws, "alpha", "@NOTE_BRIEF N001 | NEWER-SHORT")
    foot = run(ws, "alpha", "@LIST_DIR /")
    check("an edited note starts again from its brief", "NEWER-SHORT (more:" in foot, foot)
    missing = run(ws, "alpha", "@RULE_GO note/N099 1 | none")
    check("a note that does not exist is no rule", "[RULE ERROR] no rule named note/N099" in missing, missing)
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
