# /llm_harness.swarm-readme-intro-integrate/tests/kb_new_entries_test.py
"""The knowledge footer: a chat's first run names the technologies on file, a run with nothing new prints nothing, an entry added to the library is announced once as [KNOWLEDGE NEW] with its technology and tags (confidence tags left out), and the starter set answers @KB starter."""
import os, subprocess, sys, tempfile, uuid

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(REPO, "harness.py")
RESULTS = []
ENTRY = "\n## %s\ntags: %s, high-confidence\nsymptom: s\ntrap: t\nfix: f\nverified: test\n"


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        print("    " + repr(out)[-900:])


def run(ws, session, body, env=None):
    script = "@SESSION %s | test knowledge footer\n@WORKSPACE %s\n%s\n" % (session, ws, body)
    p = subprocess.run([sys.executable, HARNESS], input=script, text=True, capture_output=True, encoding="utf-8", env=env)
    return p.stdout + p.stderr


def main():
    session = "kbnew-" + uuid.uuid4().hex[:8]
    with tempfile.TemporaryDirectory() as ws, tempfile.TemporaryDirectory() as kb:
        lib = os.path.join(kb, "always.txt")
        with open(lib, "w", encoding="utf-8") as f:
            f.write("# tech: always\n# detect: *\n" + ENTRY % ("always-one", "alpha"))
        env = dict(os.environ, LLM_HARNESS_KNOWLEDGE=kb)
        out = run(ws, session, "@LIST_DIR /", env)
        check("a chat's first run names the technologies on file", "[KNOWLEDGE] pitfalls on file for what this project uses: always" in out and "[KNOWLEDGE NEW]" not in out, out[-1500:])
        out = run(ws, session, "@LIST_DIR /", env)
        check("nothing new prints nothing", "[KNOWLEDGE" not in out, out[-1500:])
        with open(lib, "a", encoding="utf-8") as f:
            f.write(ENTRY % ("always-two", "beta, gamma-ray"))
        out = run(ws, session, "@LIST_DIR /", env)
        check("an added entry is announced once with its technology and tags", "[KNOWLEDGE NEW] 1 entry added since this chat last looked (always; tags: beta, gamma-ray)" in out and "high-confidence" not in out.split("[KNOWLEDGE NEW]")[1].split("\n")[0], out[-1500:])
        out = run(ws, session, "@LIST_DIR /", env)
        check("and not again", "[KNOWLEDGE" not in out, out[-1500:])
    with tempfile.TemporaryDirectory() as ws:
        out = run(ws, "kbstart-" + uuid.uuid4().hex[:8], "@KB starter ci deploy")
        check("@KB starter finds the starter set", "[starter] starter-ci-before-scale" in out, out[:2500])
        out = run(ws, "kbstart-" + uuid.uuid4().hex[:8], "@LIST_DIR /")
        check("the first hint names the starter search", "@KB starter <topic words>" in out, out[-1500:])
    print("knowledge footer: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
