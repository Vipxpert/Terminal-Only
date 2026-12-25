# /llm_harness/tests/launcher_cache_test.py
"""Launcher cache test for llm_harness: harness_launcher.py, installed as harness.py beside the harness as harness_core.py, runs the harness from a compiled copy in __pycache__ and reuses it; an edit of the same size and time still runs the new code and leaves one copy; a damaged copy, a cache folder it cannot write and PYTHONDONTWRITEBYTECODE all still run; imported, it exposes the harness with SELF_PATH the launcher and CODE_PATH the core; in the repository it runs the harness.py next to it; a missing core is said plainly; and install_changes compares the launcher layout file for file."""
import importlib.util, os, shutil, subprocess, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else (os.path.join(ROOT, "harness.py") if os.path.isfile(os.path.join(ROOT, "harness.py")) else os.path.join(ROOT, "archive", "harness.py"))
LAUNCHER = os.path.join(ROOT, "harness_launcher.py") if os.path.isfile(os.path.join(ROOT, "harness_launcher.py")) else os.path.join(ROOT, "archive", "harness_launcher.py")
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import harness_source  # noqa: E402
if harness_source.is_rust(HARNESS) or not HARNESS.endswith(".py"):
    # Comment (decision): the launcher compiles harness.py into __pycache__; the Rust engine is a binary with nothing to compile, so this suite has nothing to check there
    print("SKIP the launcher's compiled-copy cache is for harness.py; the Rust engine has none")
    sys.exit(0)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def get(path):
    with open(path, "rb") as f:
        return f.read()


def put(path, data):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(data)


def main():
    base = tempfile.mkdtemp(prefix="harness-launcher-")
    env = dict(os.environ, LLM_HARNESS_HOME=os.path.join(base, "home"))
    env.pop("PYTHONDONTWRITEBYTECODE", None)

    def run(script, extra=None):
        t = time.time()
        p = subprocess.run([sys.executable, script], input=b"", stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=dict(env, **(extra or {})), cwd=base, timeout=120)
        return p.returncode, p.stdout.decode("utf-8", "replace"), time.time() - t

    def bins(folder):
        cache = os.path.join(folder, "__pycache__")
        return sorted(n for n in os.listdir(cache) if n.endswith(".bin")) if os.path.isdir(cache) else []

    inst = os.path.join(base, "inst")
    launcher, core = os.path.join(inst, "harness.py"), os.path.join(inst, "harness_core.py")
    put(core, get(HARNESS))
    put(launcher, get(LAUNCHER))
    code, out, t_first = run(launcher)
    check("the launcher runs the harness and names itself as harness.py", "EMPTY SCRIPT" in out and launcher in out, out)
    check("the first run leaves one compiled copy", len(bins(inst)) == 1, bins(inst))
    first = bins(inst)[0] if bins(inst) else "none"
    stamp = os.stat(os.path.join(inst, "__pycache__", first)).st_mtime_ns if bins(inst) else 0
    code, out2, t_cached = run(launcher)
    check("the next run reuses that copy without writing it again", out2 == out and bins(inst) == [first] and os.stat(os.path.join(inst, "__pycache__", first)).st_mtime_ns == stamp, out2)
    print("    first run %.3fs, cached run %.3fs" % (t_first, t_cached))

    text = get(core)
    old = text.split(b'VERSION = "', 1)[1].split(b'"', 1)[0]
    digit = b"8"[0] if old.startswith(b"9") else b"9"[0]
    new = bytes(c if c == b"."[0] else digit for c in old)
    st = os.stat(core)
    put(core, text.replace(b'VERSION = "%s"' % old, b'VERSION = "%s"' % new, 1))
    os.utime(core, ns=(st.st_atime_ns, st.st_mtime_ns))
    check("the edit kept the size and the time", os.stat(core).st_size == st.st_size and os.stat(core).st_mtime_ns == st.st_mtime_ns)
    mark = "v%s " % new.decode()
    code, out, _ = run(launcher)
    check("an edit of the same size and time runs the new code", mark in out, out)
    check("and replaces the old copy, so one is left", len(bins(inst)) == 1 and bins(inst) != [first], bins(inst))

    put(os.path.join(inst, "__pycache__", bins(inst)[0]), b"not code at all")
    code, out, _ = run(launcher)
    check("a damaged copy is never run: the harness compiles and writes a good one", mark in out and os.path.getsize(os.path.join(inst, "__pycache__", bins(inst)[0])) > 1000, out)

    shutil.rmtree(os.path.join(inst, "__pycache__"))
    put(os.path.join(inst, "__pycache__"), b"a file where the cache folder goes")
    code, out, _ = run(launcher)
    check("a cache folder it cannot write still runs the harness", mark in out, out)
    os.remove(os.path.join(inst, "__pycache__"))
    code, out, _ = run(launcher, {"PYTHONDONTWRITEBYTECODE": "1"})
    check("PYTHONDONTWRITEBYTECODE runs it and writes no copy", mark in out and not os.path.exists(os.path.join(inst, "__pycache__")), out)

    spec = importlib.util.spec_from_file_location("lh_launcher_cache_test", launcher)
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    check("imported, it exposes the harness: SELF_PATH is the launcher and CODE_PATH the core", callable(getattr(m, "install_changes", None)) and m.SELF_PATH == launcher and m.CODE_PATH == core and m.VERSION == new.decode(), (m.SELF_PATH, getattr(m, "CODE_PATH", None)))

    repo = os.path.join(base, "repo")
    put(os.path.join(repo, "harness.py"), get(HARNESS))
    put(os.path.join(repo, "harness_launcher.py"), get(LAUNCHER))
    code, out, _ = run(os.path.join(repo, "harness_launcher.py"))
    check("in the repository the launcher runs the harness.py next to it", "EMPTY SCRIPT" in out and bins(repo) and bins(repo)[0].startswith("harness-"), out)

    alone = os.path.join(base, "alone")
    put(os.path.join(alone, "harness.py"), get(LAUNCHER))
    code, out, _ = run(os.path.join(alone, "harness.py"))
    check("with the core missing it says so and fails", code != 0 and "harness_core.py" in out and "missing" in out, out)

    src, target = os.path.join(base, "src"), os.path.join(base, "target")
    for n in ("harness.py", "harness_launcher.py", "workflow_commands.txt", "run.cmd", "run.sh"):
        put(os.path.join(src, n), n.encode())
    for n, s in (("harness_core.py", "harness.py"), ("harness.py", "harness_launcher.py"), ("workflow_commands.txt", "workflow_commands.txt"), ("run.cmd", "run.cmd"), ("run.sh", "run.sh")):
        put(os.path.join(target, n), s.encode())
    check("install_changes finds nothing when the launcher layout is installed", m.install_changes(src, target) == [], m.install_changes(src, target))
    put(os.path.join(target, "harness_core.py"), b"older")
    check("and names harness_core.py when the harness changed", m.install_changes(src, target) == ["harness_core.py"], m.install_changes(src, target))
    shutil.rmtree(base, ignore_errors=True)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
