#!/usr/bin/env python3
# /llm_harness/tests/rust_menu_keys_test.py
"""Rust menu at a real terminal: arrow keys move the pointer and the description, Enter opens an action (a native one and one of the engine, which reads the keyboard itself), Esc goes back and q quits with the terminal as it was."""
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time

from rust_cli_smoke_test import find_bin


def main():
    bin_path = find_bin()
    if os.name == "nt" or not bin_path:
        print("SKIP needs a posix terminal and a built rust binary")
        return 0
    import pty
    import select
    import termios
    ws = tempfile.mkdtemp()
    home = tempfile.mkdtemp()
    subprocess.run(["git", "init", "-q", ws], check=True)
    master, slave = pty.openpty()
    before = termios.tcgetattr(slave)
    env = dict(os.environ, LLM_HARNESS_HOME=home, TERM="xterm", COLUMNS="80", LINES="24")
    p = subprocess.Popen([bin_path, "--menu", "--workspace", ws], stdin=slave, stdout=slave, stderr=slave, env=env, start_new_session=True)
    results = []

    def press(keys, want):
        """Send keys, then read until want shows, for up to 10 seconds."""
        os.write(master, keys)
        text, end = "", time.time() + 10
        while time.time() < end:
            if select.select([master], [], [], 0.1)[0]:
                text += re.sub(r"\x1b\[[0-9;?]*[A-Za-z]", "", os.read(master, 65536).decode("utf-8", "replace"))
                if want in text:
                    break
        results.append(want in text)
        print("%s after %r: %s" % ("PASS" if want in text else "FAIL", keys, want if want in text else "no %r in %s" % (want, text[-900:])))

    try:
        press(b"", "> Waiting for you")
        press(b"\x1b[B", "See what each chat is doing")
        press(b"\x1b[B\x1b[B\x1b[B", "> Project info")
        press(b"\r", "The goal, branch, uncommitted files")
        press(b"\r", "=== Status ===")
        press(b"\n", "> Status")
        press(b"\x1b", "> Project info")
        press(b"s", "> Settings")
        press(b"\r", "> Trust a chat")
        press(b"p", "> Programs chats may run")
        press(b"\r", "> See the list")
        press(b"\r", "press Enter to go back")
        press(b"\n", "> Programs chats may run")
        press(b"\x1b", "> Settings")
        press(b"c", "> Chats and sessions")
        press(b"\ru\r", "no session is in the middle of something")
        press(b"\n", "> Unfinished work")
        os.write(master, b"q")
        try:
            code = p.wait(10)
        except subprocess.TimeoutExpired:
            code = None
        same = termios.tcgetattr(slave) == before
        results += [code == 0, same]
        print("%s quit: exit %s, terminal restored: %s" % ("PASS" if code == 0 and same else "FAIL", code, same))
    finally:
        if p.poll() is None:
            p.kill()
        shutil.rmtree(ws, ignore_errors=True)
        shutil.rmtree(home, ignore_errors=True)
    print("rust menu keys: %d/%d checks passed" % (sum(results), len(results)))
    return 0 if all(results) else 1


if __name__ == "__main__":
    sys.exit(main())
