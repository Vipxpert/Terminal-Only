# /llm_harness/tests/clash_again_test.py
"""Clash-again test: in the manual chat flow, a scope clash that comes back in a later script of the same session says to settle it with the holder by @MESSAGE while the holder is active, and to wake the user with one very short sentence once it is idle; the first clash says neither, a refused change into another scope counts too, and auto-shell chats never get it."""
import json, os, subprocess, sys, tempfile, time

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
    run("beta", "@SCOPE beta work | a.py")
    first = run("alpha", "@SCOPE alpha work | a.py")
    check("a first clash is refused without the repeat advice", "[SCOPE REFUSED]" in first and "[CLASH AGAIN]" not in first, first)
    second = run("alpha", "@SCOPE alpha work | a.py")
    check("the same clash again, with an active holder, says to settle it by @MESSAGE", "[CLASH AGAIN]" in second and "@MESSAGE beta" in second and "is active" in second, second)
    path = os.path.join(WS, ".llm_harness", "sessions.json")
    with open(path) as f:
        reg = json.load(f)
    reg["beta"]["last_active"] = time.time() - 3 * 3600
    with open(path, "w") as f:
        json.dump(reg, f)
    third = run("alpha", "@SCOPE alpha work | a.py")
    check("with an idle holder it says to wake the user with one very short sentence", "[CLASH AGAIN]" in third and "is idle" in third and "very short sentence" in third and "@MESSAGE beta" not in third, third)
    e1 = run("epsilon", "@SCOPE eps work | a.py", title="same paste")
    e2 = run("epsilon", "@SCOPE eps work | a.py", title="same paste")
    check("an identical repaste of a clashing script is replayed and carries the repeat advice", "[REPLAY]" in e2 and "[CLASH AGAIN]" in e2 and "[CLASH AGAIN]" not in e1, e2)
    edit = ["@TEXT_REPLACE /a.py", "=== OLD ===", "x = 1", "=== NEW ===", "x = 2", "=== END ==="]
    g1 = run("gamma", *edit)
    g2 = run("gamma", *edit)
    check("a change refused inside another session's scope counts as a clash when it comes back", "[CLASH AGAIN]" not in g1 and "[CLASH AGAIN]" in g2, g2)
    d1 = run("delta", "@SCOPE delta work | a.py", LLM_HARNESS_AGENT="claude-code", LLM_HARNESS_HOST_SESSION="d1")
    d2 = run("delta", "@SCOPE delta work | a.py", LLM_HARNESS_AGENT="claude-code", LLM_HARNESS_HOST_SESSION="d1")
    check("an auto-shell chat never gets the repeat advice", "[CLASH AGAIN]" not in d1 + d2, d2)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
