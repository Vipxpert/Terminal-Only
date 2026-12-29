# /llm_harness/tests/opencode_messages_test.py
"""The OpenCode plugin lets @MESSAGE and @SESSIONS reach the harness, which decides on them, and still stops the other session directives."""
import re
import sys
from pathlib import Path

src = (Path(__file__).resolve().parents[1] / "adapters/opencode/terminal-only/index.ts").read_text(encoding="utf-8")
m = re.search(r"const blocked = body\.match\(/(.+)/m\);", src)
if not m:
    print("FAIL the plugin's list of refused directives was not found")
    sys.exit(1)
rx = re.compile(m.group(1), re.M)
failed = 0
for name, refused in [("MESSAGE", False), ("SESSIONS", False), ("SESSION", False), ("SPLIT", True), ("TAKEOVER", True), ("DELEGATE", True),
                      ("SCOPE_REQUEST", True), ("RETURN", True), ("BRAKE", True), ("BRAKE_ACK", True), ("UNCLAIM", True), ("SIDE", True)]:
    ok = bool(rx.search("@SESSION a | b\n@%s x | y" % name)) == refused
    failed += not ok
    print(("PASS " if ok else "FAIL ") + "@" + name + (" is refused by the plugin" if refused else " reaches the harness"))
sys.exit(1 if failed else 0)
