# /llm_harness/tests/probes/harness_speed_probe.py
"""Live probe, run by hand (not part of the suite): profiles one harness run on a project (the installed harness by default), its script piped in as a chat sends it, and prints where its time went, so a slow run (about 50 s per worker script on an SSHFS drive, 2026-12-13) can be traced to its cause.
Usage: python tests/probes/harness_speed_probe.py <workspace> [script, lines separated by ' ;; '] [agent name, e.g. antigravity] [harness path]"""
import io
import os
import pstats
import subprocess
import sys
import tempfile
import time

if __name__ == "__main__":
    ws = sys.argv[1]
    # Comment (constraint): the desk drops backslashes from a command's arguments, so lines are separated by ' ;; ' rather than an escaped newline
    script = (sys.argv[2] if len(sys.argv) > 2 else "@LIST_DIR /").replace(" ;; ", "\n")
    agent = sys.argv[3] if len(sys.argv) > 3 else ""
    path = sys.argv[4] if len(sys.argv) > 4 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
    env = dict(os.environ)
    if agent:
        env["LLM_HARNESS_AGENT"] = agent
    prof = os.path.join(tempfile.mkdtemp(prefix="speed-probe-"), "run.prof")
    t0 = time.time()
    p = subprocess.run([sys.executable, "-m", "cProfile", "-o", prof, path], input=("@WORKSPACE %s\n%s\n" % (ws, script)).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=env, cwd=ws, timeout=600)
    took = time.time() - t0
    out = p.stdout.decode("utf-8", "replace")
    print("run took %.1fs (exit %s); output %d characters; its RUN TIME line: %s" % (took, p.returncode, len(out), [l for l in out.splitlines() if "RUN TIME" in l][:1]))
    print("its first lines: %s" % out.splitlines()[:4])
    for key in ("cumulative", "tottime"):
        s = io.StringIO()
        pstats.Stats(prof, stream=s).sort_stats(key).print_stats(30)
        lines = [l for l in s.getvalue().splitlines() if l.strip() and "Ordered" not in l and "function calls" not in l and "List reduced" not in l]
        print("--- by %s ---" % key)
        for l in lines[:32]:
            print(l.replace("C:\\Users\\Vipxpert\\.llm_harness\\", "").replace("C:\\Users\\Vipxpert\\AppData\\Local\\Python\\pythoncore-3.14-64\\Lib\\", "")[:160])
