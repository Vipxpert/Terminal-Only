# /llm_harness/tests/pipeline_adapter_test.py
"""pipeline-adapter: a plugin pipes a manual chat's reply to harness.py --pipeline-adapter and gets one JSON line back: stop on a question turn, a reply with no script or the same script again; send with the output for a read-only script; confirm for a script that does more than read until --approve."""
import json
import os
import subprocess
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
WS = tempfile.mkdtemp(prefix="pipeline-adapter-ws-")
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
ENV.update(LLM_HARNESS_HOME=tempfile.mkdtemp(prefix="pipeline-adapter-home-"), LLM_HARNESS_WORK_MODE="collab", LLM_HARNESS_NO_REAL_TABS="1", LLM_HARNESS_FETCH="off")
RESULTS = []


def turn(reply, *extra):
    p = subprocess.run([sys.executable, HARNESS, "--pipeline-adapter", "--chat", "c1"] + list(extra), input=reply.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=ENV, timeout=180)
    out = p.stdout.decode("utf-8", "replace").strip()
    try:
        return json.loads(out.splitlines()[-1]), out
    except (ValueError, IndexError):
        return {}, out


def wrapped(*lines):
    body = "\n".join(["@SESSION pa | try the pipeline adapter", "@WORKSPACE " + WS] + list(lines))
    return "Here's the script [P: look] that:\nTalk: looking.\n\n```powershell\n" + "@'\n" + body + "\n" + "'@ | python harness.py\n```\nWhat to Test: nothing.\n"


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-800:].replace("\n", "\n    "))


def main():
    with open(os.path.join(WS, "a.txt"), "w") as f:
        f.write("something\n")
    d, out = turn("Question for you:\n1. Which host? (a) x (b) y. I recommend a.\n")
    check("a question turn stops the loop", d.get("action") == "stop" and d.get("why") == "question", out)
    d, out = turn("Same output as before; still waiting on your answer.\n")
    check("a reply with no script stops the loop", d.get("action") == "stop" and d.get("why") == "no-script", out)
    d, out = turn(wrapped("@LIST_DIR /"))
    check("a read-only script runs and its output comes back to send", d.get("action") == "send" and d.get("kind") == "read" and "a.txt" in d.get("text", ""), out)
    d, out = turn(wrapped("@LIST_DIR /"))
    check("the same script again stops the loop", d.get("action") == "stop" and d.get("why") == "repeat", out)
    d, out = turn(wrapped("@RUN echo hi"))
    check("a script with a command waits for the user too", d.get("action") == "confirm" and "@RUN echo hi" in d.get("asks", []), out)
    change = wrapped("@SCOPE try | b.txt", "@NEW_FILE /b.txt", "hello", "@END_NEW_FILE")
    d, out = turn(change)
    check("a script that changes files waits for the user", d.get("action") == "confirm" and "@NEW_FILE" in d.get("script", "") and not os.path.exists(os.path.join(WS, "b.txt")), out)
    d, out = turn(change, "--approve")
    check("with --approve it runs", d.get("action") == "send" and d.get("kind") == "change" and os.path.exists(os.path.join(WS, "b.txt")), d.get("text", out)[:1500])
    print("pipeline adapter: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
