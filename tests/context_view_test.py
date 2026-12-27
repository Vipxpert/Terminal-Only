# /llm_harness/tests/context_view_test.py
"""What a chat's context is expected to hold: its runs' pieces by kind since its last compaction, at the terminal (--context-view), in a script (@CONTEXT held) and as data for the page; a cut's unread rest is not counted, and a compaction starts over."""
import json
import os
import subprocess
import sys
import tempfile
import time

HARNESS = os.path.abspath(sys.argv[1])
RESULTS = []
COUNT = [0]
base = os.path.realpath(tempfile.mkdtemp(prefix="context-view-"))
proj, home = os.path.join(base, "proj"), os.path.join(base, "home")
os.makedirs(proj)
os.makedirs(home)
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("CLAUDE", "CODEX"))}
ENV.update(HOME=home, LLM_HARNESS_HOME=home, LLM_HARNESS_NO_COPY="1", LLM_SKIP_DOCKER="1", LLM_HARNESS_FETCH="0", LLM_HARNESS_NO_PROMPT="1")


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        print("    " + str(out)[:2600].replace("\n", "\n    "))


def call(args, text=None, **env):
    p = subprocess.run([sys.executable, HARNESS] + args, input=text.encode("utf-8") if text else None, stdin=None if text else subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=dict(ENV, **env), cwd=proj)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def run(*lines, **kw):
    COUNT[0] += 1
    return call([], "\n".join(["@SCRIPT [C: run %d]" % COUNT[0], "@WORKSPACE " + proj, "@SESSION dev | the work"] + list(lines)) + "\n", **kw)


def view(*words):
    return call(["--workspace", proj, "--context-view"] + list(words))


def data(*words):
    return json.loads(view(*(list(words) + ["--json"])))


def kinds(v):
    return {k["kind"]: k["pieces"] for k in v["kinds"]}


def write(name, text):
    with open(os.path.join(proj, name), "w", newline="\n") as f:
        f.write(text)


write("a.txt", "one\nMARK-A\nthree\n")
write("b.txt", "one\nMARK-B\nthree\n")
write("t_test.py", "print('MARK-TEST ok')\n")
check("a project with no runs says so", "no finished run is saved" in view(), view())

run("@PROBE /b.txt | Lines | 1-3")
run("@PROBE /a.txt | Lines | 1-3", "@GREP MARK | in *.txt")
run("@SCOPE a | a.txt", "@TEXT_REPLACE /a.txt", "=== OLD ===", "one", "=== NEW ===", "ONE", "=== END ===", "@RUN python3 t_test.py", "@RUN echo MARK-ECHO")
v = data("dev")
k = kinds(v)
check("code read is listed by file with its lines", [(p["title"], p["part"]) for p in k["code"]] == [("/a.txt", "lines 1-3 of 3"), ("/b.txt", "lines 1-3 of 3")], k.get("code"))
check("a file changed after it was read is marked, and only that one", k["code"][0]["flags"] == ["file changed since"] and not k["code"][1]["flags"], k["code"])
check("code written, test output, other commands and searches each have their kind", [p["title"] for p in k["edits"]] == ["/a.txt"] and "t_test.py" in k["tests"][0]["title"] and "echo MARK-ECHO" in k["reads"][0]["title"] and len(k["searches"]) == 1, k)
check("a run's footer is counted by size", len(k["rules"]) == 3 and all(p["chars"] > 100 for p in k["rules"]), k.get("rules"))
piece = data("dev", k["tests"][0]["id"])
check("a piece's text is given by its id", "MARK-TEST ok" in piece["text"] and "MARK-ECHO" not in piece["text"], piece)
out = view("dev")
check("the terminal shows the kinds, the pieces and what is not counted", "=== CONTEXT OF dev" in out and "Code read [code]: 2 piece(s)" in out and "Test and build output" in out and "not in it: the user's messages" in out, out)
check("without a name it is the session that ran last", view() == out, view())
check("a kind shows only that kind", "Code read" in view("dev", "code") and "Searches" not in view("dev", "code"), view("dev", "code"))
check("an unknown word says what is possible", "'nope' is no kind" in view("dev", "nope"), view("dev", "nope"))
out = run("@CONTEXT held code")
check("a script gets the same list of its own chat", "=== CONTEXT OF dev" in out and "/b.txt | lines 1-3 of 3" in out, out)

run("@RUN seq -f 'filler-line-number-%g-abcdefghijklmnopqrstuvwxyz' 1 90", "@RUN echo again")
write("big.txt", "\n".join("big line %d %s" % (i, "x" * 60) for i in range(900)) + "\n")
run("@LIST_DIR /", LLM_HARNESS_AGENT="claude-code")
out = run("@PROBE /big.txt | Lines | 1-300", "@PROBE /big.txt | Lines | 301-600", "@PROBE /big.txt | Lines | 601-900", LLM_HARNESS_AGENT="claude-code")
big = [p for p in kinds(data("dev"))["code"] if p["title"] == "/big.txt"]
cut = "=== OUTPUT CUT" in out
total = sum(p["chars"] for p in big)
check("what a cut kept back is not counted", cut and 0 < total < 32000 or not cut and total > 50000, (cut, total, out[-600:]))

time.sleep(0.05)
call(["--workspace", proj, "--compacted", "dev", "the host's hook | High"])
run("@PROBE /b.txt | Lines | 1-3")
run("@L1_REFRESH a summary block | High")
v = data("dev")
check("a compaction starts over, and the refresh sent later for it does not start over again", v["windows"][0]["began"] == "compacted" and v["windows"][0]["runs"] == 2 and len(v["windows"]) == 2 and [p["title"] for p in kinds(v)["code"]] == ["/b.txt"], v["windows"])
check("'before' shows the context before the compaction", "/a.txt" in view("dev", "before") and data("dev", "2")["window"] == 2, view("dev", "before"))
run("@L1_REFRESH noticed it myself | High")
check("a refresh with no hook before it does start over", len(data("dev")["windows"]) == 3, data("dev")["windows"])
run("@LIST_DIR /", CLAUDE_CODE_SESSION_ID="host-one")
check("a chat id seen for the first time does not start over", len(data("dev")["windows"]) == 3, data("dev")["windows"])
run("@LIST_DIR /", CLAUDE_CODE_SESSION_ID="host-two")
check("another chat under the name starts over", data("dev")["windows"][0]["began"] == "new chat", data("dev")["windows"])
print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
