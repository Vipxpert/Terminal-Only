# /llm_harness/tests/repeat_less_test.py
"""Repeat-less test for llm_harness: footer lines explain themselves once per rules window and then print short, a full print (refresh, a new host chat) explains them again and restores the cases opened before, the case index stays in view on compact turns, @HELP TAG explains a tag, an exact knowledge id prints its entry, and knowledge files are checked for lines the library would drop."""
import importlib.util, os, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
DROP = ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "CODEX_SESSION_ID", "CODEX_THREAD_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_KNOWLEDGE", "LLM_HARNESS_COMPACT_MAX_TURNS")
ENV = {k: v for k, v in os.environ.items() if k not in DROP}
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def run(ws, session, *lines, **env_extra):
    COUNT[0] += 1
    text = "\n".join(["@SCRIPT [P: repeat less %d]" % COUNT[0], "@WORKSPACE " + ws, "@SESSION %s | repeat less test" % session] + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=dict(ENV, **env_extra))
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def line(out, start):
    return next((l for l in out.split("\n") if l.startswith(start)), "")


ENTRY = "## %s\ntags: %s\nsymptom: s\ntrap: t\nfix: f\nobserved: o\nvariables: v\nverified: tested\n"


def main():
    spec = importlib.util.spec_from_file_location("harness_under_test", HARNESS)
    hh = importlib.util.module_from_spec(spec)
    try:
        spec.loader.exec_module(hh)
    except ImportError:
        print("SKIP the knowledge format checks (in-process; the Rust test suite_ports::repeat_less has them)")
        hh = None
    ws = tempfile.mkdtemp(prefix="harness-repeat-less-")
    run(ws, "beta", "@LIST_DIR /")
    r1 = run(ws, "alpha", "@SCOPE alpha work | a.py, b.py", "@LIST_DIR /")
    r2 = run(ws, "alpha", "@LIST_DIR /")
    s1, s2 = line(r1, "=== THIS SESSION:"), line(r2, "=== THIS SESSION:")
    check("the first footer lists this chat's scope paths and explains the session list", "a.py, b.py" in s1 and "@SESSIONS lists each one's aim" in line(r1, "=== OTHER SESSIONS:"), r1)
    check("the next footer gives the path count and leaves the session list hint out", "2 paths, listed in full earlier in this rules window" in s2 and "a.py" not in s2 and "@SESSIONS lists" not in line(r2, "=== OTHER SESSIONS:"), s2 + "\n" + line(r2, "=== OTHER SESSIONS:"))
    check("a compact turn omits the unchanged case index and syntax line with the other unchanged rules", "[L1-Cases]" not in r2 and "[L1-Syntax]" not in r2 and "[L1-Scope]" not in r2 and "@HELP TAG <name>" in line(r2, "[L1-Compact]"), r2)
    r3 = run(ws, "alpha", "@SCOPE alpha work | a.py, b.py, c.py", "@LIST_DIR /")
    check("a changed scope is listed in full again", "a.py, b.py, c.py" in line(r3, "=== THIS SESSION:"), line(r3, "=== THIS SESSION:"))
    run(ws, "alpha", "@HELP CASE advisor")
    r5 = run(ws, "alpha", "@L1_REFRESH test of the restore | High", "@LIST_DIR /")
    check("a refresh lists the scope in full, explains the session list and restores the cases opened before", "a.py, b.py, c.py" in line(r5, "=== THIS SESSION:") and "@SESSIONS lists" in r5 and "case/advisor" in r5, r5)
    r6 = run(ws, "alpha", "@L1_REFRESH second refresh | High", "@LIST_DIR /")
    # Comment (decision): cli-redesign (PM-442, the owner): what a refresh gives back stands in the chat again and the next compaction loses it again, so an opened case comes back at every refresh (the old drop-off rule went)
    check("an opened case comes back at the next refresh too", "case/advisor" in r6, r6[-2000:])
    r7 = run(ws, "alpha", "@HELP TAG checkpoint")
    check("@HELP TAG explains a footer tag", "=== TAG checkpoint ===" in r7 and "the user reviews it when back" in r7, r7)
    g1 = run(ws, "gamma", "@LIST_DIR /", LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION="chat-one")
    g2 = run(ws, "gamma", "@LIST_DIR /", LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION="chat-two")
    check("a new host chat on a session briefed elsewhere gets the full rules", "[L1-Harness]" in g1 and "NEW CHAT" in g2 and "[L1-Harness]" in g2 and "reason: new host chat" in g2, g2)
    check("a full print restores no state line's meaning (only event tags)", "OTHER SESSIONS =" not in line(r5, "[L1-Restore]") and "OTHER SESSIONS =" not in line(g2, "[L1-Restore]"), line(r5, "[L1-Restore]") + "\n" + line(g2, "[L1-Restore]"))
    lib = os.path.join(ws, "knowledge")
    good = "# tech: demo\n\n" + ENTRY % ("demo-good", "demo, high-confidence")
    bad = good + (ENTRY % ("demo-bad", "demo, high-confidence, low-confidence")).replace("observed: o", "observerd: o") + "wrapped line without indent\n"
    probs = hh.kb_format_problems(bad) if hh is not None else []
    if hh is not None: check("the knowledge check names a misspelt field, an unindented line and two confidence tags", len(probs) == 1 and "demo-bad" in probs[0] and "unknown field" in probs[0] and "not indented" in probs[0] and "2 confidence tags" in probs[0] and "missing observed" in probs[0], probs)
    if hh is not None: check("strict mode wants a confidence tag; the plain mode does not", hh.kb_format_problems(ENTRY % ("x-y", "demo")) and not hh.kb_format_problems(ENTRY % ("x-y", "demo"), strict=False), "")
    k1 = run(ws, "delta", "@SCOPE kb | knowledge/demo.txt", "@NEW_FILE /knowledge/demo.txt", bad.rstrip("\n"), "@END_NEW_FILE")
    check("writing a knowledge file reports its format problems", "[KB FORMAT] /knowledge/demo.txt" in k1 and "demo-bad" in line(k1, "  [KB FORMAT]") and "demo-good" not in line(k1, "  [KB FORMAT]"), k1)
    k2 = run(ws, "delta", "@HELP KB demo-good", LLM_HARNESS_KNOWLEDGE=lib)
    check("an exact knowledge id prints that entry", "[demo] demo-good" in k2 and "demo-bad" not in k2.split("=== KNOWLEDGE ===")[-1].split("===")[0], k2)
    # Comment: the refresh reads the same library the entry was read from (lib), so it can give the entry's text back
    k3 = run(ws, "delta", "@L1_REFRESH test of the knowledge restore | High", "@LIST_DIR /", LLM_HARNESS_KNOWLEDGE=lib)
    # Comment (decision): cli-redesign (PM-422, the owner): a refresh gives back the exact text that would get lost, so an entry read comes back in full, not by its name; naming stays right only on an ordinary run, which must stay short
    check("a full print gives back the knowledge entries read since the last one, in full", "KB demo-good (demo): tags: demo, high-confidence | symptom: s | trap: t | fix: f | observed: o | variables: v | verified: tested" in k3, [l[:240] for l in k3.split("\n") if "demo-good" in l or "Restore" in l])
    k3b = run(ws, "delta", "@LIST_DIR /")
    check("an ordinary run after it does not repeat the entry", "symptom: s | trap: t" not in k3b, k3b[-1500:])
    run(ws, "epsilon", "@LIST_DIR /")
    run(ws, "epsilon", "@SCOPE kb2 | knowledge/other.txt", "@NEW_FILE /knowledge/other.txt", ("# tech: other\n\n" + ENTRY % ("other-added", "other, high-confidence")).rstrip("\n"), "@END_NEW_FILE")
    k4 = run(ws, "epsilon", "@L1_REFRESH test of the added-knowledge restore | High", "@LIST_DIR /", LLM_HARNESS_KNOWLEDGE=lib)
    k5 = run(ws, "epsilon", "@L1_REFRESH second refresh | High", "@LIST_DIR /", LLM_HARNESS_KNOWLEDGE=lib)
    check("an entry the session wrote comes back in full at the next full print", "KB other-added (other): tags: other, high-confidence | symptom: s" in k4, [l[:240] for l in k4.split("\n") if "other-added" in l or "Restore" in l])
    k6 = run(ws, "epsilon", "@L1_REFRESH third refresh | High", "@LIST_DIR /", LLM_HARNESS_KNOWLEDGE=lib)
    check("and comes back in full at the second and third refresh too", all("KB other-added (other): tags: other, high-confidence | symptom: s" in k for k in (k5, k6)), [l[:200] for l in (k5 + k6).split("\n") if "other-added" in l or "Restore" in l])
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
