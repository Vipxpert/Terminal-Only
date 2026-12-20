# /llm_harness.swarm-readme-intro-integrate/harness_launcher.py
"""llm_harness launcher. Setup installs this file as harness.py and the real harness (the repository's harness.py) beside it as harness_core.py. Python compiles the script it is asked to run on every run, about a third of a harness run for a file this size, while it loads an already compiled one in milliseconds; so this launcher keeps the compiled harness in __pycache__, keyed by a hash of the harness's bytes and Python's bytecode version (never the file's time or size, so every edit is seen), and runs it in this file's own globals, so the harness still sees itself as harness.py and every caller (the pasted command, a hook, an importer) works unchanged. Any trouble with the cache falls back to compiling, and a missing harness is said plainly."""
import os, sys


def _load():
    import hashlib, marshal, importlib.util
    me = os.path.abspath(__file__)
    here = os.path.dirname(me)
    core = os.path.join(here, "harness_core.py")
    if not os.path.isfile(core):
        # Comment (decision): run from the repository, where harness_launcher.py sits next to harness.py, the launcher runs that harness.py, so it can be tried before an install
        alt = os.path.join(here, "harness.py")
        if os.path.normcase(alt) == os.path.normcase(me) or not os.path.isfile(alt):
            sys.stderr.write("llm_harness: the harness itself (%s) is missing next to this launcher; run run.cmd (run.sh on Linux and macOS) in the harness folder to install it again\n" % core)
            sys.exit(1)
        core = alt
    with open(core, "rb") as f:
        data = f.read()
    stem = os.path.splitext(os.path.basename(core))[0]
    tail = "-%s-o%d.bin" % (importlib.util.MAGIC_NUMBER.hex(), sys.flags.optimize)
    name = "%s-%s%s" % (stem, hashlib.sha256(data).hexdigest()[:32], tail)
    cache = os.path.join(here, "__pycache__")
    path = os.path.join(cache, name)
    # Comment (invariant): a cache file is a sha256 of its payload and then the marshalled code, so a cut or damaged file is never run; it is only read, never changed in place
    try:
        with open(path, "rb") as f:
            blob = f.read()
        if blob[:32] == hashlib.sha256(blob[32:]).digest():
            code = marshal.loads(blob[32:])
            if isinstance(code, type(_load.__code__)):
                return core, code
    except Exception:
        pass
    code = compile(data, core, "exec", dont_inherit=True)
    if sys.dont_write_bytecode:
        return core, code
    tmp = None
    try:
        os.makedirs(cache, exist_ok=True)
        payload = marshal.dumps(code)
        # Comment (constraint): harness runs overlap (several chats, hooks), so each writes its own temporary file and moves it into place in one step; a reader sees the old file, the new one or none, never half of one
        tmp = "%s.%d-%s.tmp" % (path, os.getpid(), os.urandom(4).hex())
        with open(tmp, "wb") as f:
            f.write(hashlib.sha256(payload).digest() + payload)
        os.replace(tmp, path)
        tmp = None
        # Comment (decision): older compiled copies of this harness for this same Python are dropped (copies for another Python stay, so two Pythons do not undo each other), and so are temporary files a run left behind over ten minutes ago
        now = os.path.getmtime(path)
        for other in os.listdir(cache):
            full = os.path.join(cache, other)
            try:
                if other.startswith(stem + "-") and other != name and (other.endswith(tail) or (other.endswith(".tmp") and now - os.path.getmtime(full) > 600)):
                    os.remove(full)
            except OSError:
                pass
    except Exception:
        if tmp:
            try:
                os.remove(tmp)
            except OSError:
                pass
    return core, code


def _engine_switch(here):
    """The engine this install runs: LLM_HARNESS_ENGINE, else engine.txt beside the launcher, else python."""
    want = os.environ.get("LLM_HARNESS_ENGINE", "").strip().lower()
    if not want:
        try:
            with open(os.path.join(here, "engine.txt"), encoding="utf-8") as f:
                want = f.read().strip().lower()
        except OSError:
            want = ""
    return want or "python"


def _engine_exe(here):
    return os.path.join(here, "bin", "llm_harness_engine" + (".exe" if os.name == "nt" else ""))


def _run_engine():
    here = os.path.dirname(os.path.abspath(__file__))
    exe = _engine_exe(here)
    # Comment (decision): owner 2026-12-21: run the Rust engine as soon as it builds on Windows, keeping harness.py as the fallback until every suite is ported; '--engine rust|python' is handled here, before either engine loads, so a broken engine can always be switched off
    if sys.argv[1:2] == ["--engine"]:
        want = (sys.argv[2] if len(sys.argv) > 2 else "").strip().lower()
        if want not in ("rust", "python"):
            print("llm_harness engine: %s (Rust engine %s at %s); switch with --engine rust or --engine python" % (_engine_switch(here), "installed" if os.path.isfile(exe) else "not installed", exe))
            sys.exit(0)
        if want == "rust" and not os.path.isfile(exe):
            print("llm_harness: the Rust engine is not installed at %s; build it first with rust\\build.cmd (rust/build.sh on Linux and macOS) in the harness folder" % exe)
            sys.exit(1)
        with open(os.path.join(here, "engine.txt"), "w", encoding="utf-8") as f:
            f.write(want + "\n")
        print("llm_harness engine: now %s for every chat and hook on this machine (--engine %s switches back)" % (want, "python" if want == "rust" else "rust"))
        sys.exit(0)
    if _engine_switch(here) != "rust" or not os.path.isfile(exe):
        return
    # Comment (decision): the suites prove the engine on scripts piped in; the terminal parts (the desk, the menu, hooks and other switches) have not run on Windows yet, so a run with arguments stays on harness.py until LLM_HARNESS_ENGINE_ARGS=1 or a later change says otherwise
    if sys.argv[1:] and os.environ.get("LLM_HARNESS_ENGINE_ARGS") != "1":
        return
    # Comment (invariant): LLM_HARNESS_SELF names this launcher, so the engine finds workflow_commands.txt, playbooks and knowledge beside it and its guards see a path ending in harness.py, as with Python
    core = os.path.join(here, "harness_core.py")
    env = dict(os.environ, LLM_HARNESS_SELF=os.path.abspath(__file__), LLM_HARNESS_CODE=core if os.path.isfile(core) else os.path.abspath(__file__))
    try:
        if os.name == "nt":
            import subprocess
            sys.exit(subprocess.call([exe] + sys.argv[1:], env=env))
        os.execve(exe, [exe] + sys.argv[1:], env)
    except OSError as e:
        sys.stderr.write("llm_harness: the Rust engine (%s) did not start (%s); running harness.py instead\n" % (exe, e))


_run_engine()
HARNESS_CODE, _code = _load()
del _load
exec(_code, globals())
