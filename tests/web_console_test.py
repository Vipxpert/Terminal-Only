# /llm_harness/tests/web_console_test.py
"""The web page's console, asked of a live server from the built Rust program: it shows what a chat's desk tab shows, y runs the waiting script and its output comes back, n cancels one, an answered or unknown request is refused, a line reaches the chat, and a worktree's page finds the repository's desk."""
import json
import os
import re
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request

from rust_cli_smoke_test import find_bin

RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n    " + str(out)[-1500:]))


def plain(rows):
    return re.sub(r"\x1b\[[0-9;?]*[A-Za-z]", "", "\n".join(rows))


def main():
    program = find_bin()
    if not program:
        print("SKIP needs a built rust binary")
        return 0
    base = os.path.realpath(tempfile.mkdtemp(prefix="web-con-"))
    ws, home, tree = (os.path.join(base, n) for n in ("proj", "home", "tree"))
    os.makedirs(home)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_", "CLAUDE", "CODEX"))}
    env.update(HOME=home, LLM_HARNESS_HOME=home, LLM_SKIP_DOCKER="1", LLM_HARNESS_FETCH="0", LLM_HARNESS_NO_COPY="1")
    subprocess.run(["git", "init", "-q", "-b", "main", ws], check=True)
    subprocess.run(["git", "-C", ws, "-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-q", "--allow-empty", "-m", "start"], check=True)
    subprocess.run(["git", "-C", ws, "worktree", "add", "-q", "-b", "side", tree], check=True)
    desk = os.path.join(ws, ".git", "llm_harness", "desk")
    os.makedirs(desk)
    with open(os.path.join(home, "projects.json"), "w") as f:
        json.dump({"projects": {ws: {"last_used": 2}, tree: {"last_used": 1}}}, f)

    def ask_user(ident, script, **more):
        # Comment (constraint): the desk reads only <time>-<six hex digits> file names
        item = dict({"id": ident, "session": "chat", "ws": ws, "script": script, "at": time.time()}, **more)
        with open(os.path.join(desk, "chat.%s.json" % ident), "w") as f:
            json.dump(item, f)

    srv = subprocess.Popen([program, "--workspace", ws, "--ui", "--port", "0"], env=env, cwd=ws, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    try:
        got, ready = {}, threading.Event()

        def reader():
            for line in srv.stdout:
                m = re.search(r"http://127\.0\.0\.1:(\d+)/?\?token=(\w+)", line)
                if m:
                    got["port"], got["token"] = m.groups()
                    ready.set()
            ready.set()

        threading.Thread(target=reader, daemon=True).start()
        ready.wait(20)
        if "port" not in got:
            check("the server starts", False, got)
            return 1

        def api(path, body, where=ws):
            req = urllib.request.Request("http://127.0.0.1:%s%s" % (got["port"], path), data=json.dumps(body).encode(), headers={"X-Harness-Token": got["token"], "X-Harness-Workspace": where, "Content-Type": "application/json"})
            try:
                with urllib.request.urlopen(req, timeout=60) as r:
                    return r.status, json.loads(r.read())
            except urllib.error.HTTPError as e:
                return e.code, json.loads(e.read() or b"{}")

        def shown(ident, where=ws):
            code, out = api("/api/desk/console", {"sessions": ["chat"]}, where)
            if code != 200:
                return {"error": out}
            return next((e for e in out["result"]["desks"][0]["entries"] if e["key"] == "a:" + ident), {})

        listing = "@SESSION chat | t\n@WORKSPACE %s\n@LIST_DIR /\n" % ws
        one, two, three = "1-aaaaaa", "2-bbbbbb", "3-cccccc"
        ask_user(one, listing)
        e = shown(one)
        check("a waiting script is shown with its lines", e.get("waiting") and "@LIST_DIR /" in plain(e["body"]) and not e["review"], e)
        code, out = api("/api/desk/answer", {"session": "chat", "id": one, "key": "k"})
        check("a script takes only y or n", code == 400 and "y or n" in out["error"], out)
        code, out = api("/api/desk/answer", {"session": "chat", "id": one, "key": "y"})
        check("y starts it", code == 200 and out["result"]["state"] == "started", out)
        done, t = os.path.join(desk, "chat.%s.done.json" % one), time.time()
        while not os.path.exists(done) and time.time() - t < 30:
            time.sleep(0.2)
        e = shown(one)
        check("the run finishes and the console shows its output", e.get("waiting") is False and e.get("running") is False and "llm_harness" in plain(e["body"] + e["out"]), e)
        rec = ""
        for top in (home, os.path.join(ws, ".git", "llm_harness")):
            for folder, _, names in os.walk(top):
                rec += "".join(open(os.path.join(folder, n), errors="replace").read() for n in names if n.endswith((".json", ".jsonl")))
        check("its record says it was answered on the web page", "approved with y on the web page" in rec and "in its desk tab" not in rec, rec)
        code, out = api("/api/desk/answer", {"session": "chat", "id": one, "key": "y"})
        check("an answered request is not run again", code == 400 and "already answered" in out["error"], out)

        ask_user(two, listing)
        e = shown(two, tree)
        check("a worktree's page shows the repository's desk", e.get("waiting"), e)
        code, out = api("/api/desk/answer", {"session": "chat", "id": two, "key": "n"})
        e = shown(two)
        check("n cancels it", code == 200 and out["result"]["state"] == "cancelled" and e.get("waiting") is False, (out, e))

        ask_user(three, listing, console=True)
        code, out = api("/api/desk/answer", {"session": "chat", "id": three, "key": "y"})
        check("a request that needs a keyboard stays with the desk tab", code == 400 and "desk tab" in out["error"] and shown(three).get("waiting"), out)
        for bad in ({"session": "chat", "id": "a/b", "key": "y"}, {"session": "", "id": three, "key": "n"}, {"session": "chat", "id": "9-dddddd", "key": "y"}):
            code, out = api("/api/desk/answer", bad)
            check("refused: %s" % sorted(bad.items()), code == 400 and out.get("error"), out)
        code, out = api("/api/desk/tell", {"session": "chat", "text": "--look at b.txt first"})
        kept = os.path.join(home, "user_messages.json")
        told = open(kept).read() if os.path.exists(kept) else ""
        check("a line for the chat is kept for its next run", code == 200 and "--look at b.txt first" in told, (out, told))
        code, out = api("/api/desk/tell", {"session": "chat", "text": "  "})
        check("an empty line is refused", code == 400, out)
    finally:
        srv.terminate()
        srv.wait(10)
    print("web console: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
