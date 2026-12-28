# /llm_harness/tests/desk_missed_test.py
"""Desk requests that never reach the tab: the chat's run ends with exit 3 and [NOT IN THE DESK TAB], so a chat that sent it in the background is told, while a request that waits there, a plain script and a lone recommendation keep exit 0 (owner, 2026-12-28: "there was nothing for me to press")."""
import os
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ENGINE = os.environ.get("LLM_RUST_BIN", "")
if not os.path.isfile(ENGINE):
    print("SKIP needs a built rust engine (LLM_RUST_BIN)")
    sys.exit(0)
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
ENV.update(LLM_HARNESS_HOME=tempfile.mkdtemp(prefix="dm-home-"), LLM_HARNESS_FETCH="0", LLM_HARNESS_NO_REAL_TABS="1", LLM_HARNESS_DESK_TEST_TAB="1", LLM_HARNESS_DESK_WAIT="1",
           LLM_HARNESS_ROLE="developer", LLM_HARNESS_AGENT="claude-code", CLAUDE_CODE_SESSION_ID="0d0d0d0d-0000-4000-8000-000000000001")
WS = tempfile.mkdtemp(prefix="dm-ws-")
MARK = "[NOT IN THE DESK TAB]"
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n    " + str(out)[-2500:].replace("\n", "\n    ")))


def chat(*lines):
    text = "\n".join(["@SESSION worker | desk requests", "@WORKSPACE " + WS] + list(lines)) + "\n"
    r = subprocess.run([ENGINE], input=text, cwd=WS, env=ENV, capture_output=True, text=True, timeout=120)
    return r.returncode, r.stdout + r.stderr


code, out = chat("@LIST_DIR /")
check("a script that asks the user nothing ends with 0", code == 0 and MARK not in out, (code, out))
code, out = chat("@DESK", "@RUN echo one")
check("a script with @DESK and no recommendation is refused, and ends with 3 and the line that says so", code == 3 and "DESK REFUSED" in out and MARK in out.strip().split("\n")[-1], (code, out))
code, out = chat("@DESK --rules")
check("a harness command refused the same way ends with 3", code == 3 and MARK in out, (code, out))
code, out = chat("@DESK", "@DESK --recommend y | a harmless line", "@RUN echo two")
check("a request that waits in the tab ends with 0", code == 0 and MARK not in out and "WAITS FOR THE USER" in out, (code, out))
code, out = chat("@DESK --rules", "@DESK --recommend y | shows the rules", "@DESK --workspace /x --rules")
check("of two requests, the one that did not get there is counted", code == 3 and "1 of this script's 2" in out, (code, out))
print("%d/%d passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
