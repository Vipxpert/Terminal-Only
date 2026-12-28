# /llm_harness/tests/multi_session_postmortem_test.py
"""# tree-scope:, session branch pinning, scope-feed overlap filtering, path: signals and the [L1-Harness] plain-prose exception. Runs the given program as a manual chat's sessions do: @TREE check, @SCOPE and @GIT_COMMIT on branches, a skill imported with --context-import and approved by a y typed at a pseudo-terminal."""
import json
import os
import subprocess
import sys
import tempfile

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(REPO_ROOT, "harness.py")
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import tty_answer as T  # noqa: E402

ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE", "CODEX_", "OPENCODE")) or k in ("LLM_HARNESS_SELF", "LLM_HARNESS_BIN", "LLM_HARNESS_HOME")}
# Comment: LLM_HARNESS_ROLE stands in for a recorded role, which the role gate asks of every session that changes something (PM-292); role_gate_test checks the gate itself
ENV.update(LLM_HARNESS_ROLE="developer", LLM_SKIP_DOCKER="1", LLM_HARNESS_FETCH="0")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1000:].replace("\n", "\n    "))


def run(ws, session, *lines):
    text = "\n".join(["@WORKSPACE " + ws, "@SESSION %s | postmortem test" % session] + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def cli(ws, *args):
    p = subprocess.run([sys.executable, HARNESS, "--workspace", ws] + list(args), stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=ENV)
    return p.returncode, p.stdout.decode("utf-8", "replace").replace("\r", "")


def git(ws, *args):
    return subprocess.run(["git", "-C", ws] + list(args), stdout=subprocess.PIPE, stderr=subprocess.STDOUT).stdout.decode("utf-8", "replace")


def write(ws, rel, text):
    path = os.path.join(ws, rel)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)


def project(git_repo=False):
    ws = tempfile.mkdtemp(prefix="harness-pm-")
    write(ws, "workers/roas/fit.py", "def fit():\n    return 1\n")
    write(ws, "workers/roas/extra.py", "def extra():\n    return 2\n")
    write(ws, "apis/unrelated.py", "def u():\n    return 0\n")
    write(ws, "apps/portal/HomeView.vue", "<template></template>\n")
    if git_repo:
        git(ws, "init", "-q", "-b", "main")
        git(ws, "-c", "user.name=t", "-c", "user.email=t@t", "add", "-A")
        git(ws, "-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "init")
        cli(ws, "--work-mode", "solo")
    return ws


def tree_scope():
    ws = project()
    proj = os.path.basename(ws)
    end = "\u2514\u2500\u2500 "
    write(ws, "docs/trees/tree_roas.txt", "\n".join([
        "# /%s/docs/trees/tree_roas.txt" % proj,
        "# tree-scope: /workers/roas/**",
        "/%s" % proj,
        end + "/workers/roas (ROAS)",
        "    " + end + "fit.py (Fit)",
        "        " + end + "fit() (Main)",
    ]) + "\n")
    out = run(ws, "roas", "@TREE check /docs/trees/tree_roas.txt")
    check("# tree-scope: includes in-domain extra.py and excludes unrelated apis/unrelated.py",
          "/workers/roas/extra.py" in out and "apis/unrelated.py" not in out, out)


def branch_pinning():
    ws = project(git_repo=True)
    run(ws, "roas", "@SCOPE roas | /workers/roas/fit.py")

    def commit_on(branch):
        git(ws, "checkout", "-q", "-B", branch)
        write(ws, "workers/roas/fit.py", "def fit():\n    return %d\n" % (len(branch) + 1))
        return run(ws, "roas", "@GIT_COMMIT fix(roas): change fit on %s" % branch, "/workers/roas/fit.py", "@END_GIT_COMMIT")

    out = commit_on("trust/i18n-vi-20261209-141443")
    check("session_branch_mismatch blocks committing onto another session's trust/* branch",
          "[BRANCH MISMATCH]" in out and "another session's trusted checkpoint branch" in out, out)
    out = commit_on("feature-x")
    check("session_branch_mismatch blocks committing onto diverged branch",
          "[BRANCH MISMATCH]" in out and "expects branch 'main', but HEAD is on 'feature-x'" in out, out)
    own = [commit_on("main"), commit_on("trust/roas-20261216-120000")]
    check("session_branch_mismatch allows own pinned branch and own trust/* branch",
          all("[BRANCH MISMATCH]" not in o and "[COMMITTED]" in o for o in own), "\n----\n".join(own))

    path = next(os.path.join(d, "sessions.json") for d, _, files in os.walk(os.path.join(ws, ".git")) if "sessions.json" in files)
    with open(path, encoding="utf-8") as f:
        reg = json.load(f)
    reg["roas"]["aliases"] = ["roas-before"]
    with open(path, "w", encoding="utf-8") as f:
        json.dump(reg, f)
    out = commit_on("trust/roas-before-20261224-170515")
    check("a renamed session still commits on the checkpoint branch made under its earlier name",
          "[BRANCH MISMATCH]" not in out and "[COMMITTED]" in out, out)
    out = commit_on("trust/someone-20261224-170515")
    check("an earlier name opens no other session's checkpoint branch", "[BRANCH MISMATCH]" in out, out)


def scope_feed():
    ws = project()
    run(ws, "roas", "@SCOPE roas | /workers/roas/fit.py")
    run(ws, "other-a", "@SCOPE unrelated | /apps/portal/HomeView.vue")
    run(ws, "other-b", "@SCOPE unrelated 2 | /apis/unrelated.py")
    run(ws, "other-c", "@SCOPE same dir | /workers/roas/extra.py")
    out = run(ws, "roas", "@LIST_DIR /workers")
    check("announce_scope_changes shows overlapping/same-dir event and hides unrelated firehose with compact count",
          "other-c scope set" in out and "other-a" not in out.split("=== THIS SESSION")[0] and "+2 unrelated scope change(s)" in out, out)
    return ws


def path_signals(ws):
    def skill(*globs):
        return {"id": "pm", "kind": "skill", "description": "path signals", "tags": [], "rules": [
            {"id": "r%d" % i, "layers": [
                {"id": "wait", "text": "", "exits": [{"when": {"any": ["path:" + g]}, "go": "next"}]},
                {"id": "open", "text": "Path %d open." % i, "exits": [{"when": {"words": "done"}, "go": "first"}]},
            ]} for i, g in enumerate(globs)]}

    def imported(sk):
        path = os.path.join(tempfile.mkdtemp(), "bundle.json")
        with open(path, "w", encoding="utf-8") as f:
            json.dump([sk], f)
        return cli(ws, "--context-import", path)

    rc_bad, bad = imported(skill(""))
    rc_ok, ok = imported(skill("workers/roas/*", "apis/*"))
    check("layer_signal_known accepts path:<glob>", rc_bad != 0 and rc_ok == 0, bad + "\n----\n" + ok)
    name = "layer_signal_reason matches session scope for path:workers/roas/* and skips unrelated path:apis/*"
    if not T.AVAILABLE:
        T.no_terminal(name, "the skill holding the rules needs the owner's y typed at a terminal into --skills approve")
        return
    s = T.Screen([sys.executable, HARNESS, "--skills", ws, "approve", "pm"], dict(ENV))
    try:
        s.wait_for("Approve", 30)
        s.pump(0.3)
        s.press("y\r")
        s.pump(3)
    finally:
        s.close()
    out = run(ws, "roas", "@LIST_DIR /workers") + run(ws, "roas", "@LIST_DIR /apis")
    # Comment: a signal exit moves its rule with no [RULE MOVED] line; the rule's line then names the layer and the reason, the session scope that matched
    check(name, "[pm/r0] (layer open" in out and "session scope matches workers/roas/*" in out and "[pm/r1] (layer open" not in out, "\n".join(l for l in out.splitlines() if "pm" in l or "path:" in l or "SKILL" in l.upper()))


def main():
    tree_scope()
    branch_pinning()
    path_signals(scope_feed())
    # 5. [L1-Harness] (chat) contains the third plain-prose discussion exception.
    wf = open(os.path.join(REPO_ROOT, "workflow_commands.txt"), encoding="utf-8").read()
    check("[L1-Harness] (chat) exempts pure discussion/answer turns from manifest and empty script",
          "third exception, a pure discussion/answer turn" in wf)
    print("multi-session postmortem: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
