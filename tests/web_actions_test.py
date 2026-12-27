# /llm_harness/tests/web_actions_test.py
"""The web page's unfinished work, tree check, knowledge search, allowlist and advanced switches, asked of a live server started from the built Rust program: each answers for the project, a change is read back, and bad input is refused."""
import json
import os
import re
import subprocess
import sys
import tempfile
import threading
import urllib.error
import urllib.request

from rust_cli_test import find_bin

RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n    " + str(out)[-900:]))


def write(ws, rel, text):
    os.makedirs(os.path.dirname(os.path.join(ws, rel)), exist_ok=True)
    with open(os.path.join(ws, rel), "w", encoding="utf-8", newline="\n") as f:
        f.write(text)


def main():
    program = find_bin()
    if not program:
        print("SKIP needs a built rust binary")
        return 0
    ws, home = tempfile.mkdtemp(prefix="web-act-"), tempfile.mkdtemp(prefix="web-act-home-")
    subprocess.run(["git", "init", "-q", ws], check=True)
    write(ws, "a.txt", "a\n")
    write(ws, "docs/trees/tree_master.txt", "/proj\n\\-- gone.txt (was here)\n")
    write(ws, "knowledge/demo.txt", "## demo-one\ntags: high-confidence\nsymptom: the widget sticks\ntrap: t\nfix: oil it\nobserved: o\nvariables: none\nverified: yes\n")
    env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
    env.update(LLM_HARNESS_HOME=home, LLM_HARNESS_BIN=program)
    server = subprocess.Popen([program, "--ui", "--port", "0", "--no-open", "--workspace", ws], env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    timer = threading.Timer(60, server.kill)
    timer.start()
    try:
        said, found = "", None
        while not found:
            line = server.stdout.readline()
            if not line:
                break
            said += line
            found = re.search(r"http://127\.0\.0\.1:(\d+)/\S*token=([\w-]+)", said)
        check("the server says where it listens", found, said)
        if not found:
            return 1
        base, token = "http://127.0.0.1:%s" % found.group(1), found.group(2)

        def ask(path, body=None, key=token):
            req = urllib.request.Request(base + path, data=None if body is None else json.dumps(body).encode(), headers={"X-Harness-Token": key})
            try:
                with urllib.request.urlopen(req, timeout=30) as r:
                    return r.status, json.loads(r.read())
            except urllib.error.HTTPError as e:
                return e.code, json.loads(e.read() or b"{}")

        code, r = ask("/api/unfinished")
        check("unfinished work answers for the project", code == 200 and "no session is in the middle of something" in r["result"], r)
        script = "@SCRIPT [P: look]\n@WORKSPACE %s\n@SESSION reader | reading\n@PROBE /a.txt | Lines | 1-1\n" % ws
        engine = os.path.join(os.path.dirname(program), "llm_harness_engine")
        subprocess.run([engine if os.path.exists(engine) else engine + ".exe"], input=script.encode(), env=dict(env, LLM_HARNESS_NO_COPY="1", LLM_SKIP_DOCKER="1", LLM_HARNESS_FETCH="0", LLM_HARNESS_NO_PROMPT="1"), cwd=ws, capture_output=True, timeout=60)
        code, r = ask("/api/context", {"session": "reader"})
        code_kind = [k for k in r.get("result", {}).get("kinds", []) if k["kind"] == "code"]
        check("a chat's expected context lists the code it read", code == 200 and code_kind and code_kind[0]["pieces"][0]["title"] == "/a.txt", r)
        if code_kind:
            r = ask("/api/context", {"session": "reader", "piece": code_kind[0]["pieces"][0]["id"]})[1]
            check("and gives a piece's text", r["result"]["text"].strip().startswith("a"), r)
        check("an unknown session, an empty one and an option are refused", [ask("/api/context", {"session": s})[0] for s in ("nobody", "", "--trust")] == [400] * 3)
        code, r = ask("/api/tree-check")
        check("the tree check names a file that is gone and one not in the tree", code == 200 and any("gone.txt" in p for p in r["result"]["missing"]) and any("a.txt" in p for p in r["result"]["undocumented"]), r)
        code, r = ask("/api/kb/search", {"query": "widget"})
        check("the knowledge search finds an entry by its symptom", code == 200 and r["result"]["found"] == 1 and r["result"]["hits"][0]["fix"] == "oil it", r)
        check("an empty search is refused", ask("/api/kb/search", {"query": " "})[0] == 400)

        code, r = ask("/api/switches")
        names = {"compact", "auto", "pace", "step", "experimental_context", "session_surgery"}
        check("all six switches report a value", code == 200 and set(r["result"]) == names, r)
        for name, values in [("step", ["on", "off"]), ("compact", ["off", "on"]), ("auto", ["on", "off"]), ("experimental_context", ["on", "off"]), ("session_surgery", ["shadow", "on", "off"])]:
            seen = []
            for v in values:
                ask("/api/switches", {"name": name, "value": v})
                seen.append(ask("/api/switches")[1]["result"][name])
            check("%s changes and is read back" % name, seen == values, seen)
        check("an unknown switch and an unknown value are refused", ask("/api/switches", {"name": "x", "value": "on"})[0] == 400 and ask("/api/switches", {"name": "step", "value": "shadow"})[0] == 400)

        code, r = ask("/api/allowlist")
        check("the allowlist starts with only the built-in entries", code == 200 and r["result"]["own"] == [] and r["result"]["defaults_on"] and r["result"]["defaults"], r)
        code, r = ask("/api/allowlist", {"action": "add", "program": "pytest", "args": "-q *"})
        check("a program is allowed with its arguments", code == 200 and r["result"]["own"] == ["pytest  -q *"], r)
        r = ask("/api/allowlist", {"action": "add", "program": "ruff"})[1]
        check("and one without arguments", r["result"]["own"] == ["pytest  -q *", "ruff  (no arguments)"], r)
        bad = [ask("/api/allowlist", {"action": "add", "program": p})[0] for p in ("", "clear", "--trust", "a b", "/bin/sh")]
        check("a path, an option or a reserved word is refused", bad == [400] * 5 and len(ask("/api/allowlist")[1]["result"]["own"]) == 2, bad)
        r = ask("/api/allowlist", {"action": "clear"})[1]
        check("the list is cleared", r["result"]["own"] == [], r)
        check("nothing answers without the token", all(ask(p, b, "wrong")[0] == 401 for p, b in [("/api/unfinished", None), ("/api/allowlist", {"action": "clear"}), ("/api/switches", {"name": "step", "value": "on"})]))
    finally:
        timer.cancel()
        server.kill()
        server.wait()
    print("web actions: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
