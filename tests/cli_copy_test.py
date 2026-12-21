# /llm_harness/tests/cli_copy_test.py
"""CLI-copy test for llm_harness: a user command at a real terminal (here --agent-allow list) is copied to the clipboard the same way as a script run, through the same capture; checked with a stand-in xclip and a pseudo-terminal, skipped on Windows."""
import os, sys, tempfile, time

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
os.environ.setdefault("LLM_HARNESS_HOME", tempfile.mkdtemp(prefix="harness-clicopy-home-"))


def typed_answer_check():
    """A question answered at the terminal is copied with its answer, so a pasted review shows what was chosen."""
    import importlib.util, io
    try:
        spec = importlib.util.spec_from_file_location("harness_under_test", HARNESS)
        h = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(h)
    except (ImportError, FileNotFoundError):
        print("SKIP cli copy typed-answer check (in-process; the Rust test suite_ports_sessions::cli_copy_suite has this check)")
        return True
    saved_out, saved_in = sys.stdout, sys.stdin
    tee = h.OutputTee(io.StringIO())
    sys.stdout, sys.stdin = tee, io.StringIO("c\n")
    try:
        ans = h.ask_line("choose: ")
    finally:
        sys.stdout, sys.stdin = saved_out, saved_in
    ok = ans == "c" and "choose: c\n" in tee.text()
    print("%s a typed answer is copied right after its question" % ("PASS" if ok else "FAIL"))
    if not ok:
        print("    copied: %r answer: %r" % (tee.text(), ans))
    return ok


def main():
    if not typed_answer_check():
        sys.exit(1)
    if os.name == "nt":
        print("SKIP the CLI copy check uses a stand-in xclip and a pseudo-terminal; on Windows try it by hand")
        sys.exit(0)
    import pty, select
    ws, fake = tempfile.mkdtemp(prefix="harness-clicopy-"), tempfile.mkdtemp(prefix="harness-clicopy-bin-")
    clip = os.path.join(fake, "clipboard.txt")
    with open(os.path.join(fake, "xclip"), "w") as f:
        f.write('#!/bin/sh\n/bin/cat > "$LLM_TEST_CLIP"\n')
    os.chmod(os.path.join(fake, "xclip"), 0o755)
    env = {k: v for k, v in os.environ.items() if k not in ("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST_SESSION", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID", "LLM_HARNESS_NO_COPY", "LLM_HARNESS_NO_PROMPT", "SSH_CONNECTION", "SSH_TTY", "TMUX")}
    env.update(PATH=fake, LLM_TEST_CLIP=clip, LLM_HARNESS_COPY="auto")
    pid, master = pty.fork()
    if pid == 0:
        os.execve(sys.executable, [sys.executable, HARNESS, "--workspace", ws, "--agent-allow", "list"], env)
    buf, deadline = b"", time.time() + 60
    while time.time() < deadline:
        ready, _, _ = select.select([master], [], [], 1)
        if not ready:
            continue
        try:
            chunk = os.read(master, 65536)
        except OSError:
            break
        if not chunk:
            break
        buf += chunk
    os.waitpid(pid, 0)
    out = buf.decode("utf-8", "replace")
    copied = open(clip, encoding="utf-8", errors="replace").read() if os.path.exists(clip) else ""
    ok = "[COPIED]" in out and copied.strip() and copied.strip().splitlines()[0] in out
    print("%s a user command's output is copied like a script run's" % ("PASS" if ok else "FAIL"))
    if not ok:
        print("    ..." + out[-900:] + "\n    clipboard: " + copied[:300])
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
