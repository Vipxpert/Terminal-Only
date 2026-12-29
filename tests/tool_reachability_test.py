# /llm_harness/tests/tool_reachability_test.py
"""Tool reachability test for llm_harness: every directive is named where a chat reads when a situation comes up (a standing rule, a case, an expandable rule or a playbook), or by a harness output that appears when it is needed (whose text must still be in harness.py), or is script grammar or the user's own switch; a directive with none of these fails, so no tool ships that no chat is ever led to."""
import glob, importlib.util, os, re, sys

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import harness_source  # noqa: E402
RESULTS = []

# Comment (decision): the owner's finding (2026-12-08): tools such as @CAMPAIGN existed but no rule led a chat to them when the situation came up; a directive reached only by an output names the exact text of that output here, so the test fails when the output is reworded away
HINTS = {
    "@WORK_MODE": "'@WORK_MODE solo' (just them, on several computers) or '@WORK_MODE collab' (other people too)",
    "@RUN_ALWAYS": "use @RUN_ALWAYS to run anyway",
    "@GIT_INIT": "use @GIT_INIT only if the user asks for git",
    "@RULE_EXPAND": "send @RULE_EXPAND <id> | <why>",
    "@RULE_DISCARD": "@RULE_DISCARD <id> | <why> drops it",
    "@RULES": "(@RULES lists them)",
    "@REDO": "send @REDO <this script's number>",
    "@SAID": "@SAID shows every one in full",
    "@SESSION_NAME": "put '@SESSION_NAME {new} | <why>' in your next script",
    "@RULE_GO": "send @RULE_GO <item or aspect> <n[, ...]> | <why> and the harness moves it",
    "@MSG_ACK": "@MSG_ACK <id> to acknowledge",
    "@VERDICTS": "@VERDICTS all lists them",
    "@MILESTONE": "record it with @MILESTONE <what is done>",
    "@UNSEND": "a chat may send @UNSEND all alone",
}
OWN = {
    "@SCRIPT": "script grammar: the first line of every script, in the syntax card and every example",
    "@INSPECT": "the in-script form of the user's own --inspect switch; only the user turns a project read-only for chats",
    "@AGENT_ALLOW": "the in-script form of the user's own --agent-allow; a refused @RUN names the --agent-allow command for the user",
}


def check(name, ok, detail=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    " + str(detail))


def main():
    directives = harness_source.directives(HARNESS)
    here = os.path.dirname(os.path.abspath(HARNESS))
    with open(os.path.join(here, "workflow_commands.txt"), encoding="utf-8") as f:
        lines = [l for l in f.read().split("\n") if l.startswith("- **L1 ")]
    for pb in sorted(glob.glob(os.path.join(here, "playbooks", "*.txt"))):
        with open(pb, encoding="utf-8") as f:
            lines.append(f.read())
    read = "\n".join(lines)
    src = harness_source.source_text(HARNESS)
    named = lambda d, text: re.search(re.escape(d) + r"(?![A-Z_0-9])", text) is not None
    missing = [d for d in directives if not named(d, read) and d not in HINTS and d not in OWN]
    check("every directive is named by a rule, a case, an expandable rule or a playbook, or listed here with the output that leads to it", not missing, "no trigger for: %s -> name it where its situation is handled (a rule or case in workflow_commands.txt, a playbook), or add the output that leads to it to HINTS" % " ".join(missing))
    gone = [d for d, text in HINTS.items() if text not in src]
    check("every hint text listed here is still printed by harness.py", not gone, "reworded or removed: %s" % ", ".join("%s (%r)" % (d, HINTS[d]) for d in gone))
    stale = [d for d in list(HINTS) + list(OWN) if d not in directives]
    check("the tables name only real directives", not stale, stale)
    print("reachability: %d by rules, cases or playbooks, %d by an output, %d grammar or user switches" % (sum(1 for d in directives if named(d, read)), len([d for d in HINTS if not named(d, read)]), len([d for d in OWN if not named(d, read)])))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
