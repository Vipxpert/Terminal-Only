# /llm_harness/tests/clash_again_test.py
"""Unsettled-clash test: in the manual chat flow, blocked work or a deadlock still waiting after the user relayed two more scripts of the same session prints UNSETTLED CLASH, which says to settle it with the holder by @MESSAGE while the holder is active and to open every reply with one very short sentence once it is idle; the clash itself, one further script, an identical repaste and auto-shell chats never get it."""
import json, os, subprocess, sys, tempfile, time
from harness_source import project_dir
MEMORY_DIR = project_dir()

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
WS = tempfile.mkdtemp(prefix="harness-clash-")
RESULTS = []


COUNT = [0]


def run(session, *lines, **env):
    COUNT[0] += 1
    title = env.pop("title", "try %d" % COUNT[0])
    head = ["@SCRIPT [S: %s]" % title, "@SESSION %s | clash test" % session, "@WORKSPACE " + WS]
    e = {k: v for k, v in os.environ.items() if not (k.startswith("CLAUDE_CODE") or k.startswith("CODEX_") or k.startswith("LLM_HARNESS_AGENT") or k == "LLM_HARNESS_HOST_SESSION")}
    e.update(env)
    p = subprocess.run([sys.executable, HARNESS], input="\n".join(head + list(lines) + [""]).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=e)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== L1 CONTRACT")[0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + out[-900:].replace("\n", "\n    "))


def main():
    with open(os.path.join(WS, "a.py"), "w") as f:
        f.write("x = 1\n")
    for name in ("b.py", "c.py"):
        with open(os.path.join(WS, name), "w") as f:
            f.write("y = 1\n")
    run("beta", "@SCOPE beta work | a.py")
    first = run("alpha", "@SCOPE alpha work | a.py")
    check("the clash itself is refused without the unsettled advice", "[SCOPE REFUSED]" in first and "UNSETTLED CLASH" not in first, first)
    one = run("alpha", "@GREP x")
    check("one further script is normal progress, not yet unsettled", "WAITING ON" in one and "UNSETTLED CLASH" not in one, one)
    second = run("alpha", "@GREP x")
    check("two relayed scripts past it, with an active holder, say to settle it by @MESSAGE", "UNSETTLED CLASH" in second and "@MESSAGE beta" in second and "is active" in second, second)
    path = os.path.join(WS, MEMORY_DIR, "sessions.json")
    with open(path) as f:
        reg = json.load(f)
    reg["beta"]["last_active"] = time.time() - 3 * 3600
    with open(path, "w") as f:
        json.dump(reg, f)
    third = run("alpha", "@GREP x")
    check("with an idle holder it says to open every reply with one very short sentence", "UNSETTLED CLASH" in third and "is idle" in third and "very short sentence" in third and "@MESSAGE beta" not in third, third)
    e = [run("epsilon", "@SCOPE eps work | a.py", title="same paste") for _ in range(3)]
    check("identical repastes are replayed, not relayed scripts, so they never make it unsettled", "[REPLAY]" in e[2] and "UNSETTLED CLASH" not in "".join(e), e[2])
    run("gamma", "@SCOPE gamma work | b.py")
    run("delta", "@SCOPE delta work | c.py")
    run("gamma", "@SCOPE gamma work | b.py, c.py")
    run("delta", "@SCOPE delta work | c.py, b.py")
    run("gamma", "@GREP y")
    g = run("gamma", "@GREP y")
    check("a deadlock relayed past is named as one, with how to break it", "UNSETTLED CLASH: the deadlock with delta" in g and "break the deadlock" in g, g)
    z = [run("zeta", "@SCOPE zeta work | a.py", LLM_HARNESS_AGENT="claude-code", LLM_HARNESS_HOST_SESSION="z1")]
    z += [run("zeta", "@GREP x", LLM_HARNESS_AGENT="claude-code", LLM_HARNESS_HOST_SESSION="z1") for _ in range(3)]
    check("an auto-shell chat never gets the unsettled advice", "UNSETTLED CLASH" not in "".join(z), z[-1])
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
