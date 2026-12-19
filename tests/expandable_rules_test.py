# /llm_harness/tests/expandable_rules_test.py
"""Expandable rules test: @RULE_EXPAND keeps an advisory catalog rule in the rules print with its reason, also after a full reprint (as after a compaction); @RULE_DISCARD drops it with its reason; @RULES lists both; a standing rule cannot be discarded, and an unknown rule or a missing reason is said. Runs the given harness."""
import os, shutil, subprocess, sys, tempfile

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
    index = next((l for l in out.splitlines() if "[L1-Expandable]" in l), "")
    check("the trigger index names the rules a chat may still expand, not the expanded one", "R-trust-review: the user is unsure" in index and "R-handshake:" not in index, index or out)
    out = run("@L1_REFRESH test reprint | High")
    check("a full reprint (as after a compaction) still carries it", shown in out, out)
    out = run("@RULES")
    check("@RULES lists it as expanded with its reason, and the others as not expanded", "[R-handshake] expanded: the user pasted a handshake" in out and "[R-trust-review] not expanded" in out, out)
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
    cli = lambda env, *a: subprocess.run([sys.executable, HARNESS, "--workspace", tw, "--rules"] + list(a), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=env).stdout.decode("utf-8", "replace").replace("\r", "")
    out = cli(USER, "discard", "R-trust-review", "project", "the", "user", "knows", "the", "review")
    check("--rules discard keeps a rule out for the whole project", "[RULE DISCARDED] R-trust-review for this project" in out and "[R-trust-review] discarded for this project: the user knows the review" in out, out)
    out = run("@RULES")
    check("@RULES says the user discarded it, for this project", "[R-trust-review] discarded by the user, for this project: the user knows the review" in out, out)
    out = run("@RULE_EXPAND R-trust-review | the user is unsure about the review")
    check("a chat cannot expand what the user discarded for the project", "[REFUSED] R-trust-review was discarded by the user, for this project" in out, out)
    cli(USER, "restore", "R-trust-review", "project")
    out = run("@RULE_EXPAND R-trust-review | the user is unsure about the review")
    check("after --rules restore the chat can expand it again", "[RULE EXPANDED] R-trust-review" in out, out)
    out = cli(USER, "discard", "L1-Scope", "machine")
    check("--rules refuses a standing rule", "[REFUSED] there is no advisory rule named L1-Scope" in out, out)
    agent = dict(USER, LLM_HARNESS_AGENT="claude-code", LLM_HARNESS_HOST_SESSION="h-xrules")
    out = cli(agent, "discard", "R-handshake", "machine")
    check("a chat cannot run --rules", "[REFUSED] --rules is the user's own command" in out, out)
    beta = lambda *lines: subprocess.run([sys.executable, HARNESS], input=("@SCRIPT [N: beta]\n@WORKSPACE %s\n@SESSION beta | signal test\n%s\n" % (tw, "\n".join(lines))).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=agent).stdout.decode("utf-8", "replace").replace("\r", "")
    out = beta("@L1_REFRESH test reprint | High")
    check("in a Claude Code chat the harness expands the output-limit rule itself", "[R-output-limit] (expanded by the harness: this chat runs in Claude Code)" in out, out)
    beta("@RULE_DISCARD R-output-limit | this chat keeps its probes small")
    out = beta("@L1_REFRESH test reprint | High")
    check("and a discard drops it even though the signal still holds", "[R-output-limit]" not in out, out)
    tg = tempfile.mkdtemp(prefix="harness-xrules-git-")
    subprocess.run(["git", "init", "-q", tg], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60)
    stale = lambda name: subprocess.run([sys.executable, HARNESS], input=("@SCRIPT [N: stale]\n@WORKSPACE %s\n@SESSION %s | stale test\n" % (tg, name)).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=USER).stdout.decode("utf-8", "replace").replace("\r", "")
    with open(os.path.join(tg, "harness.py"), "w") as f:
        f.write("# an edited copy\n")
    out = stale("gamma")
    check("a git workspace whose harness.py differs from the running one gets the install-stale rule from the harness", "[R-install-stale] (expanded by the harness: this workspace's harness.py differs from the installed one)" in out, out)
    shutil.copyfile(HARNESS, os.path.join(tg, "harness.py"))
    out = stale("delta")
    check("an identical copy does not", "[R-install-stale]" not in out and "[L1-Scope]" in out, out)
    print("RESULT: %d passed, %d failed" % (RESULTS.count(True), RESULTS.count(False)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
