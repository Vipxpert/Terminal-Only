# /llm_harness/tests/kb_touch_test.py
"""Knowledge-by-relevance test for llm_harness: a file a script changes or reads names the library technology it uses: once per session, when this session has read nothing on it, how many entries the library has; once per rules window, when it has, the ids it read or added before; a '*' technology and a file of no technology say nothing."""
import os, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
DROP = ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "CODEX_SESSION_ID", "CODEX_THREAD_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_KNOWLEDGE", "LLM_HARNESS_COMPACT_MAX_TURNS")
RESULTS = []
COUNT = [0]
ENTRY = "## %s\ntags: %s, high-confidence\nsymptom: s\ntrap: t\nfix: f\nobserved: o\nvariables: v\nverified: tested\n"


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def kb_lines(out):
    return [l for l in out.split("\n") if l.startswith("  [KB HELD]") or l.startswith("  [KB UNREAD]")]


def restore(out):
    return next((l for l in out.split("\n") if l.startswith("[L1-Restore]")), "")


def main():
    ws = tempfile.mkdtemp(prefix="harness-kb-touch-")
    lib = tempfile.mkdtemp(prefix="harness-kb-touch-lib-")
    with open(os.path.join(lib, "demo.txt"), "w") as f:
        f.write("# tech: demo\n# detect: demolib\n\n" + ENTRY % ("demo-one", "demo") + "\n" + ENTRY % ("demo-two", "demo"))
    with open(os.path.join(lib, "always.txt"), "w") as f:
        f.write("# tech: always\n# detect: *\n\n" + ENTRY % ("always-one", "always"))
    env = dict({k: v for k, v in os.environ.items() if k not in DROP}, LLM_HARNESS_KNOWLEDGE=lib)

    def run(*lines):
        COUNT[0] += 1
        text = "\n".join(["@SCRIPT [P: kb touch %d]" % COUNT[0], "@WORKSPACE " + ws, "@SESSION alpha | kb touch test", "@SCOPE t | *.py, notes.txt"] + list(lines)) + "\n"
        p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env)
        return p.stdout.decode("utf-8", "replace").replace("\r", "")

    def new(name, body):
        return ["@NEW_FILE /" + name, body, "@END_NEW_FILE"]

    run("@LIST_DIR /")
    o = run(*new("app.py", "import demolib\nprint(1)"))
    k = kb_lines(o)
    check("a changed file of a technology never read says the library has entries on it", len(k) == 1 and "[KB UNREAD] /app.py uses demo" in k[0] and "2 entries" in k[0] and "@KB demo" in k[0], o)
    check("a '*' technology says nothing", "always" not in "\n".join(k), k)
    o = run(*new("app2.py", "import demolib"))
    check("the unread hint comes once per session", not kb_lines(o), kb_lines(o))
    o = run(*new("notes.txt", "plain text"))
    check("a file of no technology says nothing", not kb_lines(o), kb_lines(o))
    run("@HELP KB demo-one")
    run("@L1_REFRESH test of the held knowledge | High", "@LIST_DIR /")
    o = run(*new("app3.py", "from demolib import x"))
    k = kb_lines(o)
    check("in a new rules window a changed file names the entries this session read before", len(k) == 1 and "[KB HELD] /app3.py uses demo" in k[0] and "demo-one" in k[0] and "demo-two" not in k[0], o)
    o1 = run(*new("app4.py", "import demolib"))
    o2 = run("@PROBE /app.py | Lines | all")
    o3 = run(*new("app5.py", "import demolib"))
    check("it is said once per rules window, for changes and reads alike", not kb_lines(o1) and not kb_lines(o2) and not kb_lines(o3), kb_lines(o1) + kb_lines(o2) + kb_lines(o3))
    r2 = run("@L1_REFRESH second refresh | High", "@LIST_DIR /")
    # Comment (decision): cli-redesign (PM-422, the owner): a refresh gives back the exact text that would get lost, so held knowledge comes back in full on a refresh; naming or counting stays right only on an ordinary run
    check("a full print brings back held knowledge whose technology a file touched since the last one, in full", "KB demo-one (demo): tags: demo, high-confidence | symptom: s | trap: t | fix: f" in r2, r2[-2500:])
    o = run("@PROBE /app.py | Lines | all")
    k = kb_lines(o)
    check("a read is enough to bring it back in the next rules window", len(k) == 1 and "[KB HELD] /app.py uses demo" in k[0], o)
    run("@L1_REFRESH third refresh | High", "@LIST_DIR /")
    r4 = run("@L1_REFRESH fourth refresh | High", "@LIST_DIR /")
    check("a refresh gives held knowledge back in full even when no file of its technology was touched", "KB demo-one (demo): tags: demo, high-confidence | symptom: s | trap: t | fix: f" in r4, r4[-2500:])
    o = run("@LIST_DIR /")
    check("an ordinary run after it stays short: the entry is not repeated", "symptom: s | trap: t" not in o, o[-1500:])
    print("test workspace: " + ws)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
