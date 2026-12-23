# /llm_harness/tests/help_cards_test.py
"""Help-card test: @HELP ROLE, ATTACH, INSPECT and AGENT_ALLOW print their cards. Runs against the given harness."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
ENV["LLM_HARNESS_FETCH"] = "off"
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def help_out(ws, topic):
    text = "@SCRIPT [P: help %s]\n@WORKSPACE %s\n@SESSION a | a work\n@HELP %s\n" % (topic, ws, topic)
    return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV).stdout.decode("utf-8", "replace")


def main():
    ws = tempfile.mkdtemp(prefix="harness-help-")
    # Comment (decision): @ADVISOR became '@ROLE advisor' (94798c8), so the advisor's card is @ROLE's; the decided roles (workflow_commands.txt Roles) give the advisor no file writes, replacing 'docs/ only, one per territory'
    out = help_out(ws, "ROLE")
    check("@HELP ROLE prints its card, naming the advisor role and that it writes no files", "@ROLE [<name> | list]" in out and "pure advisor/leader: read-only, no file writes" in out, out)
    out = help_out(ws, "ATTACH")
    check("@HELP ATTACH prints its card", "attach a folder with a mode" in out, out)
    out = help_out(ws, "INSPECT")
    check("@HELP INSPECT prints its card", "switch inspect mode for a project folder" in out, out)
    out = help_out(ws, "AGENT_ALLOW")
    check("@HELP AGENT_ALLOW prints its card", "agent-mode @RUN allowlist" in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
