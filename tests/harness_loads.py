# /llm_harness/tests/harness_loads.py
"""Which suites load harness.py while they test another program (cli-redesign, PM-228, 2026-12-23). A suite run against the Rust engine that imports harness.py in-process passes on harness.py's code, so its pass proves nothing about the engine; a text search for 'import harness' cannot tell, since most such lines are guarded or fail. This runs each suite against the given program with a sitecustomize on PYTHONPATH that, at each Python process's exit (the suite's and every child's), logs the harness.py files it holds.

usage: python3 tests/harness_loads.py <program> [name words ...] [-j N] [--timeout S]
Prints each suite that held the repository's harness.py (a false engine pass), then the suites that held another copy (an installer or launcher suite that starts an installed copy by design), then the ones that ran out of time. Exits 1 when any suite held the repository's harness.py."""
import os
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor

TESTS = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(TESTS)
SITE = '''import atexit, os, sys
def _sweep():
    hits = sorted({getattr(m, "__file__", "") or "" for m in list(sys.modules.values()) if os.path.basename(getattr(m, "__file__", "") or "") == "harness.py"})
    if hits:
        with open(os.environ["HDET_LOG"], "a") as f:
            f.write("%s\\t%s\\t%s\\n" % (os.environ.get("HDET_SUITE", "?"), " ".join(sys.argv[:2])[-120:], "|".join(os.path.realpath(h) for h in hits)))
atexit.register(_sweep)
'''


def main(argv):
    jobs, limit, words, args = 8, 150, [], list(argv)
    while args:
        a = args.pop(0)
        if a == "-j":
            jobs = int(args.pop(0))
        elif a == "--timeout":
            limit = int(args.pop(0))
        else:
            words.append(a)
    if not words:
        print(__doc__)
        return 2
    program, words = os.path.abspath(words[0]), words[1:]
    names = sorted(f[:-len("_test.py")] for f in os.listdir(TESTS) if f.endswith("_test.py") and (not words or any(w in f for w in words)))
    site = tempfile.mkdtemp(prefix="harness-loads-")
    with open(os.path.join(site, "sitecustomize.py"), "w") as f:
        f.write(SITE)
    log = os.path.join(site, "log.txt")
    open(log, "w").close()
    out_of_time = []

    def run(name):
        env = dict(os.environ, HDET_SUITE=name, HDET_LOG=log, PYTHONPATH=site + os.pathsep + os.environ.get("PYTHONPATH", ""))
        try:
            subprocess.run([sys.executable, os.path.join(TESTS, name + "_test.py"), program], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=env, timeout=limit)
        except subprocess.TimeoutExpired:
            out_of_time.append(name)

    with ThreadPoolExecutor(jobs) as pool:
        list(pool.map(run, names))
    own = os.path.realpath(os.path.join(REPO, "harness.py"))
    repo_copy, other_copy = {}, {}
    for line in open(log).read().splitlines():
        suite, who, files = line.split("\t")
        for path in files.split("|"):
            (repo_copy if path == own else other_copy).setdefault(suite, set()).add(who)
    print("%d suite(s) run against %s" % (len(names), program))
    print("held the repository's harness.py (%d):" % len(repo_copy))
    for s in sorted(repo_copy):
        print("  %s  [%s]" % (s, "] [".join(sorted(repo_copy[s]))))
    print("held another copy of harness.py, an installed one (%d):" % len(other_copy))
    for s in sorted(other_copy):
        print("  %s  [%s]" % (s, "] [".join(sorted(other_copy[s]))))
    print("ran out of time after %ds (%d): %s" % (limit, len(out_of_time), " ".join(sorted(out_of_time)) or "-"))
    return 1 if repo_copy else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
