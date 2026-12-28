# /llm_harness/tests/web_one_server_test.py
"""Only one web page server runs at a time, asked of real servers from the built Rust program: a new one takes over the old one's address and token and the old one stops, an updated program restarts the server where it was, and the page's version changes with the page."""
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request

from rust_cli_test import find_bin

RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n    " + str(out)[-1200:]))


def until(test, secs=20):
    end = time.time() + secs
    while time.time() < end:
        got = test()
        if got:
            return got
        time.sleep(0.1)
    return test()


class Server:
    def __init__(self, program, ws, env, *more):
        self.said = ""
        self.proc = subprocess.Popen([program, "--ui", "--no-open", "--workspace", ws, *more], env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        threading.Thread(target=self._read, daemon=True).start()
        until(lambda: self.at() or self.proc.poll() is not None)

    def _read(self):
        for line in self.proc.stdout:
            self.said += line

    def at(self):
        found = re.findall(r"http://127\.0\.0\.1:(\d+)/\?token=(\w+)", self.said)
        return found[-1] if found else None


def page(at):
    req = urllib.request.Request("http://127.0.0.1:%s/api/page" % at[0], headers={"X-Harness-Token": at[1]})
    try:
        with urllib.request.urlopen(req, timeout=5) as r:
            return json.loads(r.read())["id"]
    except (OSError, urllib.error.URLError):
        return None


def main():
    built = find_bin()
    if not built:
        print("SKIP needs a built rust binary")
        return 0
    base = os.path.realpath(tempfile.mkdtemp(prefix="web-one-"))
    home, one, two = (os.path.join(base, n) for n in ("home", "one", "two"))
    for d in (home, one, two):
        os.makedirs(d)
    for d in (one, two):
        subprocess.run(["git", "init", "-q", d], check=True)
    program = os.path.join(base, os.path.basename(built))
    shutil.copy2(built, program)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_", "CLAUDE", "CODEX", "OPENCODE"))}
    env.update(HOME=home, LLM_HARNESS_HOME=home)
    record = os.path.join(home, "web_ui.json")

    def active():
        try:
            with open(record, encoding="utf-8") as f:
                return json.load(f)
        except (OSError, ValueError):
            return {}

    started = []

    def start(ws, extra=None, *more):
        started.append(Server(program, ws, dict(env, **(extra or {})), *more))
        return started[-1]

    try:
        a = start(one)
        check("the first server answers", a.at() and page(a.at()), a.said)
        if os.name != "nt":
            check("only this user can read the record with the token", os.stat(record).st_mode & 0o077 == 0, oct(os.stat(record).st_mode))
        b = start(two)
        check("a new server stops the old one, which says why", until(lambda: a.proc.poll() is not None) and a.proc.returncode == 0 and two in a.said, a.said)
        check("and takes over its address, so an open page goes on", b.at() == a.at() and page(a.at()), (a.at(), b.said))

        c = start(one, None, "--port", "0")
        check("a third one does the same", until(lambda: b.proc.poll() is not None) and page(c.at()), c.said)

        was = active().get("id")
        fresh = program + ".new"
        shutil.copyfile(built, fresh)
        with open(fresh, "ab") as f:
            f.write(b"\0")
        os.chmod(fresh, 0o755)
        os.replace(fresh, program)
        check("an updated program restarts the server on the same address", until(lambda: active().get("id") not in (None, was) and page(c.at()), 30), c.said)
        check("in the terminal it was started in", c.proc.poll() is None and c.at() == a.at(), c.said)

        d = start(two)
        check("a restarted server is stopped by a new one too, with its starter", until(lambda: c.proc.poll() is not None) and page(d.at()), c.said)

        ui = os.path.join(two, "rust", "crates", "harness-desk", "src")
        os.makedirs(ui)
        with open(os.path.join(ui, "ui.html"), "w") as f:
            f.write("<html><head></head>first</html>")
        e = start(two, {"LLM_HARNESS_LIVE_UI": "1"})
        first = page(e.at())
        with urllib.request.urlopen("http://127.0.0.1:%s/?token=%s" % e.at(), timeout=5) as r:
            shown = r.read().decode()
        check("the page carries the version the server names", first and 'page:"%s"' % first in shown, (first, shown))
        with open(os.path.join(ui, "ui.html"), "w") as f:
            f.write("<html><head></head>second</html>")
        check("a changed page has another version", page(e.at()) not in (None, first), first)

        e.proc.kill()
        e.proc.wait()
        g = start(one)
        check("after a server that was cut off, the next one starts with a token of its own", g.at() and g.at()[1] != e.at()[1] and page(g.at()), g.said)

        def ui(*words):
            r = subprocess.run([program, "--ui", *words], env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=40)
            return r.returncode, r.stdout, (re.findall(r"http://127\.0\.0\.1:(\d+)/\?token=(\w+)", r.stdout) or [None])[0]

        rc, said, at = ui("--background", "--no-open", "--workspace", two)
        check("in the background it gives the terminal back and the page answers", rc == 0 and at and page(at), said)
        check("and it took over from the one in a window", until(lambda: g.proc.poll() is not None), g.said)
        was = active().get("id")
        rc, said, again = ui("--background", "--no-open", "--workspace", two)
        check("asked again for the same project it uses the server that runs", rc == 0 and again == at and active().get("id") == was, said)
        rc, said, other = ui("--background", "--no-open", "--workspace", one)
        check("for another project a new one takes over", rc == 0 and other == at and active().get("id") != was and page(other), said)
        fresh = program + ".new"
        shutil.copyfile(built, fresh)
        with open(fresh, "ab") as f:
            f.write(b"\0\0")
        os.chmod(fresh, 0o755)
        was = active().get("id")
        os.replace(fresh, program)
        check("an update restarts the background server as well", until(lambda: active().get("id") not in (None, was) and page(at), 30), active())
        rc, said, _ = ui("--stop")
        check("--stop ends it", rc == 0 and "is stopped" in said and page(at) is None, said)
        rc, said, _ = ui("--stop")
        check("with none running --stop says so", rc == 0 and "No web page server" in said, said)
    finally:
        for s in started:
            if s.proc.poll() is None:
                s.proc.kill()
        # Comment (constraint): a restarted server is a child of the one started here, so it is stopped through the record, as a new server would do it
        with open(record, "w") as f:
            json.dump({"id": "end", "port": 0, "token": "", "workspace": "the test's end"}, f)
        time.sleep(1)
        shutil.rmtree(base, ignore_errors=True)
    print("%d of %d passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
