# /llm_harness/tests/advisor_test.py
"""Advisor test for llm_harness: @ROLE advisor makes a session the project's advisor; a second advisor and an advisor that holds code are refused, the advisor may claim docs/ but not code, may write an HTML prototype in docs/prototypes/ and its footer says so, every worker's footer names it, and asking for the worker role back is a role change, so it waits for the user's --session-role."""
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
    out = run(ws, "lead", "@ROLE advisor")
    check("@ROLE advisor makes the session the project's advisor", "[ROLE] lead is now the advisor" in out, out)
    run(ws, "coder", "@SCOPE coder aim | a.py")
    out = run(ws, "coder", "@ROLE advisor")
    check("a second advisor is refused while one exists", "[ROLE REFUSED] lead is already the project's advisor" in out, out)
    out = run(ws, "lead", "@SCOPE plan | a.py")
    ok_code = "the project's advisor: it may claim only docs/" in out
    out = run(ws, "lead", "@SCOPE plan | docs/plan.md")
    check("the advisor may claim docs/ but not code", ok_code and "[SCOPE] lead scope set" in out, out)
    proto = os.path.join(ws, "docs", "prototypes", "look.html")
    out = run(ws, "lead", "@SCOPE plan | docs/plan.md, docs/prototypes/look.html", "@NEW_FILE /docs/prototypes/look.html", "<!doctype html>", "<p>Option A</p>", "@END_NEW_FILE")
    made = os.path.isfile(proto) and open(proto, encoding="utf-8").read().startswith("<!doctype html>")
    check("the advisor may write an HTML prototype in docs/prototypes/, doctype kept first", made, out)
    out = run(ws, "lead", "@LIST_DIR /")
    lead_foot = "=== YOU ARE THE PROJECT'S ADVISOR" in out and "docs/prototypes/" in out
    out = run(ws, "coder", "@LIST_DIR /")
    check("the advisor's footer reminds it of its job, and a worker's footer names the advisor", lead_foot and "=== ADVISOR: lead" in out and "not to the user" in out, out)
    out = run(ws, "lead", "@ROLE worker")
    check("@ROLE worker is a role change, so it goes to the user", "[ROLE REFUSED] lead picked the advisor role earlier" in out and "@DESK --session-role lead worker" in out, out)
    cli = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--session-role", "lead", "worker"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60).stdout.decode("utf-8", "replace")
    after = run(ws, "coder", "@LIST_DIR /")
    check("the user's --session-role ends it, and the workers' footers drop it", "SESSION ROLE: lead is now the worker (it was the advisor)" in cli and "=== ADVISOR:" not in after, (cli, after))
    out = run(ws, "coder", "@ROLE advisor")
    check("a session that holds code files cannot become the advisor", "[ROLE REFUSED] coder holds code files (/a.py), and the advisor claims only docs/" in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
