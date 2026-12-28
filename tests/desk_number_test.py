# /llm_harness/tests/desk_number_test.py
"""Script numbers around the desk: a chat's new script under a used number runs under the next free one instead of being refused, the very same script is still not run twice, and a script that waits in the desk carries no number, so the user's y is never refused as a duplicate (owner, 2026-12-28: an Antigravity chat was refused three times over number 2609)."""
import glob
import json
import os
import subprocess
import sys
import tempfile

ENGINE = os.environ.get("LLM_RUST_BIN", "")
if not os.path.isfile(ENGINE):
    print("SKIP needs a built rust engine (LLM_RUST_BIN)")
    sys.exit(0)
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
HOME = tempfile.mkdtemp(prefix="dn-home-")
ENV.update(LLM_HARNESS_HOME=HOME, LLM_HARNESS_FETCH="0", LLM_HARNESS_NO_REAL_TABS="1", LLM_HARNESS_DESK_TEST_TAB="1", LLM_HARNESS_DESK_WAIT="1", LLM_HARNESS_ROLE="developer")
AGENT = dict(ENV, LLM_HARNESS_AGENT="antigravity", LLM_HARNESS_HOST_SESSION="0e0e0e0e-0000-4000-8000-000000000001")
WS = tempfile.mkdtemp(prefix="dn-ws-")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n    " + str(out)[-2500:].replace("\n", "\n    ")))


def chat(head, *lines, env=AGENT):
    text = "\n".join([head, "@SESSION worker | numbers", "@WORKSPACE " + WS] + list(lines)) + "\n"
    r = subprocess.run([ENGINE], input=text, cwd=WS, env=env, capture_output=True, text=True, timeout=120)
    return r.stdout + r.stderr


first = chat("@SCRIPT [P-1: look]", "@LIST_DIR /")
out = chat("@SCRIPT [R-1: another]", "@RUN echo one")
check("another script under a used number runs under the next free one", "[RENUMBERED]" in out and "[ASSIGNED] R-2" in out and "STALE" not in out and "=== RUN: echo one" in out, first + out)
out = chat("@SCRIPT [R-1: another]", "@RUN echo one", env=ENV)
check("a script the user pastes under a used number is refused as before", "[STALE OR DUPLICATE SCRIPT]" in out and "=== RUN: echo one" not in out, out)
out = chat("@SCRIPT [P-1: look]", "@LIST_DIR /")
check("the very same script is still not run a second time", "[RENUMBERED]" not in out and "[REPLAY]" in out, out)
out = chat("@SCRIPT [CR-3: queued]", "@DESK", "@DESK --recommend y | a harmless line", "@RUN echo two")
texts = []
for f in glob.glob(os.path.join(HOME, "**", "*.json"), recursive=True) + glob.glob(os.path.join(WS, ".*", "**", "*.json"), recursive=True):
    try:
        d = json.load(open(f, encoding="utf-8"))
    except ValueError:
        continue
    if isinstance(d, dict) and "echo two" in str(d.get("script", "")):
        texts.append(d["script"])
check("a script that waits in the desk carries its title but no number", len(texts) == 1 and texts[0].startswith("@SCRIPT [CR: queued]"), (texts, out))
print("%d/%d passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
