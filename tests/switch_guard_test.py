# /llm_harness/tests/switch_guard_test.py
"""An @SCOPE with another aim, after a new message of the user, waits until a Todo note of this session written since says where the old work stands; the same aim, a first @SCOPE and a manual chat are never held."""
import json, os, re, shutil, subprocess, sys, tempfile, time

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else ""
if HARNESS.endswith(".py") or not HARNESS:
    # Comment: tools/rust_suite.sh hands each test a .py file that starts the engine; the prompt hook is the installed program's, named here
    HARNESS = os.environ.get("LLM_HARNESS_BIN", "")
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        print("    ..." + str(out)[-2500:].replace("\n", "\n    "))


def main():
    if not os.path.isfile(HARNESS) or not shutil.which("git"):
        print("SKIP switch guard needs the Rust program (LLM_HARNESS_BIN) and git")
        return 0
    base = os.path.realpath(tempfile.mkdtemp(prefix="harness-switch-"))
    ws = os.path.join(base, "proj")
    subprocess.run(["git", "init", "-q", "-b", "main", ws], check=True)
    for a in (["config", "user.name", "t"], ["config", "user.email", "t@example.com"], ["commit", "-q", "--allow-empty", "-m", "start"]):
        subprocess.run(["git", "-C", ws] + a, check=True)
    host = "chat-switch-1"
    env = {k: v for k, v in os.environ.items() if not k.startswith(("CLAUDE", "CODEX", "OPENCODE", "LLM_HARNESS_"))}
    env.update(HOME=base, LLM_HARNESS_HOME=os.path.join(base, "home"), LLM_HARNESS_SELF=os.path.join(ROOT, "harness.py"), LLM_HARNESS_PATH=os.path.join(ROOT, "harness.py"))
    by_hand = dict(env)
    chat = dict(env, LLM_HARNESS_HOST_SESSION=host, LLM_HARNESS_AGENT="claude-code")

    def run(session, lines, e=chat):
        text = "@SESSION %s | aim of %s\n@WORKSPACE %s\n%s\n" % (session, session, ws, "\n".join(lines))
        return subprocess.run([HARNESS, "--engine"], input=text, env=e, cwd=ws, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=120).stdout

    def user_says(words, n):
        transcript = os.path.join(base, host + ".jsonl")
        stamp = time.strftime("%Y-%m-%dT%H:%M:%S.000Z", time.gmtime())
        with open(transcript, "a") as f:
            f.write(json.dumps({"type": "user", "timestamp": stamp, "message": {"role": "user", "content": words}}) + "\n")
        turn = json.dumps({"session_id": host, "prompt_id": "p%d" % n, "hook_event_name": "UserPromptSubmit", "prompt": words, "cwd": ws, "transcript_path": transcript})
        subprocess.run([HARNESS, "--hook-turn", "claude-code"], input=turn, env=chat, cwd=ws, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=120)

    run("hand", ["@WORK_MODE solo"], by_hand)
    out = run("s", ["@ROLE developer", "@SCOPE parser work | a.py"])
    check("a first @SCOPE is never held", "scope set: parser work" in out, out)
    # Comment: the prompt hook notes a message's time in whole seconds, so the message comes a second after the claim
    time.sleep(1.2)
    user_says("also look at the docs please", 1)
    out = run("s", ["@SCOPE parser work | a.py, b.py"])
    check("the same aim after a message is never held", "scope set: parser work" in out and "SCOPE HELD" not in out, out)
    out = run("s", ["@SCOPE docs work | c.md"])
    check("another aim after a message is held", "[SCOPE HELD]" in out and "no Todo note" in out, out)
    held = [l for l in out.splitlines() if "SCOPE HELD" in l]
    check("with one line that says what is missing", len(held) == 1, out)
    out = run("s", ["@NOTE_ADD own | Todo: finish the parser || last result: 3 of 5 tests pass", "@SCOPE docs work | c.md"])
    check("a Todo note without the next step still holds it", "[SCOPE HELD]" in out and "next step" in out, out)
    nid = (re.findall(r"\bN\d{3}\b", out) or ["N001"])[0]
    out = run("s", ["@NOTE_EDIT %s Todo: finish the parser || last result: 3 of 5 tests pass; next step: the error path" % nid])
    out = run("s", ["@SCOPE docs work | c.md"])
    check("a Todo note written since with the last result and the next step lets it go on", "scope set: docs work" in out and "SCOPE HELD" not in out, out)
    check("at that moment the team check runs by itself", out.count("=== TEAM CHECK") == 1 and "Answer: solo" in out and "[NEEDS THE USER]" in out, out)
    out = run("s", ["@SCOPE docs work | c.md, d.md"])
    check("and shows its answer once", "TEAM CHECK" not in out and "NEEDS THE USER" not in out, out)
    time.sleep(1.2)
    user_says("now the tests", 2)
    out = run("s", ["@NOTE_EDIT %s Todo: the docs || last result: c.md drafted; next step: review" % nid, "@SCOPE tests work | t.py"])
    check("a note in the same script as the @SCOPE counts", "scope set: tests work" in out, out)
    time.sleep(1.2)
    user_says("add a new crate harness-watch for the file watcher; fix the footer's missing space; fix the scope refusal wording", 4)
    out = run("s", ["@NOTE_EDIT %s Todo: the tests || last result: t.py written; next step: run it" % nid, "@SCOPE watcher and fixes | rust/crates/harness-watch/src/lib.rs, rust/crates/harness-core/src/footer.rs, rust/crates/harness-core/src/scope.rs"])
    check("the team check sees a new crate beside two small fixes as separate parts", "Answer: team" in out and "3 separate parts" in out, out)
    out = run("s", ["@SCOPE_END"])
    out = run("s", ["@SCOPE quiet work | q.py"])
    time.sleep(1.2)
    # Comment: leader PM-561: the host wakes a chat with notices that reach the prompt hook like a message of the user
    user_says("<task-notification><task-id>b1</task-id><status>completed</status><summary>Background command finished</summary></task-notification>", 5)
    out = run("s", ["@SCOPE loud work | l.py"])
    check("a chat with only the host's notices since the claim is not held", "scope set: loud work" in out and "SCOPE HELD" not in out and "TEAM CHECK" not in out, out)
    out = run("s", ["@SCOPE_END"])
    time.sleep(1.2)
    user_says("then the build", 3)
    out = run("s", ["@SCOPE build work | b.sh"])
    check("after @SCOPE_END the next @SCOPE is a first one", "scope set: build work" in out, out)
    out = run("m", ["@ROLE developer", "@SCOPE one | m1.py"], by_hand)
    out = run("m", ["@SCOPE two | m2.py"], by_hand)
    check("a manual chat with no message record is never held", "scope set: two" in out, out)
    shutil.rmtree(base, ignore_errors=True)
    print("switch guard: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
