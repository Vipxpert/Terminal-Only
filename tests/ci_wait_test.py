# /llm_harness/tests/ci_wait_test.py
"""CI wait test: after @GIT_PUSH to a GitHub remote the harness waits for the checks GitHub reports on the pushed commit and says how they ended (a failure named with its link), says there is nothing to wait for when no check starts, only names the checks page when no one is at a terminal, and stays quiet with LLM_HARNESS_PUSH_WAIT=0. A fake gh answers; without gh a stand-in REST API on 127.0.0.1 answers: it is asked with the sign-in git's credential helper keeps, unsigned when there is none or after a 401 (the stored sign-in never erased), with a private repository's 404 and a spent rate limit said. The remote's URL is GitHub's while its push URL is a local bare repository. Runs the given harness."""
import http.server, json, os, shutil, stat, subprocess, sys, tempfile, threading, time

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []
FAKE_GH = '''#!/usr/bin/env python3
import json, os, sys, time
a = sys.argv[1:]
if len(a) < 2 or a[0] != "api":
    sys.exit(1)
st = os.environ["FAKE_GH_STATE"]
with open(st + ".args", "a") as fh:
    fh.write(a[1] + "\\n")
if a[1].endswith("/status"):
    print(json.dumps({"statuses": []}))
    sys.exit(0)
n = int(open(st).read()) if os.path.exists(st) else 0
open(st, "w").write(str(n + 1))
mode = os.environ.get("FAKE_GH_MODE", "fail")
if mode == "none":
    print(json.dumps({"check_runs": []}))
    sys.exit(0)
done = n >= 1
run = {"id": 7, "name": "deploy", "status": "completed" if done else "in_progress", "conclusion": ("failure" if mode == "fail" else "success") if done else None,
       "started_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()), "html_url": "https://github.com/o/r/runs/7"}
print(json.dumps({"check_runs": [run]}))
'''


FAKE_HELPER = '''#!/usr/bin/env python3
import os, sys
log = os.environ.get("FAKE_HELPER_LOG")
if log:
    with open(log, "a") as fh:
        fh.write(" ".join(sys.argv[1:]) + " GCM_INTERACTIVE=" + os.environ.get("GCM_INTERACTIVE", "") + "\\n")
if sys.argv[1:2] == ["get"]:
    sys.stdin.read()
    print("username=u")
    print("password=tok123")
'''


class Api(http.server.BaseHTTPRequestHandler):
    """A stand-in for GitHub's REST API: records the Authorization header of each request and answers by the server's mode."""

    def do_GET(self):
        st = self.server.state
        signed = self.headers.get("Authorization") or ""
        st["auth"].append(signed)
        if st["mode"] == "private" and not signed:
            return self.reply(404, {"message": "Not Found"})
        if st["mode"] == "reject" and signed:
            return self.reply(401, {"message": "Bad credentials"})
        if st["mode"] == "limit":
            return self.reply(403, {"message": "API rate limit exceeded"}, {"X-RateLimit-Remaining": "0"})
        if self.path.split("?")[0].endswith("/actions/workflows"):
            return self.reply(200, {"workflows": [{"path": ".github/workflows/tests.yml", "state": "disabled_manually" if st["mode"] == "disabled" else "active"}]})
        if self.path.split("?")[0].endswith("/status"):
            return self.reply(200, {"statuses": []})
        if st["mode"] == "disabled":
            return self.reply(200, {"check_runs": []})
        if st["mode"] == "none":
            return self.reply(200, {"check_runs": []})
        st["n"] += 1
        done = st["n"] >= 2
        run = {"id": 9, "name": "build", "status": "completed" if done else "in_progress", "conclusion": "success" if done else None,
               "started_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(time.time() - (300 if st["mode"] == "skew" else 0))), "html_url": "https://github.com/o/r/runs/9"}
        self.reply(200, {"check_runs": [run]})

    def reply(self, code, body, headers=None):
        data = json.dumps(body).encode()
        self.send_response(code)
        for k, v in (headers or {}).items():
            self.send_header(k, v)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *args):
        pass


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def git(ws, *args):
    return subprocess.run(["git", "-C", ws, "-c", "user.name=t", "-c", "user.email=t@t"] + list(args), stdout=subprocess.PIPE, stderr=subprocess.DEVNULL).stdout.decode().strip()


def push(ws, base, n, extra, gh=True):
    open(os.path.join(ws, "f.txt"), "a").write("%d\n" % n)
    git(ws, "commit", "-qam", "c%d" % n)
    state = os.path.join(base, "gh%d" % n)
    # Comment: LLM_HARNESS_ROLE stands in for a recorded role, which the role gate asks of every session that changes something (PM-292); role_gate_test checks the gate itself
    env = {"LLM_HARNESS_WORK_MODE": "collab", "LLM_HARNESS_ROLE": "developer"} | {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE_SESSION", "CODEX_", "OPENCODE_")) and k not in ("GH_TOKEN", "GITHUB_TOKEN")}
    env.update(PATH=(os.path.join(base, "bin") + os.pathsep if gh else "") + os.environ.get("PATH", ""), FAKE_GH_STATE=state, LLM_HARNESS_HOME=os.path.join(base, "home"),
               LLM_HARNESS_CI_POLL="0.3", LLM_HARNESS_CI_GRACE="2", LLM_HARNESS_CI_SETTLE="0.5")
    env.update(extra)
    text = "@SCRIPT [G: push %d]\n@WORKSPACE %s\n@SESSION pusher | push test\n@GIT_PUSH\n" % (n, ws)
    out = subprocess.run([sys.executable, HARNESS], input=text.encode(), env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120).stdout.decode("utf-8", "replace").split("=== L1 CONTRACT")[0]
    asked = open(state + ".args").read() if os.path.exists(state + ".args") else ""
    return out, asked, git(ws, "rev-parse", "HEAD")


def main():
    base = tempfile.mkdtemp(prefix="harness-ciwait-")
    os.makedirs(os.path.join(base, "bin"))
    os.makedirs(os.path.join(base, "home"))
    gh = os.path.join(base, "bin", "gh.py" if os.name == "nt" else "gh")
    open(gh, "w").write(FAKE_GH)
    os.chmod(gh, os.stat(gh).st_mode | stat.S_IEXEC | stat.S_IXGRP | stat.S_IXOTH)
    if os.name == "nt":
        # Comment (constraint): Windows runs no shebang script by name, so gh is a .cmd that hands the fake to this Python
        open(os.path.join(base, "bin", "gh.cmd"), "w").write('@"%s" "%%~dp0gh.py" %%*\n' % sys.executable)
    ws, bare = os.path.join(base, "ws"), os.path.join(base, "bare.git")
    subprocess.run(["git", "init", "-q", "--bare", bare])
    subprocess.run(["git", "init", "-q", ws])
    git(ws, "checkout", "-q", "-b", "work")
    open(os.path.join(ws, "f.txt"), "w").write("0\n")
    git(ws, "add", "-A")
    git(ws, "commit", "-qm", "start")
    git(ws, "remote", "add", "origin", "https://github.com/o/r.git")
    git(ws, "config", "remote.origin.pushurl", bare)
    out, asked, sha = push(ws, base, 1, {"LLM_HARNESS_PUSH_WAIT": "1", "FAKE_GH_MODE": "fail"})
    check("the push goes through", "[PUSHED]" in out, out)
    check("GitHub is asked about the pushed commit of the remote's repository", "repos/o/r/commits/%s/check-runs" % sha in asked, asked or out)
    check("a running check is shown, then its failure with its link", "deploy: in_progress" in out and "[CI FAILED] deploy: failure https://github.com/o/r/runs/7" in out, out)
    out, asked, sha = push(ws, base, 2, {"LLM_HARNESS_PUSH_WAIT": "1", "FAKE_GH_MODE": "pass"})
    check("checks that all pass are reported as passed", "[CI PASSED] 1 check(s)" in out, out)
    out, asked, sha = push(ws, base, 3, {"LLM_HARNESS_PUSH_WAIT": "1", "FAKE_GH_MODE": "none"})
    check("a push that starts no check ends after the grace time", "nothing to wait for" in out, out)
    out, asked, sha = push(ws, base, 4, {})
    check("with no one at a terminal it only names the checks page", "https://github.com/o/r/commit/%s/checks" % sha in out and "not waited for here" in out and not asked, out)
    out, asked, sha = push(ws, base, 5, {"LLM_HARNESS_PUSH_WAIT": "0"})
    check("LLM_HARNESS_PUSH_WAIT=0 keeps it quiet", "[PUSHED]" in out and "[CI" not in out and not asked, out)
    open(os.path.join(ws, "f.txt"), "a").write("kept\n")
    git(ws, "commit", "-qam", "kept")
    # Comment: LLM_HARNESS_ROLE stands in for a recorded role, which the role gate asks of every session that changes something (PM-292); role_gate_test checks the gate itself
    env = {"LLM_HARNESS_WORK_MODE": "collab", "LLM_HARNESS_ROLE": "developer"} | {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE_SESSION", "CODEX_", "OPENCODE_"))}
    env.update(LLM_HARNESS_HOME=os.path.join(base, "home"), LLM_HARNESS_PUSH_WAIT="0")
    env["LLM_HARNESS_PUSH_KEPT_OUT"] = os.path.join(base, "kept.txt")
    p = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--push-kept"], env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
    out = p.stdout.decode("utf-8", "replace")
    check("--push-kept pushes the kept branch and exits 0", p.returncode == 0 and "[PUSHED]" in out and git(bare, "rev-parse", "work") == git(ws, "rev-parse", "HEAD"), out)
    handed = open(env["LLM_HARNESS_PUSH_KEPT_OUT"]).read() if os.path.exists(env["LLM_HARNESS_PUSH_KEPT_OUT"]) else ""
    runs = "".join(open(os.path.join(r, n), errors="replace").read() for r, _, ns in os.walk(os.path.join(base, "home")) for n in ns if n.startswith("user_runs"))
    check("--push-kept hands its output back and records no run of its own", "[PUSHED]" in handed and "push-kept" not in runs, (handed, runs))
    inst = os.path.join(base, "inst")
    os.makedirs(inst)
    open(os.path.join(inst, "harness.py"), "w").write("import os, sys\nopen(sys.argv[0] + '.args', 'w').write(' '.join(sys.argv[1:]))\nopen(os.environ['LLM_HARNESS_PUSH_KEPT_OUT'], 'w').write('  [PUSHED] child line\\n')\nsys.exit(0)\n")
    import importlib.util
    try:
        spec = importlib.util.spec_from_file_location("harness_push_kept", HARNESS)
        hh = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(hh)
    except (ImportError, FileNotFoundError):
        hh = None
        print("SKIP ci wait in-process push_after_keep checks (the Rust test suite_ports_skills::ci_wait_suite has these checks)")
    if hh is not None:
        hh._JUST_INSTALLED[:] = [inst]
        real, sys.stdout = sys.stdout, hh.OutputTee(sys.stdout)
        try:
            ok = hh.push_after_keep()
            review = sys.stdout.text()
        finally:
            sys.stdout = real
        check("the child's push lines join the review's own output", "[PUSHED] child line" in review, review)
        asked = open(os.path.join(inst, "harness.py.args")).read() if os.path.exists(os.path.join(inst, "harness.py.args")) else ""
        check("after a keep that installed new code, the push runs in the installed harness", ok and asked.endswith("--push-kept") and "--workspace" in asked, asked)
    if shutil.which("gh", path=os.environ.get("PATH", "")):
        print("SKIP the checks without gh: a real gh is on PATH")
    else:
        srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Api)
        srv.state = {"mode": "pass", "n": 0, "auth": []}
        threading.Thread(target=srv.serve_forever, daemon=True).start()
        helper, hlog = os.path.join(base, "helper"), os.path.join(base, "helper.log")
        open(helper, "w").write(FAKE_HELPER)
        os.chmod(helper, os.stat(helper).st_mode | stat.S_IEXEC | stat.S_IXGRP | stat.S_IXOTH)
        rest = {"LLM_HARNESS_PUSH_WAIT": "1", "LLM_HARNESS_GITHUB_API": "http://127.0.0.1:%d" % srv.server_address[1], "LLM_HARNESS_CI_POLL_UNSIGNED": "0.3",
                "FAKE_HELPER_LOG": hlog, "NO_PROXY": "127.0.0.1,localhost", "no_proxy": "127.0.0.1,localhost"}

        def api_push(n, mode, signed):
            srv.state.update(mode=mode, n=0, auth=[])
            git(ws, "config", "--unset-all", "credential.helper")
            git(ws, "config", "credential.helper", "")
            if signed:
                # Comment (constraint): git runs a helper path through its sh, which cannot start a shebang script on Windows, so there it is a '!' command naming this Python
                git(ws, "config", "--add", "credential.helper", ("!'%s' '%s'" % (sys.executable.replace("\\", "/"), helper.replace("\\", "/"))) if os.name == "nt" else helper)
            out = push(ws, base, n, rest, gh=False)[0]
            return out, list(srv.state["auth"])

        out, auth = api_push(6, "pass", True)
        check("without gh the API is asked directly with the sign-in git keeps, and the token is never shown", "GitHub's API is asked directly, signed in" in out and "[CI PASSED] 1 check(s)" in out and auth and all(a == "Bearer tok123" for a in auth) and "tok123" not in out, (auth, out))
        out, auth = api_push(7, "pass", False)
        check("with no stored sign-in it asks unsigned", "unsigned (no GitHub sign-in" in out and "[CI PASSED]" in out and auth and not any(auth), (auth, out))
        out, auth = api_push(8, "reject", True)
        log = open(hlog).read() if os.path.exists(hlog) else ""
        check("a refused token is dropped for the rest of the wait, the stored sign-in is never erased, and no window is allowed", auth[:1] == ["Bearer tok123"] and "" in auth and "[CI PASSED]" in out and "erase" not in log and "get GCM_INTERACTIVE=never" in log, (auth, log, out))
        out, auth = api_push(9, "private", False)
        check("an unsigned 404 says the repository is probably private", "probably private" in out and "/checks" in out, out)
        out, auth = api_push(10, "limit", False)
        check("a spent rate limit ends the wait with the checks link", "limit for unsigned requests ran out" in out and "/checks" in out, out)
        out, auth = api_push(11, "skew", True)
        check("a run stamped minutes before this machine's clock still counts", "[CI PASSED] 1 check(s)" in out, out)
        os.makedirs(os.path.join(ws, ".github", "workflows"))
        open(os.path.join(ws, ".github", "workflows", "tests.yml"), "w").write("on:\n  push:\n    branches: [work]\n")
        git(ws, "add", "-A")
        rest["LLM_HARNESS_CI_GRACE_WORKFLOWS"] = "3"
        out, auth = api_push(12, "none", True)
        check("with a push workflow in the checkout, no check means a longer wait and a reason, never 'no CI'", "though tests.yml here runs on pushes" in out and "[CI NONE]" in out and "0 check run(s)" in out and "nothing to wait for" not in out, out)
        rest["LLM_HARNESS_CI_GRACE_WORKFLOWS"] = "30"
        rest["LLM_HARNESS_CI_GRACE_NO_ACTIONS"] = "60"
        began = time.time()
        out, auth = api_push(13, "disabled", True)
        check("when every push workflow is switched off on GitHub, it is named and the wait ends at once", "tests.yml is switched off on GitHub (disabled_manually)" in out and "nothing to wait for: every workflow here that runs on pushes is switched off" in out and "no check started" not in out and "[CI NONE]" not in out and time.time() - began < 30, out)
        srv.shutdown()
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
