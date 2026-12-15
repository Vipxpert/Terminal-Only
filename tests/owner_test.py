# /llm_harness/tests/owner_test.py
"""The owner rule and a new chat's friction: on a machine whose harness is installed from a Terminal-Only checkout, an auto-shell chat is told once per rules window to offer trust early and to end with its harness friction; elsewhere it is not. The NOT TRUSTED line names the desk or the hand-off's @WORKSPACE line. A script pasted outside every project runs in the one listed project that knows its session, and stops when several do."""
import json, os, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "harness.py")
BASE = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
ROOT = tempfile.mkdtemp(prefix="harness-owner-")
HOME = os.path.join(ROOT, "home")
BASE["LLM_HARNESS_HOME"] = HOME
AGENT = dict(BASE, LLM_HARNESS_AGENT="1", LLM_HARNESS_DESK="0", LLM_HARNESS_FETCH="off")
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def run(env, lines, cwd=None, ws=None):
    COUNT[0] += 1
    head = ["@SCRIPT [P: owner %d]" % COUNT[0]] + (["@WORKSPACE " + ws] if ws else [])
    p = subprocess.run([sys.executable, HARNESS], input=("\n".join(head + lines) + "\n").encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env, cwd=cwd or ROOT)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def folder(*parts):
    d = os.path.join(ROOT, *parts)
    os.makedirs(d, exist_ok=True)
    return d


def main():
    os.makedirs(HOME, exist_ok=True)
    src = folder("checkout")
    open(os.path.join(src, "harness.py"), "w").write("# checkout\n")
    folder("checkout", ".git")
    plain = folder("plain-copy")
    open(os.path.join(plain, "harness.py"), "w").write("# copy\n")
    a, b, c = folder("proj-a"), folder("proj-b"), folder("proj-c")
    owner = dict(AGENT, LLM_HARNESS_SOURCE=src)
    out = run(owner, ["@SESSION s1 | owner test", "@LIST_DIR /"], ws=a)
    check("on the owner's machine a chat is told to offer trust early and to end with its harness friction", "=== OWNER: the user builds Terminal-Only itself" in out and "'Harness friction'" in out, out[-2500:])
    check("the NOT TRUSTED line says where edits go, or what a hand-off needs", "NOT TRUSTED:" in out and ("never hand the user a script to paste" in out or "carries '@WORKSPACE" in out), out[-2500:])
    out = run(owner, ["@SESSION s1 | owner test", "@LIST_DIR /"], ws=a)
    check("the owner line speaks once per rules window", "=== OWNER:" not in out, out[-1500:])
    out = run(AGENT, ["@SESSION s2 | owner test", "@LIST_DIR /"], ws=a)
    check("with no source checkout there is no owner line", "OWNER:" not in out, out[-1500:])
    out = run(dict(AGENT, LLM_HARNESS_SOURCE=plain), ["@SESSION s3 | owner test", "@LIST_DIR /"], ws=a)
    check("a source folder without git is no checkout, so no owner line", "OWNER:" not in out, out[-1500:])
    run(BASE, ["@SESSION only-b | owner test"], ws=b)
    run(BASE, ["@SESSION twice | owner test"], ws=b)
    run(BASE, ["@SESSION twice | owner test"], ws=c)
    json.dump({"projects": {p: {"last_used": 1} for p in (a, b, c)}}, open(os.path.join(HOME, "projects.json"), "w"))
    out = run(BASE, ["@SESSION only-b | owner test", "@LIST_DIR /"], cwd=HOME)
    check("a script pasted outside every project runs in the one listed project that knows its session", "session only-b is registered in %s, so it runs there" % b in out, out[:1500])
    out = run(BASE, ["@SESSION twice | owner test", "@LIST_DIR /"], cwd=HOME)
    check("when several listed projects know the session it stops for @WORKSPACE", "[REFUSED]" in out and "@WORKSPACE" in out, out[:1500])
    out = run(BASE, ["@SESSION only-b | owner test", "@LIST_DIR /"], cwd=c)
    check("a script pasted inside another project still stops", "[REFUSED]" in out, out[:1500])
    hook = open(os.path.join(os.path.dirname(HARNESS), "adapters", "claude-code", "pretooluse_hook.py"), encoding="utf-8").read()
    check("the hook's refusal of a host tool carries the read syntax", "@PROBE /<file> | Lines | 1-200" in hook)
    print("owner: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
