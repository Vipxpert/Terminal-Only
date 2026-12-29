# /llm_harness/tools/run_trace.py
"""Times one real harness run in a project folder: when each output line came and what every git command cost. The run lists the folder and echoes a word; it leaves only its own record under the session speed_probe.

python tools/run_trace.py <project folder> [harness program] [--twice]
"""
import datetime, functools, json, os, subprocess, sys, tempfile, threading, time

LIMIT = 55
print = functools.partial(print, flush=True)


def stop(p):
    if os.name == "nt":
        subprocess.run(["taskkill", "/T", "/F", "/PID", str(p.pid)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    else:
        p.kill()


def main():
    ws = sys.argv[1]
    if not os.path.isdir(ws):
        sys.exit("%s cannot be reached: its drive is not connected, or the computer behind it is off. Nothing was measured." % ws)
    prog = sys.argv[2] if len(sys.argv) > 2 else os.path.join(os.path.expanduser("~"), ".llm_harness", "bin", "llm_harness" + (".exe" if os.name == "nt" else ""))
    trace = os.path.join(tempfile.mkdtemp(prefix="run-trace-"), "git.json")
    env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_", "CLAUDE", "CODEX", "GIT_")) or k in ("LLM_HARNESS_HOME",)}
    env.update(GIT_TRACE2_EVENT=trace, LLM_HARNESS_NO_PROMPT="1")
    text = "@SESSION speed_probe | time a run\n@WORKSPACE %s\n@LIST_DIR /\n@RUN --timeout 20 echo traced %d\n" % (ws, time.time())
    print("one harness run in %s, stopped after %d s at the latest; waits over 0.3 s (at, how long, the line that ended the wait):" % (ws, LIMIT))
    t0 = time.time()
    p = subprocess.Popen([prog, "--engine"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=env, cwd=ws)
    p.stdin.write(text.encode())
    p.stdin.close()
    last = [t0]

    def read():
        for raw in p.stdout:
            now, line = time.time(), raw.decode("utf-8", "replace").rstrip()
            if now - last[0] > 0.3:
                print("  %6.1f  +%5.1f s  %s" % (last[0] - t0, now - last[0], line[:110]))
            last[0] = now

    # Comment (constraint): the output is read beside the wait, since a background program the run leaves behind can hold it open for ever
    reader = threading.Thread(target=read, daemon=True)
    reader.start()
    how = "(the program ended)"
    try:
        p.wait(LIMIT)
    except subprocess.TimeoutExpired:
        how = "(STOPPED at the limit)"
        stop(p)
        p.poll()
    end = time.time()
    print("  %6.1f  +%5.1f s  %s" % (last[0] - t0, end - last[0], how))
    reader.join(3)
    if reader.is_alive():
        print("  OUTPUT STILL OPEN 3 s after the end: a program the run started in the background holds it")
    log = os.path.join(env.get("LLM_HARNESS_HOME") or os.path.join(os.path.expanduser("~"), ".llm_harness"), "lock_times.log")
    if os.path.exists(log):
        with open(log, encoding="utf-8", errors="replace") as f:
            print("slow locks this computer noted last:\n  " + "  ".join(f.readlines()[-15:]))
    calls, args, began = [], {}, {}
    if os.path.exists(trace):
        with open(trace, encoding="utf-8", errors="replace") as f:
            for l in f:
                try:
                    e = json.loads(l)
                except ValueError:
                    continue
                if "/" in e["sid"]:
                    continue
                if e["event"] == "start":
                    args[e["sid"]] = " ".join(e["argv"][1:])
                    began[e["sid"]] = datetime.datetime.fromisoformat(e["time"].replace("Z", "+00:00")).timestamp() - t0
                elif e["event"] == "atexit":
                    calls.append((e["t_abs"], args.pop(e["sid"], "?"), began.get(e["sid"], 0)))
    print("whole run: %.1f s, exit %s; %d git commands took %.1f s inside git" % (end - t0, p.returncode, len(calls), sum(c[0] for c in calls)))
    for s, a in args.items():
        print("  NOT FINISHED, began at %.1f: git %s" % (began[s], a[:120]))
    print("git commands in order (began at, took); the time between them is the harness's own:")
    for took, a, at in sorted(calls, key=lambda c: c[2]):
        print("  %6.1f  %6.2f s  git %s" % (at, took, a[:120]))


if __name__ == "__main__":
    # Comment: the first run after an install builds the index of unchanged files, so only the second shows the usual speed
    runs = 2 if "--twice" in sys.argv else 1
    sys.argv = [a for a in sys.argv if a != "--twice"]
    for n in range(runs):
        if runs > 1:
            print("\n##### RUN %d of %d #####" % (n + 1, runs))
        main()
