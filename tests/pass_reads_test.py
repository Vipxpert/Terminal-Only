# /llm_harness/tests/pass_reads_test.py
"""@PREFETCH to a session that already runs: the reads travel with a message, run once in the receiver's script that acknowledges or answers it, move no claim, name who holds each file, and leave out what the receiver still has."""
import json, os, subprocess, sys, tempfile
from harness_source import project_dir
MEMORY_DIR = project_dir()

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
RESULTS = []
COUNT = [0]
CLEAN = {k: v for k, v in os.environ.items() if not k.startswith(("CLAUDE", "LLM_HARNESS_SWARM", "LLM_HARNESS_SESSION"))}


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-2500:].replace("\n", "\n    "))


def run(ws, session, *lines, host=""):
    COUNT[0] += 1
    text = "\n".join(["@SCRIPT [C: pass %d]" % COUNT[0], "@WORKSPACE " + ws, "@SESSION %s | %s work" % (session, session)] + list(lines)) + "\n"
    env = dict(CLEAN, CLAUDE_CODE_SESSION_ID=host, LLM_SKIP_DOCKER="1") if host else CLEAN
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), env=env, cwd=ws, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
    return p.stdout.decode("utf-8", "replace").replace("\r", "").split("=== L1 CONTRACT")[0]


def passed(out):
    return out.split("=== PASSED READS", 1)[1].split("=== THIS SESSION")[0] if "=== PASSED READS" in out else ""


def last_id(out):
    return out.split(" read(s) go with [", 1)[1].split("]")[0] if " read(s) go with [" in out else "M-000"


def write(ws, name, text):
    with open(os.path.join(ws, name), "w", newline="\n") as f:
        f.write(text)


def store(ws, name):
    for base in (os.path.join(ws, MEMORY_DIR), os.path.join(ws, ".git", "terminal-only")):
        for root, _, files in os.walk(base):
            if name in files:
                return os.path.join(root, name)
    return ""


def one_folder():
    ws = tempfile.mkdtemp(prefix="harness-pass-")
    os.makedirs(os.path.join(ws, MEMORY_DIR))
    write(ws, "hello.txt", "one\nMARKER-42\nthree\nfour\n")
    write(ws, "other.txt", "OTHER-7\n")
    write(ws, "big.txt", "".join("big line %04d %s\n" % (i, "x" * 60) for i in range(300)))
    for s in ("lead", "kid", "holder"):
        run(ws, s, "@LIST_DIR /")
    run(ws, "holder", "@SCOPE hold it | other.txt")

    out = run(ws, "lead", "@PREFETCH kid | the marker you asked about", "@PROBE /hello.txt | Lines | 1-3", "@PROBE /other.txt | Lines | all", "@END_PREFETCH")
    mid = last_id(out)
    check("reads sent alone go with a message and print nothing for the sender", "[PREFETCH] kid: 2 read(s) go with [M-" in out and "\nMARKER-42" not in out, out)
    out = run(ws, "kid", "@LIST_DIR /")
    check("the receiver is told, and nothing runs in the middle of its step", mid in out and "2 read(s) come with it" in out and "the marker you asked about" in out and not passed(out), out)
    out = run(ws, "kid", "@MSG_ACK " + mid)
    got = passed(out)
    check("acknowledging the message runs them, with who sent them and why", "chosen by session lead with [%s]" % mid in got and "the marker you asked about" in got and "MARKER-42" in got and "OTHER-7" in got, out)
    check("a file another session holds is named with its holder", "[HELD] /other.txt: session holder holds it" in got and "/hello.txt: session" not in got, got)
    reg = json.load(open(store(ws, "sessions.json")))
    check("no claim moves with them", reg["holder"]["scope"]["paths"] == ["other.txt"] and not (reg["kid"].get("scope") or {}).get("paths"), reg)
    check("they run once", not passed(run(ws, "kid", "@MSG_ACK " + mid)))

    out = run(ws, "lead", "@MESSAGE kid | look at the marker again | wait none", "@PREFETCH", "@PROBE /hello.txt | Lines | 2-3", "@PROBE /hello.txt | Lines | 2-4", "@END_PREFETCH")
    mid = last_id(out)
    check("a block without a name goes with the script's one message", "[PREFETCH] kid: 2 read(s)" in out and out.count("[SENT]") == 1, out)
    got = passed(run(ws, "kid", "@MESSAGE lead | re %s looking | wait none" % mid))
    check("an answer takes them up too, and lines it still has become one line", got.count("[ALREADY READ]") == 1 and "/hello.txt lines 2-3" in got, got)
    check("a range with a line it never saw prints whole", "four" in got, got)

    def again(line="@PROBE /hello.txt | Lines | 2-3", ack=""):
        m = last_id(run(ws, "lead", "@PREFETCH kid | round %d" % COUNT[0], line, "@END_PREFETCH"))
        return passed(run(ws, "kid", "@MSG_ACK " + m + ack))

    write(ws, "hello.txt", "one\nMARKER-43\nthree\nfour\n")
    check("a file that changed since is printed again", "MARKER-43" in again())
    check("and is one line after that", "[ALREADY READ]" in again())
    subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--compacted", "kid"], env=CLEAN, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=60)
    got = again()
    check("reads from before a compaction do not count", "MARKER-43" in got and "[ALREADY READ]" not in got, got)
    m = last_id(run(ws, "lead", "@PREFETCH kid | after a refresh", "@PROBE /hello.txt | Lines | 2-3", "@END_PREFETCH"))
    got = passed(run(ws, "kid", "@L1_REFRESH summary seen | High", "@MSG_ACK " + m))
    check("nor do those from before the chat reports one", "MARKER-43" in got and "[ALREADY READ]" not in got, got)
    check("a rejected message runs nothing", not again(ack=" | rejected | not now"))

    m = last_id(run(ws, "lead", "@PREFETCH kid | the big one", "@PROBE /big.txt | Lines | all", "@END_PREFETCH"))
    out = run(ws, "kid", "@MSG_ACK " + m)
    got = passed(out)
    check("a long read stops at about 10 KB", "[PASSED READS CUT]" in got and "big line 0000" in got and "big line 0299" not in got and len(got) < 11500, len(got))
    check("the rest comes with @MORE", "big line 0299" in run(ws, "kid", "@MORE"))

    run(ws, "holder", "@SCOPE hold more | other.txt, hello.txt")
    out = run(ws, "holder", "@DELEGATE kid | hello.txt | fix the marker", "@PREFETCH kid", "@PROBE /hello.txt | Lines | 1-1", "@END_PREFETCH")
    check("reads go along with delegated files", "[DELEGATED]" in out and "for the files I handed you: fix the marker" in out and "[PREFETCH] kid: 1 read(s)" in out, out)

    m = last_id(run(ws, "lead", "@PREFETCH kid | tampered", "@FIND hello.txt", "@END_PREFETCH"))
    path = store(ws, "messages.json")
    data = json.load(open(path))
    for x in data["msgs"]:
        if x["id"] == m:
            x["reads"]["kid"] = ["@RUN echo no > bad.txt", "@DELETE_FILE /other.txt", "@FIND hello.txt"]
    json.dump(data, open(path, "w"))
    got = passed(run(ws, "kid", "@MSG_ACK " + m))
    check("a line slipped into the mailbox that changes something never runs", "hello.txt" in got and "1 chosen by" in got and not os.path.exists(os.path.join(ws, "bad.txt")) and os.path.exists(os.path.join(ws, "other.txt")), got)
    out = run(ws, "lead", "@PREFETCH nobody", "@LIST_DIR /", "@END_PREFETCH")
    check("a session that does not exist is said, not lost quietly", "[PREFETCH IGNORED] nobody" in out, out)


def two_folders():
    """The holder works in its own worktree: the receiver sees its own copy, so it is told what that copy lacks."""
    base = os.path.realpath(tempfile.mkdtemp(prefix="harness-pass-git-"))
    proj, wt = os.path.join(base, "proj"), os.path.join(base, "side")
    os.makedirs(os.path.join(proj, MEMORY_DIR))
    write(proj, "a.txt", "OLD-COPY\n")
    write(proj, "b.txt", "SAME\n")

    def git(cwd, *a):
        subprocess.run(["git"] + list(a), cwd=cwd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True)
    for c in (["init", "-q", "-b", "main"], ["config", "user.name", "t"], ["config", "user.email", "t@t"], ["config", "commit.gpgsign", "false"], ["add", "-A"], ["commit", "-q", "-m", "start"], ["worktree", "add", "-q", "-b", "side", wt]):
        git(proj, *c)
    for s in ("lead", "kid"):
        run(proj, s, "@LIST_DIR /")
    run(wt, "w1", "@SCOPE side work | a.txt, b.txt")
    write(wt, "a.txt", "NEW-1\n")
    git(wt, "commit", "-qam", "side change")
    write(wt, "a.txt", "NEW-2\n")
    m = last_id(run(proj, "lead", "@PREFETCH kid | both files", "@PROBE /a.txt | Lines | all", "@PROBE /b.txt | Lines | all", "@GIT_STATUS", "@END_PREFETCH"))
    out = run(proj, "kid", "@MSG_ACK " + m)
    got = passed(out)
    line = next((l for l in got.split("\n") if "/a.txt: session" in l), "")
    check("a holder in another folder is named with its branch and what the shown copy lacks", "[HELD, OLDER COPY]" in line and "w1 holds it on branch side" in line and "uncommitted changes and 1 unmerged commit(s)" in line and "OLD-COPY" in got and "NEW-" not in got, got)
    check("a held file with no such change carries no warning", "[HELD] /b.txt: session w1" in got and "no change this folder lacks" in got, got)
    check("@GIT_STATUS joins the receiver's script", "=== GIT STATUS" in out, out)

    # Two auto-shell chats; the second moved into the worktree, so its messages cross folders
    one, two = "11111111-2222-3333-4444-555555555555", "99999999-2222-3333-4444-555555555555"
    run(proj, "auto1", "@LIST_DIR /", host=one)
    run(proj, "auto2", "@LIST_DIR /", host=two)
    out = run(proj, "auto1", "@PREFETCH auto2 | sent before it moved", "@PROBE /b.txt | Lines | all", "@END_PREFETCH", host=one)
    check("an auto-shell chat passes reads to another without the user", "[PREFETCH] auto2: 1 read(s) go with [M-" in out and "[REFUSED]" not in out, out)
    out = run(wt, "auto2", "@LIST_DIR /", host=two)
    mid = next((w.strip("[]") for w in out.split() if w.startswith("[PM-")), "PM-000")
    check("reads move along when the receiver's mail moves to its new folder", "1 read(s) come with it" in out and mid != "PM-000", out)
    got = passed(run(wt, "auto2", "@MSG_ACK " + mid, host=two))
    check("and run there", "sent before it moved" in got and "SAME" in got, got)
    out = run(proj, "auto1", "@PREFETCH auto2 | sent after it moved", "@PROBE /a.txt | Lines | all", "@END_PREFETCH", host=one)
    mid = last_id(out)
    got = passed(run(wt, "auto2", "@MESSAGE auto1 | re %s thanks | wait none" % mid, host=two))
    check("a message sent across folders carries them, and they read the receiver's folder", mid.startswith("PM-") and "NEW-2" in got and "OLD-COPY" not in got, out + got)


if __name__ == "__main__":
    one_folder()
    two_folders()
    print("pass_reads: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)
