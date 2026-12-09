# /llm_harness/tests/ci_wait_test.py
"""CI wait test: after @GIT_PUSH to a GitHub remote the harness waits for the checks GitHub reports on the pushed commit and says how they ended (a failure named with its link), says there is nothing to wait for when no check starts, only names the checks page when no one is at a terminal, and stays quiet with LLM_HARNESS_PUSH_WAIT=0. A fake gh answers; the remote's URL is GitHub's while its push URL is a local bare repository. Runs the given harness."""
import os, stat, subprocess, sys, tempfile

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


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def git(ws, *args):
    return subprocess.run(["git", "-C", ws, "-c", "user.name=t", "-c", "user.email=t@t"] + list(args), stdout=subprocess.PIPE, stderr=subprocess.DEVNULL).stdout.decode().strip()


def push(ws, base, n, extra):
    open(os.path.join(ws, "f.txt"), "a").write("%d\n" % n)
    git(ws, "commit", "-qam", "c%d" % n)
    state = os.path.join(base, "gh%d" % n)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE_SESSION", "CODEX_", "OPENCODE_"))}
    env.update(PATH=os.path.join(base, "bin") + os.pathsep + os.environ.get("PATH", ""), FAKE_GH_STATE=state, LLM_HARNESS_HOME=os.path.join(base, "home"),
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
    gh = os.path.join(base, "bin", "gh")
    open(gh, "w").write(FAKE_GH)
    os.chmod(gh, os.stat(gh).st_mode | stat.S_IEXEC | stat.S_IXGRP | stat.S_IXOTH)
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
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
