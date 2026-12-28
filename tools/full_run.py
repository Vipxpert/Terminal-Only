# /llm_harness/tools/full_run.py
"""Test this checkout from a copy on the sandbox's own disk: python3 tools/full_run.py [--rust] [suite names]. It copies only the files that changed, builds the engine there, runs the suites side by side (no names = all) and, with --rust, the Rust tests; exit 1 when anything fails, times out or gives no result."""
import concurrent.futures as cf
import os
import re
import shutil
import subprocess
import sys
import time

SRC = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
# Comment (constraint): a test compares tree nodes with the checkout's folder name, so the copy must not be called like a folder inside the project ('src' broke it, 2026-12-28)
# Comment (constraint): a caller's git folder variables would point every test's git at the real repository instead of the test's own; the whole run hung on them until its time limit (2026-12-28)
for _name in ("GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR"):
    os.environ.pop(_name, None)

COPY = os.environ.get("FULL_RUN_COPY", "/tmp/llm_harness_copy")
TARGET = os.environ.get("CARGO_TARGET_DIR", "/tmp/mt2")
OUT = "/tmp/full_run"
SKIP = {".git", "target", "node_modules", "__pycache__", "runs"}


def files_of(root):
    """Every file below root with its size and time, by path; folders are listed side by side."""
    found, todo = {}, [""]

    def scan(rel):
        subs, here = [], []
        with os.scandir(os.path.join(root, rel)) as it:
            for e in it:
                p = os.path.join(rel, e.name)
                if e.is_dir(follow_symlinks=False):
                    if e.name not in SKIP:
                        subs.append(p)
                elif e.is_file() and e.name != ".git":
                    s = e.stat()
                    here.append((p, (s.st_size, int(s.st_mtime))))
        return subs, here

    with cf.ThreadPoolExecutor(32) as ex:
        while todo:
            nxt = []
            for subs, here in ex.map(scan, todo):
                nxt += subs
                found.update(here)
            todo = nxt
    return found


def sync():
    """Bring the copy up to date. Reading the project from Windows is slow per file (173 s one after another for 50 MB), so files are read side by side."""
    os.makedirs(COPY, exist_ok=True)
    want, have = files_of(SRC), files_of(COPY)
    new = [p for p, k in want.items() if have.get(p) != k]
    gone = [p for p in have if p not in want]

    def copy(p):
        dst = os.path.join(COPY, p)
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        shutil.copy2(os.path.join(SRC, p), dst)

    with cf.ThreadPoolExecutor(32) as ex:
        list(ex.map(copy, new))
    for p in gone:
        os.remove(os.path.join(COPY, p))
    return len(new), len(gone), len(want)


def suite(name):
    tmp = os.path.join(OUT, "t_" + name)
    os.makedirs(tmp, exist_ok=True)
    env = dict(os.environ, TMPDIR=tmp, LLM_RUST_BIN=TARGET + "/debug/llm_harness_engine", LLM_HARNESS_BIN=TARGET + "/debug/llm_harness")
    r = subprocess.run(["sh", "tools/rust_suite.sh", name + "_test.py"], cwd=COPY, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    text = r.stdout.decode("utf-8", "replace")
    with open(os.path.join(OUT, name + ".txt"), "w", encoding="utf-8") as f:
        f.write(text)
    m = re.search(r"(?m)^(ok|FAIL|SKIP) +%s .*$" % re.escape(name), text)
    return name, m.group(1) if m else "NORESULT", m.group(0) if m else name, text


def main():
    args = sys.argv[1:]
    rust = "--rust" in args
    t = time.time()
    new, gone, total = sync()
    print("copy: %d of %d files brought over, %d removed, %.0f s" % (new, total, gone, time.time() - t), flush=True)
    t = time.time()
    env = dict(os.environ, CARGO_TARGET_DIR=TARGET)
    b = subprocess.run(["cargo", "build"], cwd=COPY + "/rust", env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    if b.returncode:
        print("BUILD FAILED, no suite was run\n" + "\n".join(re.findall(r"(?m)^error.*(?:\n.+){0,6}", b.stdout.decode("utf-8", "replace"))[:8]))
        return 1
    print("build: %.0f s" % (time.time() - t), flush=True)
    names = [re.sub(r"(_test)?(\.py)?$", "", os.path.basename(a)) for a in args if not a.startswith("--")]
    tests = os.path.join(COPY, "tests")
    every = sorted((f[:-8] for f in os.listdir(tests) if f.endswith("_test.py")), key=lambda n: -os.path.getsize(os.path.join(tests, n + "_test.py")))
    unknown = [n for n in names if n not in every]
    if unknown:
        print("no such suite: " + ", ".join(unknown))
        return 1
    shutil.rmtree(OUT, ignore_errors=True)
    os.makedirs(OUT)
    t = time.time()
    # Comment (constraint): one Rust test at a time, since some of them change the process's folder and environment and break each other side by side (2026-12-28); the whole run goes beside the suites, which are other processes
    cargo = subprocess.Popen(["cargo", "test", "--workspace", "--no-fail-fast", "--", "--test-threads=1"], cwd=COPY + "/rust", env=env, stdout=open(OUT + "/rust.log", "wb"), stderr=subprocess.STDOUT) if rust else None
    with cf.ThreadPoolExecutor(min(12, os.cpu_count() or 4)) as ex:
        got = list(ex.map(suite, names or every))
    count = {}
    for _, state, _, _ in got:
        count[state] = count.get(state, 0) + 1
    print("suites: %s, %.0f s (each output: %s/<suite>.txt)" % (", ".join("%d %s" % (v, k) for k, v in sorted(count.items())), time.time() - t, OUT), flush=True)
    bad = [g for g in got if g[1] not in ("ok", "SKIP")]
    for name, _, line, text in bad:
        print("## " + line)
        print("\n".join(l[:300] for l in "\n".join(re.findall(r"(?m)^ +FAIL .*(?:\n(?! +(?:PASS|FAIL) ).*){0,6}|^.*(?:Error|timed out).*$", text)).split("\n")[:16]))
    if rust:
        cargo.wait()
        with open(OUT + "/rust.log", encoding="utf-8", errors="replace") as f:
            text = f.read()
        print("rust: %d passed, %d failed, %.0f s" % (sum(map(int, re.findall(r"(\d+) passed", text))), sum(map(int, re.findall(r"(\d+) failed", text))), time.time() - t))
        if cargo.returncode:
            print("\n".join(re.findall(r"(?m)^test .* FAILED$|^thread .*panicked.*(?:\n.+){0,3}|^error.*$", text)[:12]))
            bad.append("rust")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
