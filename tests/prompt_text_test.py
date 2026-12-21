# /llm_harness.swarm-readme-intro-integrate/tests/prompt_text_test.py
"""Prompt-text test: the harness source explains what each of the four terminal questions does before it asks (inspect, attach, peer, agent allow). The Enter path cannot be tested without a terminal, so this checks the text is in the source."""
import os, sys

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
MARKS = ["inspect mode makes the harness treat that folder as read-only", "an attached folder lets this session read that folder by name", "a peer workspace lets sessions in two project folders send each other messages", "it lets the auto-shell AI run that program through the harness", "a take-over moves everything that other chat holds", "stewardship adds a rule that makes the AI keep a backlog file", "lending lets this chat work on that session's files", "the URL is just a piece of text", "the files this chat lent out return to its scope", "a loan lets one chat work on another session's files", "it restores the files these scripts changed", "the files return to how they were before that script ran"]


def main():
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    import harness_source
    src = harness_source.source_text(HARNESS)
    missing = [m for m in MARKS if m not in src]
    print("%s every one of the four questions explains what it does" % ("FAIL" if missing else "PASS"))
    if missing:
        print("    missing: " + "; ".join(missing))
    sys.exit(1 if missing else 0)


if __name__ == "__main__":
    main()
