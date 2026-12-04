# /llm_harness/harness_launcher.py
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


HARNESS_CODE, _code = _load()
del _load
exec(_code, globals())
