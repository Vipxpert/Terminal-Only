# /llm_harness/tests/expandable_rules_test.py
"""Expandable rules test: @RULE_EXPAND keeps an advisory catalog rule in the rules print with its reason, also after a full reprint (as after a compaction); @RULE_DISCARD drops it with its reason; @RULES lists both; a standing rule cannot be discarded, and an unknown rule or a missing reason is said. Runs the given harness."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ.setdefault("LLM_HARNESS_HOME", tempfile.mkdtemp(prefix="harness-xrules-home-"))
RESULTS = []
USER = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_NO_PROMPT")}


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def main():
    tw = tempfile.mkdtemp(prefix="harness-xrules-")
    n = [0]

    def run(*lines):
        n[0] += 1
        script = "@SCRIPT [N: rules %d]\n@WORKSPACE %s\n@SESSION alpha | rules test\n%s\n" % (n[0], tw, "\n".join(lines))
        p = subprocess.run([sys.executable, HARNESS], input=script.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=USER)
        return p.stdout.decode("utf-8", "replace").replace("\r", "")

    shown = "[R-handshake] (expanded: the user pasted a handshake)"
    out = run("@RULE_EXPAND R-handshake | the user pasted a handshake")
    check("@RULE_EXPAND confirms and the rules print carries the rule with its reason", "[RULE EXPANDED] R-handshake" in out and shown in out, out)
    out = run("@L1_REFRESH test reprint | High")
    check("a full reprint (as after a compaction) still carries it", shown in out, out)
    out = run("@RULES")
    check("@RULES lists it as expanded with its reason, and the others as not expanded", "[R-handshake] expanded: the user pasted a handshake" in out and "[R-paste-mode] not expanded" in out, out)
    out = run("@RULE_DISCARD r-handshake | the user knows auto-shell")
    check("@RULE_DISCARD (any letter case) confirms with its reason", "[RULE DISCARDED] R-handshake: the user knows auto-shell" in out, out)
    out = run("@L1_REFRESH test reprint | High")
    check("a discarded rule leaves the rules print", "[R-handshake]" not in out and "[L1-Scope]" in out, out)
    out = run("@RULES")
    check("@RULES lists it as discarded with its reason", "[R-handshake] discarded: the user knows auto-shell" in out, out)
    out = run("@RULE_DISCARD L1-Scope | too long")
    check("a standing rule cannot be discarded", "[REFUSED] L1-Scope is a standing rule" in out, out)
    out = run("@RULE_EXPAND R-nope | x")
    check("an unknown rule is said", "no expandable rule named R-nope" in out, out)
    out = run("@RULE_EXPAND R-handshake")
    check("a missing reason is said", "expected '@RULE_EXPAND <rule id> | <why>'" in out, out)
    print("RESULT: %d passed, %d failed" % (RESULTS.count(True), RESULTS.count(False)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
