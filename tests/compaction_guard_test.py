# /llm_harness/tests/compaction_guard_test.py
"""After a host compaction the chat's next run gives the full rules and the to-do notes back by itself, also when the host hook runs in the main folder while the chat's session lives in a worktree."""
import json, os, shutil, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else ""
if HARNESS.endswith(".py") or not HARNESS:
    # Comment: tools/rust_suite.sh hands each test a .py file that starts the engine; the hook is the installed program's, named here
    HARNESS = os.environ.get("LLM_HARNESS_BIN", "")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok:
        print("    ..." + str(out)[-2500:].replace("\n", "\n    "))


def main():
    if not os.path.isfile(HARNESS) or not shutil.which("git"):
        print("SKIP compaction guard needs the Rust program (LLM_HARNESS_BIN) and git")
        return 0
    base = os.path.realpath(tempfile.mkdtemp(prefix="harness-compact-"))
    main_ws, wt = os.path.join(base, "proj"), os.path.join(base, "proj.wt")
    subprocess.run(["git", "init", "-q", "-b", "main", main_ws], check=True)
    for a in (["config", "user.name", "t"], ["config", "user.email", "t@example.com"], ["commit", "-q", "--allow-empty", "-m", "start"], ["worktree", "add", "-q", "-b", "wt", wt]):
        subprocess.run(["git", "-C", main_ws] + a, check=True)
    host = "chat-in-worktree-1"
    env = {k: v for k, v in os.environ.items() if not k.startswith(("CLAUDE", "CODEX", "OPENCODE", "LLM_HARNESS_"))}
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    # Comment: the rules file is read next to the harness the program is told of, so it points at this repository's
    env.update(HOME=base, LLM_HARNESS_HOME=os.path.join(base, "home"), LLM_HARNESS_SELF=os.path.join(root, "harness.py"), LLM_HARNESS_PATH=os.path.join(root, "harness.py"), LLM_HARNESS_HOST_SESSION=host, LLM_HARNESS_AGENT="claude-code")

    def run(*lines):
        text = "@SESSION w | work in the worktree\n@WORKSPACE %s\n%s\n" % (wt, "\n".join(lines))
        return subprocess.run([HARNESS, "--engine"], input=text, env=env, cwd=wt, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=120).stdout

    # Comment: a script run by hand (no host) sets the work mode, and makes the main folder a project the way the user's is
    by_hand = {k: v for k, v in env.items() if k not in ("LLM_HARNESS_HOST_SESSION", "LLM_HARNESS_AGENT")}
    for ws in (main_ws, wt):
        subprocess.run([HARNESS, "--engine"], input="@SESSION hand | set up\n@WORKSPACE %s\n@WORK_MODE solo\n" % ws, env=by_hand, cwd=ws, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=120)
    run("@LIST_DIR /")
    run("@NOTE_ADD own | Todo: finish the parser || last result: 3 of 5 tests pass; next step: the error path")
    out = run("@LIST_DIR /")
    check("before the compaction a run holds the unchanged rules back", "[L1-Scope]" not in out and "finish the parser" not in out, out)
    payload = json.dumps({"session_id": host, "source": "compact", "cwd": main_ws})
    hook = subprocess.run([HARNESS, "--hook-compact", "claude-code"], input=payload, env=env, cwd=main_ws, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=120)
    check("the hook in the main folder records the compaction", "additionalContext" in hook.stdout and "could not be recorded" not in hook.stderr, "exit %s\n%s\n%s" % (hook.returncode, hook.stdout, hook.stderr))
    out = run("@LIST_DIR /")
    check("the worktree chat's next run says the host compacted it", "COMPACTION DETECTED" in out, out)
    check("and prints the full rules again", "full L1 printed (reason: host --compacted" in out and "[L1-Scope]" in out, out)
    check("and gives the to-do note back", "finish the parser" in out, out)
    out = run("@LIST_DIR /")
    check("the run after it is a compact one again", "COMPACTION DETECTED" not in out, out)

    # Comment: what happened on 2026-12-29 (S-10883, S-10925): the host compacted the chat and no hook marked anything; the prompt hook had noted the chat's transcript
    transcript = os.path.join(base, host + ".jsonl")
    with open(transcript, "w") as f:
        f.write(json.dumps({"type": "user", "timestamp": "2026-12-29T02:30:00Z", "message": {"role": "user", "content": "go on"}}) + "\n")
    turn = json.dumps({"session_id": host, "prompt_id": "p1", "hook_event_name": "UserPromptSubmit", "prompt": "go on", "cwd": wt, "transcript_path": transcript})
    subprocess.run([HARNESS, "--hook-turn", "claude-code"], input=turn, env=env, cwd=wt, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=120)
    run("@LIST_DIR /")
    out = run("@LIST_DIR /")
    check("with no compaction in the transcript the run stays compact", "[L1-Scope]" not in out and "finish the parser" not in out, out)
    with open(transcript, "a") as f:
        f.write(json.dumps({"type": "user", "isCompactSummary": True, "message": {"role": "user", "content": "This session is being continued from a previous conversation."}}) + "\n")
    out = run("@LIST_DIR /")
    check("a compaction no hook recorded is seen in the transcript", "COMPACTION DETECTED" in out and "transcript" in out, out)
    check("and that run gives the full rules and the to-do note back", "[L1-Scope]" in out and "finish the parser" in out, out)
    out = run("@LIST_DIR /")
    check("the same summary line is not counted twice", "COMPACTION DETECTED" not in out, out)
    shutil.rmtree(base, ignore_errors=True)
    print("compaction guard: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
