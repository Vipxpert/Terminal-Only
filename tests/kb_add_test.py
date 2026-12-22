# /llm_harness/tests/kb_add_test.py
"""Knowledge-add test for llm_harness: '@KB add <technology>', an entry and @END_KB add a checked entry to the inbox from any project, searchable at once; a repeated id or a missing field is refused with nothing written; it works in auto-shell; @HELP @KB shows the add form; '@KB add ...' without @END_KB stays a search; an entry the library already has drops out of the inbox."""
import os, subprocess, sys, tempfile
from harness_source import project_dir
MEMORY_DIR = project_dir()

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
RESULTS = []
ENTRY = """## vite-env-prefix
tags: vite, env, high-confidence
symptom: import.meta.env.API_URL is undefined in the browser build
trap: assuming every .env variable reaches client code
fix: prefix client variables with VITE_ or set envPrefix
observed: a chat on Windows, 2026-12-08
variables: none
verified: the build printed the value after the rename"""
LIB = """# tech: vite
# detect: vite

## vite-old-entry
tags: vite, medium-confidence
symptom: s
trap: t
fix: f
observed: o
variables: v
verified: y
"""


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def run(ws, env, *lines):
    text = "\n".join(["@WORKSPACE " + ws, "@SESSION kbtest | knowledge add"] + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode(), env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def main():
    home, lib, ws = tempfile.mkdtemp(prefix="kb-home-"), tempfile.mkdtemp(prefix="kb-lib-"), tempfile.mkdtemp(prefix="kb-ws-")
    with open(os.path.join(lib, "vite.txt"), "w") as f:
        f.write(LIB)
    env = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
    env.update(LLM_HARNESS_HOME=home, LLM_HARNESS_KNOWLEDGE=lib, LLM_HARNESS_KB_GLOBAL="0")
    proj_kb = os.path.join(ws, MEMORY_DIR, "knowledge", "vite.txt")
    inbox = os.path.join(home, "kb_inbox", "vite.txt")
    out = run(ws, env, "@KB add vite", ENTRY, "@END_KB", "@KB vite-env-prefix")
    check("an entry with every field is saved to project-local .llm_harness/knowledge and found by @KB in the same script", "[KB ADDED] vite-env-prefix" in out and os.path.isfile(proj_kb) and not os.path.exists(inbox) and "envPrefix" in out.split("[KB ADDED]")[1], out)
    before = open(proj_kb).read()
    out = run(ws, env, "@KB add global vite", ENTRY.replace("vite-env-prefix", "vite-global-denied"), "@END_KB")
    check("a non-contributor is refused from contributing to global knowledge", "[KB REFUSED]" in out and "contributor or owner of Terminal-Only" in out and not os.path.exists(inbox), out)
    out = run(ws, env, "@KB add vite", ENTRY, "@END_KB")
    check("a repeated id is refused and nothing is written", "[KB REFUSED]" in out and "already in the library" in out and open(proj_kb).read() == before, out)
    out = run(ws, env, "@KB add vite", "## vite-thin", "tags: vite, high-confidence", "symptom: s", "@END_KB")
    check("an entry missing fields is refused with the missing ones named", "[KB REFUSED]" in out and "missing" in out and "trap" in out and open(proj_kb).read() == before, out)
    agent = dict(env, LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION="h1")
    out = run(ws, agent, "@KB add vite", ENTRY.replace("vite-env-prefix", "vite-agent-entry"), "@END_KB")
    check("auto-shell adds a project-specific entry too", "[KB ADDED] vite-agent-entry" in out, out)
    contrib = dict(env, LLM_HARNESS_KB_GLOBAL="1")
    out = run(ws, contrib, "@KB add global vite", ENTRY.replace("vite-env-prefix", "vite-global-ok"), "@END_KB", "@KB vite-global-ok")
    check("a Terminal-Only owner/contributor can add to global knowledge via '@KB add global <tech>'", "[KB ADDED] vite-global-ok" in out and os.path.isfile(inbox) and "envPrefix" in out.split("[KB ADDED]")[1], out)
    out = run(ws, env, "@HELP @KB")
    check("@HELP @KB prints the add form before the catalog", "@KB add <technology>" in out and "@END_KB" in out and out.find("@KB add") < out.find("pitfalls that AIs keep falling into"), out)
    out = run(ws, env, "@KB add listener events")
    check("'@KB add ...' without @END_KB stays a search", "=== KNOWLEDGE" in out and "[KB ADDED]" not in out and "[KB REFUSED]" not in out, out)
    with open(os.path.join(lib, "vite.txt"), "a") as f:
        f.write("\n" + ENTRY + "\n")
    out = run(ws, env, "@KB vite-env-prefix")
    check("an entry the global library already has drops out of project/inbox copies, shown once", out.count("[vite] vite-env-prefix") == 1, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
