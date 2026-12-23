# /llm_harness/tests/tty_answer.py
"""Runs the harness the way a user at a terminal does, so a suite checks a question the harness asks (a loan, a takeover, an undo) from outside: the script goes in on stdin, the output and the question come out on a pseudo-terminal, and each answer is typed only once its question shows. POSIX only."""
import collections
import os
import re
import subprocess
import time

# Comment (decision): TTY_ANSWER_OFF=1 takes the path a system without a pseudo-terminal takes (Windows), so the Linux sandbox can prove the checks that still run there
AVAILABLE = os.name != "nt" and not os.environ.get("TTY_ANSWER_OFF")
ANSI = re.compile(r"\x1b\[[0-9;?]*[A-Za-z]")
SKIPPED = []
Answered = collections.namedtuple("Answered", "out done typed")
# Comment (constraint): the harness asks nobody when one of these is set (agent mode, or prompts off), so a test that kept one would see every question go unasked
QUIET = ("LLM_HARNESS_NO_PROMPT", "LLM_HARNESS_AGENT", "CLAUDE_CODE_SESSION_ID", "OPENCODE_SESSION_ID", "CODEX_THREAD_ID", "LLM_HARNESS_DESK_APPROVED")


# Comment (constraint): a session's first run at a terminal asks for the chat's URL before anything else (n skips it), and every run at a terminal ends offering to copy its output (x skips it); questions that may come on any run are answered without counting toward the ones a check expects
STANDING = (("needs its URL", "n"), ("to copy this output to the clipboard", "x"))


def terminal_env(base):
    return {k: v for k, v in base.items() if k not in QUIET}


def run_answering(cmd, data, answers, env, timeout=180, standing=STANDING):
    """Run cmd with data on stdin at a pseudo-terminal; answers is a list of (text the question shows, reply typed then). Returns (exit code, output with \\r and colours removed, how many answers were typed)."""
    import fcntl
    import pty
    import select
    import termios
    master, slave = pty.openpty()

    def own_terminal():
        # Comment (constraint): the harness reads its answer from /dev/tty, which opens only in a process whose controlling terminal is this pty; start_new_session makes the new session, and this claims the pty for it
        fcntl.ioctl(slave, termios.TIOCSCTTY, 0)

    p = subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=slave, stderr=slave, env=terminal_env(env), start_new_session=True, preexec_fn=own_terminal, pass_fds=(slave,))
    os.close(slave)
    p.stdin.write(data)
    p.stdin.close()
    text, seen, given, end = "", 0, 0, time.time() + timeout
    pending = list(answers)
    while time.time() < end:
        ready = select.select([master], [], [], 0.1)[0]
        if ready:
            try:
                chunk = os.read(master, 65536)
            except OSError:
                break
            if not chunk:
                break
            text += ANSI.sub("", chunk.decode("utf-8", "replace")).replace("\r", "")
            continue
        hit = next((reply for ask, reply in standing if ask in text[seen:]), None)
        if hit is not None:
            seen = len(text)
            os.write(master, hit.encode("utf-8") + b"\r")
        elif pending and pending[0][0] in text[seen:]:
            # Comment (order): the harness empties the terminal's input just before it prints its question, so a reply typed before the question shows is thrown away
            seen = len(text)
            os.write(master, pending.pop(0)[1].encode("utf-8") + b"\r")
            given += 1
        elif p.poll() is not None:
            break
    if p.poll() is None:
        p.kill()
    p.wait()
    os.close(master)
    return p.returncode, text, given


def agreed(cmd, data, env, timeout=180):
    """Run as the desk runs a script the user approved with y: output piped, every yes/no question agreed without being shown (a free-text one, such as the chat URL, gets no answer). Returns (exit code, output)."""
    p = subprocess.run(cmd, input=data, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=timeout, env=dict(terminal_env(env), LLM_HARNESS_DESK_APPROVED="1"))
    return p.returncode, p.stdout.decode("utf-8", "replace").replace("\r", "")


def at_terminal(cmd, data, answers, env, timeout=180):
    """Answer the run's questions as typed at a terminal where one can be had. Elsewhere the run gives the same result without the typing: agreeing answers come from the desk's approval, and a run whose answers decline is not run at all, since declining changes nothing. typed says which happened; done is True only when the run ended by itself with exit 0 and, when typed, every expected question showed and was answered."""
    if AVAILABLE:
        rc, out, given = run_answering(cmd, data, answers, env, timeout)
        # Comment (invariant): a run killed at the time limit, or a question that never showed, must fail the check it feeds; the state it leaves could otherwise match by chance
        return Answered(out, rc == 0 and given == len(answers), True)
    if all(reply.strip().lower() in ("", "y") for _, reply in answers):
        rc, out = agreed(cmd, data, env, timeout)
        return Answered(out, rc == 0, False)
    return Answered("", True, False)


def typed(answered, name):
    """True when a check that rests on the typed answer can be judged; otherwise prints a visible SKIP with the reason, keeps the name in SKIPPED, and returns False."""
    if answered.typed:
        return True
    print("SKIP %s: it rests on an answer typed at the terminal, which needs a POSIX pseudo-terminal (the run itself still went ahead, approved as from the desk)" % name)
    SKIPPED.append(name)
    return False


def plain(text):
    """Screen text as a person reads it: colours and cursor moves gone, each carriage return a line break."""
    return ANSI.sub("", text).replace("\r", "\n")


def no_terminal(name, why="its run is answered at a terminal with typed text, which the desk's approval does not stand in for"):
    """Prints a visible SKIP for a check that needs a terminal and has no stand-in elsewhere, with the reason, and keeps the name in SKIPPED."""
    print("SKIP %s: %s; that needs a POSIX pseudo-terminal" % (name, why))
    SKIPPED.append(name)


def no_screen(name):
    """Prints a visible SKIP for a check that reads or types into a key-driven view (such as the desk tab), which needs a POSIX pseudo-terminal, and keeps the name in SKIPPED."""
    print("SKIP %s: it reads a key-driven view at a terminal, which needs a POSIX pseudo-terminal" % name)
    SKIPPED.append(name)


class Screen:
    """A program held open at a pseudo-terminal and used as a person uses it: its screen read as it draws, keys typed one at a time (a key-driven view such as the desk tab). POSIX only."""

    def __init__(self, cmd, env, cols=140, rows=50):
        import fcntl
        import pty
        import struct
        import termios
        self.master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))

        def own_terminal():
            fcntl.ioctl(0, termios.TIOCSCTTY, 0)

        self.proc = subprocess.Popen(cmd, stdin=slave, stdout=slave, stderr=slave, env=dict(terminal_env(env), TERM="xterm-256color"), start_new_session=True, preexec_fn=own_terminal)
        os.close(slave)
        self.raw, self.mark = "", 0

    def pump(self, seconds):
        import select
        end = time.time() + seconds
        while time.time() < end:
            if select.select([self.master], [], [], 0.05)[0]:
                try:
                    chunk = os.read(self.master, 65536)
                except OSError:
                    return
                if not chunk:
                    return
                self.raw += chunk.decode("utf-8", "replace")

    def since(self):
        """What the program drew since the last key, with its colours."""
        return self.raw[self.mark:]

    def wait_for(self, text, timeout=15):
        """Read until text (or any of a tuple of texts) shows in what was drawn since the last key; the text that showed, or '' when none did."""
        texts = (text,) if isinstance(text, str) else tuple(text)
        end = time.time() + timeout
        while True:
            drawn = plain(self.since())
            hit = next((t for t in texts if t in drawn), "")
            if hit or time.time() >= end:
                return hit
            if self.proc.poll() is not None:
                self.pump(0.3)
                drawn = plain(self.since())
                return next((t for t in texts if t in drawn), "")
            self.pump(0.1)

    def press(self, keys):
        self.mark = len(self.raw)
        os.write(self.master, keys.encode("utf-8"))

    def close(self):
        if self.proc.poll() is None:
            try:
                self.press("q")
                self.proc.wait(5)
            except (OSError, subprocess.TimeoutExpired):
                self.proc.kill()
                self.proc.wait()
        os.close(self.master)
        return self.proc.returncode
