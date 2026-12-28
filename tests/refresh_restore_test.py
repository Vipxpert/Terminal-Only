# /llm_harness/tests/refresh_restore_test.py
"""A refresh gives back the exact text that would get lost (the owner, PM-360): the goal, the notes, and each layered item at the layer this session reached, with its text in full: a standing rule expanded, a case opened, a layered skill moved past its first layer, a note opened and a knowledge entry read. Checked word for word after @L1_REFRESH in the middle of a prompt, and after a host compaction whose hook (--compacted --host) starts in the main folder while the session works in a worktree. A refresh moves no layer, never shows an earlier layer as the current one, and no line of it says a part is unchanged or was listed earlier. When it is too long for one output, the following runs bring the rest."""
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ENGINE = os.environ.get("LLM_RUST_BIN") or os.environ.get("LLM_HARNESS_ENGINE")
if not ENGINE or not os.path.isfile(ENGINE) or os.name == "nt":
    print("SKIP needs a built rust engine (LLM_RUST_BIN) and a pseudo-terminal")
    sys.exit(0)
TMP = os.path.realpath(tempfile.mkdtemp(prefix="refresh-restore-"))
WS, WT = os.path.join(TMP, "ws"), os.path.join(TMP, "wt")
INST, LIB = os.path.join(TMP, "install"), os.path.join(TMP, "lib")
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
# Comment: LLM_HARNESS_ROLE stands in for a recorded role, which the role gate asks of a session that changes something (PM-292); no @ROLE is sent, since a pick over the stand-in is refused today (rust-direct fault 8)
ENV.update(LLM_HARNESS_ROLE="developer", LLM_HARNESS_WORK_MODE="collab", LLM_HARNESS_HOME=os.path.join(TMP, "home"), LLM_HARNESS_PERSONAL_SKILLS=os.path.join(TMP, "personal"),
           LLM_HARNESS_SKILLS=os.path.join(TMP, "hskills"), LLM_HARNESS_FETCH="0", LLM_HARNESS_NO_REAL_TABS="1", LLM_HARNESS_DESK_TEST_TAB="1", LLM_SKIP_DOCKER="1",
           LLM_HARNESS_SELF=os.path.join(INST, "harness.py"), LLM_HARNESS_KNOWLEDGE=LIB)
for who in ("AUTHOR", "COMMITTER"):
    ENV.update({"GIT_%s_NAME" % who: "t", "GIT_%s_EMAIL" % who: "t@t"})
SID_A, SID_B = "0a0a0a0a-0000-4000-8000-00000000r001", "0a0a0a0a-0000-4000-8000-00000000r002"
GOAL = "REFRESH-GOAL-7Q keep every reached layer whole"
NOTE_FULL = "NOTE-BRIEF-7Q NOTE-DETAIL-7Q"
SKILL_L1, SKILL_L2 = "SKILL-L1-7Q look at the step before you begin", "SKILL-L2-7Q do the step in full and say when it is done"
KB = ("KB-SYMPTOM-7Q", "KB-TRAP-7Q", "KB-FIX-7Q")
SKIPPED = re.compile(r"unchanged|(listed|in full|shown) earlier|not repeated", re.I)
W = lambda text: {"words": text}
SKILL = {"id": "rfskill", "kind": "skill", "description": "a refresh fixture", "rules": [
    {"id": "step", "layers": [{"id": "look", "text": SKILL_L1, "exits": [{"when": W("the step is needed"), "go": "next"}]},
                              {"id": "do", "text": SKILL_L2, "exits": [{"when": W("the step is done"), "go": "first"}]}]}]}
SKILL2 = json.loads(json.dumps(SKILL).replace("rfskill", "rfskill2").replace("SKILL-L1-7Q", "SKILL2-L1-7Q").replace("SKILL-L2-7Q", "SKILL2-L2-7Q"))
RESULTS = []
STEP = [0]


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else "\n    " + str(out)[-1800:].replace("\n", "\n    ")))


def flat(text):
    # Comment: word for word means the same words in the same order; only runs of white space are made one, since a footer may wrap a line
    return " ".join(text.split())


def git(cwd, *a):
    return subprocess.run(["git"] + list(a), cwd=cwd, env=ENV, check=True, capture_output=True, text=True).stdout.strip()


def cli(cwd, *a):
    r = subprocess.run([ENGINE] + list(a), cwd=cwd, env=ENV, capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=60)
    return r.stdout + r.stderr


def chat(ws, session, sid, *lines, extra=None):
    STEP[0] += 1
    text = "\n".join(["@SCRIPT [P: step %d]" % STEP[0], "@WORKSPACE " + ws, "@SESSION %s | refresh work" % session] + list(lines) + [""])
    env = dict(ENV, LLM_HARNESS_AGENT="claude-code", CLAUDE_CODE_SESSION_ID=sid, **(extra or {}))
    r = subprocess.run([ENGINE], input=text, cwd=ws, env=env, capture_output=True, text=True, timeout=120)
    return r.stdout + r.stderr


def approve(name, ws):
    import pty, select, time
    pid, fd = pty.fork()
    if pid == 0:
        os.chdir(ws)
        os.execve(ENGINE, [ENGINE, "--skills", ws, "approve", name], ENV)
    out, sent, end = b"", False, time.time() + 30
    while time.time() < end:
        if not select.select([fd], [], [], 0.5)[0]:
            continue
        try:
            chunk = os.read(fd, 4096)
        except OSError:
            break
        if not chunk:
            break
        out += chunk
        if not sent and b"(y/N)" in out:
            os.write(fd, b"y\n")
            sent = True
    os.waitpid(pid, 0)
    return sent, out.decode("utf-8", "replace")


def shown(out, tag):
    """The text a layered item showed when it opened: its rules-print line after the '(...)' that says where it stands."""
    for line in out.replace("\r", "").split("\n"):
        line = line.strip()
        for head in ("[NEW] [%s] " % tag, "[CHANGED] [%s] " % tag, "[%s] " % tag):
            if line.startswith(head) and ") " in line:
                return line.split(") ", 1)[1]
    return ""


def open_all(ws, session, sid):
    """Opens each layered item past its first layer; returns the texts the rule and the case showed, and the note's id."""
    added = chat(ws, session, sid, "@NOTE_ADD own | NOTE-BRIEF-7Q || NOTE-DETAIL-7Q")
    note = (re.search(r"\[NOTE ADDED\] (N\d+)", added) or re.search(r"(N\d+)", "N000")).group(1)
    chat(ws, session, sid, "@RULE_GO note/%s 1 | I need the detail" % note)
    case = shown(chat(ws, session, sid, "@RULE_GO case/advisor 1 | the user says the page looks wrong"), "case/advisor")
    # Comment: R-run-dollar is a rule of the real workflow_commands.txt, copied into this test's install
    rule = shown(chat(ws, session, sid, "@RULE_EXPAND R-run-dollar | an argument starts with a dollar sign"), "R-run-dollar")
    moved = chat(ws, session, sid, "@RULE_GO rfskill/step 1 | the step is needed")
    read = chat(ws, session, sid, "@KB demo-sentinel")
    return note, case, rule, moved, read, added


def judge(where, out, note, case, rule, skipped=True):
    f = flat(out)
    check("%s: the goal comes back word for word" % where, flat(GOAL) in f, out)
    check("%s: the note comes back opened, in full" % where, NOTE_FULL in f, out)
    check("%s: the expanded rule comes back with the text it showed" % where, bool(rule) and flat(rule) in f, (rule, out))
    check("%s: the case comes back at its open layer with the text it showed" % where, bool(case) and flat(case) in f, (case, out))
    check("%s: the skill comes back at its second layer, in full" % where, SKILL_L2 in f, out)
    check("%s: and its first layer is not shown as the current one" % where, SKILL_L1 not in f, out)
    check("%s: the knowledge entry read comes back in full" % where, all(k in f for k in KB), out)
    if skipped:
        # Comment: a standing rule's own text may use these words ('[REVISIT] (read before, unchanged since)' in L1-No-Guess), so a rule's line is its content, not a notice that something was left out; [L1-Compact] is a notice
        bad = [l for l in out.split("\n") if SKIPPED.search(l) and not (re.match(r"\s*\[(L1-|R-)", l) and not l.lstrip().startswith("[L1-Compact]"))]
        check("%s: no line says a part is unchanged or was listed earlier" % where, not bad, "\n".join(SKIPPED.sub(lambda m: ">>" + m.group(0) + "<<", l)[:140] + " ... " + l[max(0, SKIPPED.search(l).start() - 80):SKIPPED.search(l).end() + 60] for l in bad[:8]))


os.makedirs(INST)
os.makedirs(LIB)
for name in (os.path.join("archive", "harness.py"), "workflow_commands.txt"):
    shutil.copy(os.path.join(ROOT, name), INST)
with open(os.path.join(LIB, "demo.txt"), "w") as f:
    f.write("# tech: demo\n# detect: demolib\n\n## demo-sentinel\ntags: demo, high-confidence\nsymptom: %s\ntrap: %s\nfix: %s\nobserved: o\nvariables: v\nverified: tested\n" % KB)
os.makedirs(WS)
with open(os.path.join(WS, "big.txt"), "w") as f:
    f.write("\n".join("line %05d %s" % (i, "y" * 70) for i in range(400)) + "\n")
git(WS, "init", "-q", "-b", "main")
sk = os.path.join(TMP, "skill.json")
with open(sk, "w") as f:
    json.dump(SKILL, f)
out = cli(WS, "--context-import", sk)
sent, said = approve("rfskill", WS)
check("the layered skill is imported and approved", sent and os.path.isdir(os.path.join(WS, ".agents", "skills", "rfskill")), out + said)
with open(sk, "w") as f:
    json.dump(SKILL2, f)
out = cli(WS, "--context-import", sk)
sent, said = approve("rfskill2", WS)
check("a second layered skill is imported and approved", sent, out + said)
git(WS, "add", ".")
git(WS, "commit", "-qm", "start")

# 1) @L1_REFRESH in the middle of a prompt
cli(WS, "--workspace", WS, "--new-turn", "ev-1")
first = chat(WS, "alpha", SID_A, "@GOAL " + GOAL)
check("the skill fits the session and shows its first layer", SKILL_L1 in flat(first), first)
note, case, rule, moved, read, added = open_all(WS, "alpha", SID_A)
check("the note is added", note != "N000", added)
check("the skill moves to its second layer", SKILL_L2 in flat(moved), moved)
check("the entry is read", all(k in read for k in KB), read)
chat(WS, "alpha", SID_A, "@LIST_DIR /")
chat(WS, "alpha", SID_A, "@LIST_DIR /")
out = chat(WS, "alpha", SID_A, "@L1_REFRESH a summary replaced the turns | High")
judge("mid-prompt refresh", out, note, case, rule)
chat(WS, "alpha", SID_A, "@LIST_DIR /")
again = chat(WS, "alpha", SID_A, "@L1_REFRESH a second check | High")
judge("a refresh moves no layer (the next refresh)", again, note, case, rule, skipped=False)
# Comment (decision): cli-redesign (PM-442, the owner): what a refresh gives back stands in the chat again and the next compaction loses it again, so it comes back at EVERY refresh until it exits, is discarded or the session ends
third = chat(WS, "alpha", SID_A, "@L1_REFRESH a third check | High")
judge("a third refresh in a row still gives every item back whole", third, note, case, rule, skipped=False)
gone = chat(WS, "alpha", SID_A, "@L1_REFRESH without the library | High", extra={"LLM_HARNESS_KNOWLEDGE": os.path.join(TMP, "no-library")})
check("an entry whose text cannot be found is still named, and said to be missing (never silence under the header)", bool(re.search(r"demo-sentinel[^\n]*(missing|not found|cannot be found|no text)", gone, re.I)), [l[:200] for l in gone.split("\n") if "demo-sentinel" in l or "Restore" in l])

# 2) a host compaction: the session in a worktree, the hook started in the main folder
git(WS, "worktree", "add", "-q", WT, "-b", "side")
cli(WT, "--workspace", WT, "--new-turn", "ev-2")
# Comment: the safe side of a shared approval (PM-450): a skill whose text in the worktree differs from what the user approved is not approved there
lj = os.path.join(WT, ".agents", "skills", "rfskill2", "layers.json")
with open(lj, encoding="utf-8") as f:
    text = f.read()
with open(lj, "w", encoding="utf-8") as f:
    f.write(text.replace("SKILL2-L1-7Q", "SKILL2-EDIT-7Q"))
seen = chat(WT, "beta", SID_B, "@LIST_DIR /")
check("a skill the user approved in the main folder fits a session in its worktree", SKILL_L1 in flat(seen), seen)
check("a skill whose text in the worktree differs from the approved one is not approved there", "SKILL2-L1-7Q" in text and "SKILL2-EDIT-7Q" not in seen and "SKILL2-L1-7Q" not in seen, [l[:200] for l in seen.split("\n") if "SKILL2" in l or "rfskill2" in l])
note_b, case_b, rule_b, moved_b, read_b, _ = open_all(WT, "beta", SID_B)
check("in the worktree the skill moves to its second layer too", SKILL_L2 in flat(moved_b), moved_b)
check("and the entry is read there", all(k in read_b for k in KB), read_b)
chat(WT, "beta", SID_B, "@LIST_DIR /")
hook = cli(WS, "--workspace", WS, "--compacted", "--host", SID_B)
out = chat(WT, "beta", SID_B, "@LIST_DIR /")
check("after the hook in the main folder, the worktree session's next run knows it was compacted", "COMPACTION DETECTED" in out, (hook, out[:1500]))
judge("after --compacted --host", out, note_b, case_b, rule_b)

# 3) too long for one output: the following runs bring the rest
big = {"LLM_HARNESS_EXPERIMENTAL_CONTEXT": "1"}
parts = [chat(WS, "alpha", SID_A, "@L1_REFRESH a summary replaced the turns | High", "@PROBE /big.txt | Lines | 1-250", extra=big)]
for _ in range(4):
    if not re.search(r"@MORE|CONTINUED", parts[-1]):
        break
    parts.append(chat(WS, "alpha", SID_A, "@MORE", extra=big))
check("each part stays under the host's limit", all(len(p) <= 25000 for p in parts), [len(p) for p in parts])
judge("a refresh cut for the host's limit, with the runs after it", "\n".join(parts), note, case, rule, skipped=False)

# 4) a refresh well over the host's limit by itself: a lone @L1_REFRESH with a big footer (PM-411, PM-434: 29.7 KB came out of a lone refresh and the host kept a 2 KB preview)
SID_C, LIMIT, notes = "0a0a0a0a-0000-4000-8000-00000000r003", 30000, []
for k in range(30):
    detail = "BIGNOTE-%02d-7Q " % k + " ".join("w%02d" % (i % 50) for i in range(140))
    added = chat(WS, "gamma", SID_C, "@NOTE_ADD own | brief %02d || %s" % (k, detail))
    nid = re.search(r"\[NOTE ADDED\] (N\d+)", added)
    if nid:
        chat(WS, "gamma", SID_C, "@RULE_GO note/%s 1 | the detail is needed" % nid.group(1))
        notes.append(detail)
check("the big session holds 30 opened notes", len(notes) == 30, len(notes))
# Comment: the first part says OUTPUT CUT (or RULES CONTINUED), each later one '=== MORE (<n> characters still wait: send @MORE again)', the last 'this is the last part'
MORE = re.compile(r"=== (OUTPUT CUT|RULES CONTINUED)|still wait: send @MORE")


def parts_of(body, mode=None):
    parts = [chat(WS, "gamma", SID_C, body, extra=mode)]
    for _ in range(10):
        if not MORE.search(parts[-1]):
            break
        parts.append(chat(WS, "gamma", SID_C, "@MORE", extra=mode))
    return parts


def judge_big(where, parts):
    sizes = [(len(p), len(p.encode("utf-8"))) for p in parts]
    check("%s: each run's whole output, header and footer included, stays under 30,000 characters and bytes" % where, all(c <= LIMIT and b <= LIMIT for c, b in sizes), sizes)
    joined = flat("\n".join(parts))
    lost = [n[:14] for n in notes if flat(n) not in joined]
    check("%s: the runs joined hold every opened note in full, and the goal" % where, not lost and flat(GOAL) in joined, (lost, len(parts)))


held = lambda out: [n[:14] for n in notes if flat(n) in flat(out)] + (["goal"] if flat(GOAL) in flat(out) else [])
# Comment: both ways a Claude Code chat runs: the plain mode and the experimental context mode; the host keeps only a preview of any output over its limit in either
for label, mode in (("plain mode", None), ("experimental context mode", {"LLM_HARNESS_EXPERIMENTAL_CONTEXT": "1"})):
    judge_big("%s, a lone @L1_REFRESH" % label, parts_of("@L1_REFRESH a summary replaced the turns | High", mode))
    first = chat(WS, "gamma", SID_C, "@L1_REFRESH a summary replaced the turns | High", extra=mode)
    again = parts_of("@L1_REFRESH sent again before the rest was read | High", mode)
    check("%s, a second @L1_REFRESH sent before the rest was read starts again from the beginning" % label, held(again[0]) == held(first) and held(first), (held(first), held(again[0])))
    judge_big("%s, the second @L1_REFRESH" % label, again)
    chat(WS, "gamma", SID_C, "@PROBE /big.txt | Lines | 1-400", extra=mode)
    judge_big("%s, a lone @L1_REFRESH after a long run" % label, parts_of("@L1_REFRESH after a long run | High", mode))
    # Comment (decision): cli-redesign (PM-455): the limit is Claude Code's, not the mode's, so an ordinary run with a very long result (big.txt is about 32 KB by itself) is cut too, and what was cut comes with @MORE
    long = parts_of("@PROBE /big.txt | Lines | 1-400", mode)
    sizes = [(len(p), len(p.encode("utf-8"))) for p in long]
    check("%s, an ordinary run with a very long result: each output stays under 30,000 characters and bytes" % label, all(c <= LIMIT and b <= LIMIT for c, b in sizes), sizes)
    joined = "\n".join(long)
    check("%s, and what was cut comes with @MORE, to the last line" % label, all("line %05d" % i in joined for i in (0, 199, 399)), (sizes, joined[-300:]))
    # Comment: seen on the owner's machine (PM-462 a): a listener run (@WAIT_MSG inbox) between a refresh with text still waiting and the next ordinary run took the waiting text, which the chat never reads there
    first = chat(WS, "gamma", SID_C, "@L1_REFRESH before a listener | High", extra=mode)
    listener = chat(WS, "gamma", SID_C, "@WAIT_MSG inbox | 2", extra=mode)
    rest = parts_of("@LIST_DIR /", mode)
    after = flat("\n".join([first] + rest))
    check("%s, a listener between a refresh and the next run takes none of the waiting text" % label, not any(flat(n) in flat(listener) for n in notes), [l[:120] for l in listener.split("\n") if "BIGNOTE" in l][:3])
    check("%s, and the ordinary runs around it hold every opened note in full" % label, all(flat(n) in after for n in notes), [n[:14] for n in notes if flat(n) not in after])
    # Comment: seen on the owner's machine (PM-462 b): a refresh that also cuts results of its own came out at 30.9 KB with its OUTPUT CUT line counted
    judge_big("%s, a refresh that also cuts results of its own" % label, parts_of("@L1_REFRESH a summary replaced the turns | High\n@PROBE /big.txt | Lines | 1-400", mode))
print("test workspace: " + TMP)
print("refresh restore: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
