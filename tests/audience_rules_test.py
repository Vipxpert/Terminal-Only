# /llm_harness/tests/audience_rules_test.py
"""Audience rules test: the last-seen rules are kept per audience (the auto-shell AI and the user's terminal), so one run by each in turn does not flag [CHANGED]; a refused session directive in auto-shell prints the refused line for the user; a missing workspace refusal names the folder it ran in. Runs the given harness against a temp workspace."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
BASE = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
BASE["LLM_HARNESS_FETCH"] = "off"
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def run(text, agent):
    env = dict(BASE)
    if agent:
        env["LLM_HARNESS_AGENT"] = "1"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def script(ws, *lines):
    return "\n".join(["@SCRIPT [P: audience rules]", "@WORKSPACE " + ws, "@SESSION a | test audience rules"] + list(lines)) + "\n"


def main():
    ws = tempfile.mkdtemp(prefix="harness-audience-")
    run(script(ws, "@LIST_DIR /"), True)
    run(script(ws, "@LIST_DIR /"), False)
    back = run(script(ws, "@LIST_DIR /"), True)
    check("a run by the agent after a run by the user terminal does not flag the rules as changed", "[CHANGED]" not in back and "[NEW]" not in back, back)
    hit = run("@SESSION a | test\n@WORKSPACE %s\n@TAKEOVER other\n" % ws, True)
    tail = hit[hit.find("only the user can run these"):] if "only the user can run these" in hit else ""
    check("a refused session directive in auto-shell prints the refused line for the user", "@TAKEOVER other" in tail, hit)
    miss = run("@SCRIPT [P: no workspace]\n@SESSION a | a work\n@LIST_DIR /\n", True)
    check("a missing workspace refusal names the folder it ran in", "e.g. '@WORKSPACE %s'" % os.getcwd() in miss, miss)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
