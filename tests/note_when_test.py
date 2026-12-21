# /llm_harness.swarm-readme-intro-integrate/tests/note_when_test.py
"""A note's condition is decided by the harness: '(when: sessions) <text>' stays out of the footer while only one session exists and prints, saying why, once another appears; a condition the harness does not know is named and left out; the note's layered rule opens on a signal and goes back to waiting once none of them holds."""
import importlib.util, os, subprocess, sys, tempfile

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
    text = "\n".join(["@SCRIPT [C: when %d]" % COUNT[0], "@WORKSPACE " + ws, "@SESSION %s | %s work" % (session, session)] + list(lines)) + "\n"
    env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "CLAUDE_CODE"))}
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=env, timeout=120)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== L1 CONTRACT")[0]


def main():
    ws = tempfile.mkdtemp(prefix="harness-notewhen-")
    subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--compact", "off"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    run(ws, "alpha", "@NOTE_ADD (when: sessions) COORDINATE with the other chats first")
    run(ws, "alpha", "@NOTE_ADD (when: no-such-signal) ODD-NOTE stays visible")
    foot = run(ws, "alpha", "@LIST_DIR /")
    check("while its condition does not hold the note stays out of the footer", "COORDINATE" not in foot, foot)
    check("an unknown condition is named and left out, so the note shows", "ODD-NOTE stays visible [condition no-such-signal is no signal the harness knows" in foot, foot)
    run(ws, "beta", "@LIST_DIR /")
    foot = run(ws, "alpha", "@LIST_DIR /")
    check("once another session exists the harness shows it, saying why", "its condition holds now: multiple sessions" in foot and "COORDINATE with the other chats first ===" in foot, foot)
    foot = run(ws, "alpha", "@LIST_DIR /")
    check("it stays shown while the condition holds", "COORDINATE with the other chats first ===" in foot, foot)
    os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="harness-notewhen-home-")
    spec = importlib.util.spec_from_file_location("lh_note_when", HARNESS)
    m = importlib.util.module_from_spec(spec)
    try:
        spec.loader.exec_module(m)
    except ImportError:
        print("SKIP the layer checks (in-process; the Rust test suite_ports::note_when has them)")
        sys.exit(0 if all(RESULTS) else 1)
    r = m.note_rule({"id": "N9", "text": "(when: ledger, dirty) SHORT || LONG"})
    pos, _ = m.layer_step(r, None, [])
    check("a conditioned note waits while none of its signals holds", pos["at"] == "waiting", pos)
    pos, fired = m.layer_step(r, pos, ["dirty"])
    check("a signal opens it at its brief", pos["at"] == "brief" and fired is not None, pos)
    pos, fired = m.layer_step(r, pos, [])
    check("it goes back to waiting once none holds", pos["at"] == "waiting", pos)
    check("its rule passes the layered rule checks", not m.layer_rule_check(r), m.layer_rule_check(r))
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
