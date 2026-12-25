# /llm_harness/tests/advisor_test.py
"""Advisor test for llm_harness: @ROLE advisor makes a session the project's advisor, which claims no files; a second advisor and an advisor that holds code are refused; the ba lens (advisor+worker) may claim docs/prototypes/ and docs/specs/ but neither code nor other docs, and writes an HTML prototype there; every worker's footer names the advisor, and asking for the worker role back is a role change, so it waits for the user's --session-role."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def run(ws, session, *lines):
    COUNT[0] += 1
    text = "\n".join(["@SCRIPT [C: advisor %d]" % COUNT[0], "@WORKSPACE " + ws, "@SESSION %s | %s work" % (session, session)] + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== L1 CONTRACT")[0]


def main():
    ws = tempfile.mkdtemp(prefix="harness-advisor-")
    os.makedirs(os.path.join(ws, "docs"))
    for rel in ("a.py", os.path.join("docs", "plan.md")):
        with open(os.path.join(ws, rel), "w", newline="\n") as f:
            f.write("x\n")
    # Comment (decision): workflow_commands.txt, Roles: the advising privilege alone writes no files, and a role that drafts a spec or a prototype holds worker beside it (the ba lens: advisor+worker, only docs/prototypes/ and docs/specs/), so the docs/ and prototype checks belong to ba; the engine names a role by what it holds ('now holds [advisor]')
    out = run(ws, "lead", "@ROLE advisor")
    check("@ROLE advisor makes the session the project's advisor", "[ROLE] lead now holds [advisor]" in out and "=== YOU ARE THE PROJECT'S ADVISOR" in out, out)
    run(ws, "coder", "@SCOPE coder aim | a.py")
    out = run(ws, "coder", "@ROLE advisor")
    check("a second advisor is refused while one exists", "[ROLE REFUSED] lead is already the project's advisor" in out, out)
    out = run(ws, "lead", "@SCOPE plan | a.py")
    no_code = "holds [advisor]: it claims no files" in out and "[SCOPE] lead scope set" not in out
    out = run(ws, "lead", "@SCOPE plan | docs/plan.md")
    check("the advisor claims no files, neither code nor docs/", no_code and "holds [advisor]: it claims no files" in out and "[SCOPE] lead scope set" not in out, out)
    out = run(ws, "coder", "@LIST_DIR /")
    check("a worker's footer names the advisor and sends its questions there", "=== ADVISOR: lead" in out and "not to the user" in out, out)
    out = run(ws, "lead", "@ROLE worker")
    check("@ROLE worker is a role change, so it goes to the user", "[ROLE REFUSED] lead picked [advisor] earlier" in out and "@DESK --session-role lead worker" in out, out)
    cli = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--session-role", "lead", "worker"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60).stdout.decode("utf-8", "replace")
    after = run(ws, "coder", "@LIST_DIR /")
    # Comment (decision): the engine says 'SESSION ROLE: lead now holds [worker]' and the installed program (harness-cli) '[ROLE SET] lead -> worker' for the same change; either names the new role, and the footer check proves it took
    check("the user's --session-role ends it, and the workers' footers drop it", ("[ROLE SET] lead -> worker" in cli or "SESSION ROLE: lead now holds [worker]" in cli) and "=== ADVISOR:" not in after, (cli, after))
    out = run(ws, "coder", "@ROLE advisor")
    check("a session that holds files cannot become the advisor", "[ROLE REFUSED] coder holds files (/a.py), and the advisor holds none" in out and "now holds [advisor]" not in out, out)

    ba = tempfile.mkdtemp(prefix="harness-advisor-ba-")
    os.makedirs(os.path.join(ba, "docs"))
    for rel in ("a.py", os.path.join("docs", "plan.md")):
        with open(os.path.join(ba, rel), "w", newline="\n") as f:
            f.write("x\n")
    # Comment (decision): owner, 2026-12-24 (PM-416): a chat picking a role keeps the privileges it holds, and only the owner narrows them; so the ba limit is reached by the owner's --session-role, and a chat's own '@ROLE ba' changes no privilege
    out = run(ba, "self", "@ROLE ba")
    check("a chat's own '@ROLE ba' picks the role and keeps its privileges", "[ROLE] self picked the role ba" in out and "privileges stay as they were" in out, out)
    run(ba, "lead", "@LIST_DIR /")
    out = subprocess.run([sys.executable, HARNESS, "--workspace", ba, "--session-role", "lead", "ba"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL, timeout=60).stdout.decode("utf-8", "replace")
    check("the owner's --session-role ba gives the advisor a worker's hands", "lead now holds [advisor+worker]" in out, out)
    out = run(ba, "lead", "@SCOPE plan | a.py")
    no_code = "may claim only docs/prototypes/, docs/specs/, not a.py" in out
    out = run(ba, "lead", "@SCOPE plan | docs/plan.md")
    check("ba claims neither code nor docs outside docs/prototypes/ and docs/specs/", no_code and "may claim only docs/prototypes/, docs/specs/, not docs/plan.md" in out and "[SCOPE] lead scope set" not in out, out)
    proto = os.path.join(ba, "docs", "prototypes", "look.html")
    out = run(ba, "lead", "@SCOPE plan | docs/prototypes/look.html, docs/specs/look.md", "@NEW_FILE /docs/prototypes/look.html", "<!doctype html>", "<p>Option A</p>", "@END_NEW_FILE")
    made = os.path.isfile(proto) and open(proto, encoding="utf-8").read().startswith("<!doctype html>")
    check("ba writes an HTML prototype in docs/prototypes/, doctype kept first", made and "[SCOPE] lead scope set" in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
