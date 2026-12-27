# /llm_harness/tests/compact_mode_test.py
"""Compaction-mode test: the host comes from the chat address and its mode from the compactor knowledge. A claude.ai chat starts proof mode (a code ends each rule in the full print), a short turn asks for one rule's code, a script title without it prints the full rules again with [L1-PROOF FAILED], the right code passes; a gemini.google.com chat runs proof mode too (since 2026-12-25), and a chat on an unknown host keeps the anchor mode with no codes and no quiz."""
import json, os, re, subprocess, sys, tempfile
from harness_source import project_dir
MEMORY_DIR = project_dir()

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
ENV = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID")}
RESULTS = []
CODE = re.compile(r"\{[0-9a-f]{4}\}")


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def run(ws, title):
    text = "@SCRIPT [P: %s]\n@WORKSPACE %s\n@SESSION a | a work\n@LIST_DIR /\n" % (title, ws)
    return subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180, env=ENV).stdout.decode("utf-8", "replace")


def sessions(ws):
    p = os.path.join(ws, MEMORY_DIR, "sessions.json")
    return p, json.load(open(p, encoding="utf-8"))


def set_link(ws, url):
    p, reg = sessions(ws)
    reg["a"]["link"], reg["a"]["link_asked"] = url, True
    json.dump(reg, open(p, "w", encoding="utf-8"))


def main():
    ws = tempfile.mkdtemp(prefix="harness-mode-claude-")
    run(ws, "c1")
    set_link(ws, "https://claude.ai/chat/test")
    out = run(ws, "c2")
    check("a claude.ai chat starts proof mode: a code ends each rule in the full print", "L1-PROOF START" in out and len(CODE.findall(out)) >= 5, out)
    out = run(ws, "c3")
    check("a short turn asks for one rule's code", "[L1-Proof] put the code of" in out and "PROOF FAILED" not in out, out)
    out = run(ws, "c4")
    check("a script title without the code prints the full rules again with [L1-PROOF FAILED]", "L1-PROOF FAILED" in out and "full L1 printed (reason" in out, out)
    run(ws, "c5")
    ask = sessions(ws)[1]["a"].get("l1_proof_ask") or {}
    out = run(ws, "c6 {%s}" % ask.get("token", "none"))
    check("the right code in the title passes", bool(ask) and "PROOF FAILED" not in out and "full L1 printed (reason" not in out, (ask, out))
    ws2 = tempfile.mkdtemp(prefix="harness-mode-gemini-")
    run(ws2, "g1")
    set_link(ws2, "https://gemini.google.com/app/test")
    out = run(ws2, "g2")
    check("a gemini.google.com chat starts proof mode too", "L1-PROOF START" in out and len(CODE.findall(out)) >= 5, out)
    ws2 = tempfile.mkdtemp(prefix="harness-mode-unknown-")
    run(ws2, "g1")
    set_link(ws2, "https://chat.example.com/c/test")
    run(ws2, "g2")
    out = run(ws2, "g3")
    check("a chat on an unknown host keeps the anchor mode: no codes and no quiz", not CODE.findall(out) and "[L1-Proof]" not in out and "anchor:" in out, out)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
