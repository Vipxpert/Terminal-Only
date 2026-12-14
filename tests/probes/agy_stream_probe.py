# /llm_harness/tests/probes/agy_stream_probe.py
"""Live probe, run by hand on a machine with Antigravity's CLI (not part of the suite): starts one persistent agy process in stream-json mode, sends two turns that each run a shell command, and prints every event with its time, so the event names, the message format agy accepts, and whether agy survives a foreground command can be read off.
Usage: python tests/probes/agy_stream_probe.py [path to agy] [extra agy args...]"""
import json
import os
import queue
import subprocess
import sys
import tempfile
import threading
import time

AGY = sys.argv[1] if len(sys.argv) > 1 else os.path.expandvars(r"%LOCALAPPDATA%\agy\bin\agy.exe")
EXTRA = sys.argv[2:]
TURNS = [
    "Run this shell command in the foreground and wait for it to finish (it takes about 8 seconds): python -c \"import time; time.sleep(8); print(6*7)\" . Then reply with only its output.",
    "Now run this shell command: python -c \"print('second turn')\" . Reply with only its output.",
]
T0 = time.time()


def say(tag, text):
    print("%6.1fs %s %s" % (time.time() - T0, tag, text[:400]), flush=True)


def pump(stream, q, tag):
    for raw in iter(stream.readline, b""):
        q.put((tag, raw.decode("utf-8", "replace").rstrip()))
    q.put((tag, None))


def attempt(args):
    wd = tempfile.mkdtemp(prefix="agy-probe-")
    say("START", " ".join(args) + "  (cwd " + wd + ")")
    p = subprocess.Popen(args, cwd=wd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                         creationflags=0x08000000 if os.name == "nt" else 0)
    q = queue.Queue()
    for s, tag in ((p.stdout, "OUT"), (p.stderr, "ERR")):
        threading.Thread(target=pump, args=(s, q, tag), daemon=True).start()
    sent, results, closed, eof = 0, 0, False, 0

    def send(text):
        line = json.dumps({"event": "user", "message": {"content": text}}) + "\n"
        say("SEND", line.strip())
        p.stdin.write(line.encode("utf-8"))
        p.stdin.flush()
    send(TURNS[0])
    sent = 1
    deadline = time.time() + 300
    while time.time() < deadline and eof < 2:
        try:
            tag, line = q.get(timeout=5)
        except queue.Empty:
            if p.poll() is not None:
                say("EXIT", "agy ended with code %s while waiting" % p.returncode)
                break
            continue
        if line is None:
            eof += 1
            continue
        say(tag, line)
        if tag == "OUT" and '"result"' in line:
            results += 1
            if sent < len(TURNS):
                send(TURNS[sent])
                sent += 1
            elif not closed:
                say("CLOSE", "stdin closed after the last result")
                p.stdin.close()
                closed = True
    try:
        rc = p.wait(timeout=30)
    except subprocess.TimeoutExpired:
        p.kill()
        rc = "killed after 30s"
    say("DONE", "turns sent %d, results seen %d, exit %s" % (sent, results, rc))
    return results


if __name__ == "__main__":
    # Comment (decision): agy 1.5.30 --help says --input-format stream-json is a print-mode option that requires --output-format stream-json; whether print mode also wants -p with no prompt is not documented there, so both forms are tried
    base = ["--input-format", "stream-json", "--output-format", "stream-json"] + EXTRA
    if not attempt([AGY] + base):
        attempt([AGY, "-p", ""] + base)
