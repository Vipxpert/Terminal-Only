# /llm_harness/tests/manual_chat_host_switch_test.py
"""Manual web chat claiming an unclaimed auto-shell session or setting @CHAT_LINK clears sticky host/mode metadata automatically."""
import json
from harness_source import project_dir
MEMORY_DIR = project_dir()
import os
import subprocess
import sys
import tempfile

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(REPO_ROOT, "harness.py")
# Comment (decision): only the MEMORY_FILES check reads harness.py from inside; it is loaded only when harness.py is the program under test, never picked up from the path while the engine is tested
if os.path.basename(HARNESS) == "harness.py":
    sys.path.insert(0, os.path.dirname(HARNESS))
    import harness as hh  # noqa: E402
else:
    hh = None

ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def run(ws, session, *lines):
    text = "\n".join(["@WORKSPACE " + ws, "@SESSION %s | host switch test" % session] + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def reg(ws):
    with open(os.path.join(ws, MEMORY_DIR, "sessions.json"), encoding="utf-8") as f:
        return json.load(f)


def main():
    ws = tempfile.mkdtemp(prefix="harness-host-switch-")
    os.makedirs(os.path.join(ws, MEMORY_DIR), exist_ok=True)

    # 1. Unclaimed session previously run in Claude Code -> claimed by manual chat clears host & uses chat mode (no R-output-limit, no auto-shell L1-Harness).
    with open(os.path.join(ws, MEMORY_DIR, "sessions.json"), "w", encoding="utf-8") as f:
        json.dump({
            "proj-advisor": {
                "aim": "advise",
                "unclaimed": True,
                "brief": "continue advising; Decisions: d1; Left: l1",
                "host": "claude-code",
                "host_session_id": "cc-1234",
            }
        }, f)
    out = run(ws, "proj-advisor", "@L1_REFRESH test | High")
    r = reg(ws)["proj-advisor"]
    check("claiming an unclaimed claude-code session from manual chat clears sticky host and host_session_id",
          not r.get("host") and not r.get("host_session_id"), r)
    check("claimed manual chat gets chat-mode L1-Harness and does not expand claude-code R-output-limit",
          "You run the harness yourself through your shell tool" not in out and "this chat runs in Claude Code" not in out, out[-3000:])

    # 2. Setting @CHAT_LINK <web url> on an existing session with stale host="claude-code" clears sticky host and switches to manual chat mode.
    with open(os.path.join(ws, MEMORY_DIR, "sessions.json"), "w", encoding="utf-8") as f:
        json.dump({
            "web-adv": {
                "aim": "advise",
                "host": "claude-code",
                "host_session_id": "cc-5678",
            }
        }, f)
    out = run(ws, "web-adv", "@CHAT_LINK https://gemini.google.com/app/abc123", "@L1_REFRESH test | High")
    r2 = reg(ws)["web-adv"]
    check("@CHAT_LINK web URL clears sticky host and switches off claude-code signal",
          r2.get("link") == "https://gemini.google.com/app/abc123" and not r2.get("host") and not r2.get("host_session_id") and "this chat runs in Claude Code" not in out, (r2, out[-2000:]))

    # 3. MEMORY_FILES covers tokens.json, git.json, and contracts.json for proxied memory commits.
    if hh is None:
        print("SKIP MEMORY_FILES includes tokens.json, git.json, and contracts.json (in-process; the Rust test suite_ports::manual_chat_host_switch has it)")
    else:
        check("MEMORY_FILES includes tokens.json, git.json, and contracts.json",
              all((".llm_harness/" + f) in hh.MEMORY_FILES for f in ("tokens.json", "git.json", "contracts.json")), sorted(hh.MEMORY_FILES))

    print("manual chat host switch: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
