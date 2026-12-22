# /llm_harness/tests/concurrency_test.py
"""Concurrency test for llm_harness: many harness processes started at once must each get a unique script number."""
import json, os, re, subprocess, sys, tempfile
from harness_source import project_dir
MEMORY_DIR = project_dir()


def read_json(path):
    try:
        with open(path, encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return {}


def main():
    harness = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
    n = int(sys.argv[2]) if len(sys.argv) > 2 else 20
    ws = tempfile.mkdtemp(prefix="harness-conc-")
    for i in range(1, n + 1):
        with open(os.path.join(ws, "f%d.py" % i), "w") as f:
            f.write("v = 0\n")
    for name, rem in (("etl", 1), ("docs", 0)):
        subprocess.run([sys.executable, harness], input=("\n".join(["@SCRIPT [P: claim]", "@SESSION " + name, "@WORKSPACE " + ws, "@SCOPE bump | " + ", ".join("f%d.py" % i for i in range(1, n + 1) if i % 2 == rem), ""])).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    pause = "Start-Sleep -Milliseconds 300" if os.name == "nt" else "sleep 0.3"
    procs = []
    for i in range(1, n + 1):
        payload = "\n".join(["@SCRIPT [C: change f%d]" % i, "@SESSION %s" % ("etl" if i % 2 else "docs"), "@WORKSPACE " + ws,
                             "@FILE /f%d.py" % i, "@HUNK TOP | bump", "--- [OLD CODE] ---", "v = 0", "+++ [NEW CODE] +++",
                             "v = %d" % i, "=== [END HUNK] ===", "@RUN " + pause, ""])
        p = subprocess.Popen([sys.executable, harness], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        p.stdin.write(payload.encode("utf-8"))
        p.stdin.close()
        procs.append((i, p))
    numbers, problems = [], []
    for i, p in procs:
        out = p.stdout.read().decode("utf-8", "replace")
        p.wait()
        m = re.search(r"\[ASSIGNED\] C-(\d+)", out)
        if m:
            numbers.append(int(m.group(1)))
        else:
            problems.append("script %d got no number; last line: %s" % (i, (out.strip().splitlines() or ["(no output)"])[-1]))
    state_dir = os.path.join(ws, MEMORY_DIR)
    state, sessions = read_json(os.path.join(state_dir, "state.json")), read_json(os.path.join(state_dir, "sessions.json"))
    changed = 0
    for i in range(1, n + 1):
        with open(os.path.join(ws, "f%d.py" % i), encoding="utf-8") as f:
            changed += ("v = %d" % i) in f.read()
    checks = [("unique numbers 3..%d (after the two claims)" % (n + 2), sorted(numbers) == list(range(3, n + 3))),
              ("state ends at %d" % (n + 2), state.get("last_num") == n + 2),
              ("both sessions registered", sorted(sessions) == ["docs", "etl"]),
              ("all %d files changed" % n, changed == n)]
    for name, ok in checks:
        print("%s %s" % ("PASS" if ok else "FAIL", name))
    for pr in problems:
        print("  " + pr)
    print("test workspace: " + ws)
    sys.exit(0 if all(ok for _, ok in checks) else 1)


if __name__ == "__main__":
    main()
