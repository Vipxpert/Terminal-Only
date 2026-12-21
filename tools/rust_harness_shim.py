# /llm_harness.swarm-readme-intro-integrate/tools/rust_harness_shim.py
"""Runs the test suites against the Rust harness: 'python tests/run_all.py tools/rust_harness_shim.py [names]' makes every suite call the Rust binary (LLM_RUST_BIN, else rust/target/debug/llm_harness) instead of harness.py.

The binary falls back to harness.py for whatever it has not ported; here that fallback lands back in this file, which logs the script's directives (LLM_RUST_UNPORTED_LOG, else rust/target/unported.log) and exits 97, so a suite passes only on what Rust really does.
"""
import os, re, sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)

# Comment (invariant): the marker names the binary's process (exec keeps the shim's pid), so only a call the binary makes itself is its fallback; a harness call further down (a host the conformance check starts, a hook) inherits the marker, and with a plain "1" it was taken for a fallback and never ran
_mark = os.environ.get("LLM_RUST_SHIM_FALLBACK", "")
if _mark and (os.name == "nt" or _mark == str(os.getppid())):
    data = b"" if sys.stdin is None or sys.stdin.isatty() else sys.stdin.buffer.read()
    names = sorted(set(re.findall(r"(?m)^\s*(@[A-Z_]+)", data.decode("utf-8", "replace"))))
    log = os.environ.get("LLM_RUST_UNPORTED_LOG") or os.path.join(ROOT, "rust", "target", "unported.log")
    try:
        with open(log, "a", encoding="utf-8") as f:
            f.write("%s\t%s\n" % (" ".join(sys.argv[1:]) or "-", " ".join(names) or "-"))
    except OSError:
        pass
    sys.stderr.write("[RUST UNPORTED] the Rust harness fell back to harness.py for: %s %s\n" % (" ".join(sys.argv[1:]), " ".join(names)))
    sys.exit(97)

if __name__ != "__main__" and os.environ.get("LLM_RUST_STRICT") == "1":
    # Comment (decision): a module load of this shim runs harness.py's own code, so a suite that tests functions that way passes on Python while the Rust run looks green; LLM_RUST_STRICT=1 (tools/rust_suite.sh --strict) refuses it, so those suites show up
    raise ImportError("the Rust engine has no Python module; LLM_RUST_STRICT=1 refuses loading harness.py in its place")
if __name__ != "__main__":
    # Comment (decision): a suite that loads this file as a module (spec_from_file_location + exec_module) calls harness.py's helpers to set up state files (skill approvals, sessions, tokens) before it runs the harness as a program; the binary has no Python API, so a module import gets the reference harness.py's namespace, while every run as a program still goes to the binary
    # Comment (workaround): suites copy this file into a temporary install, where ROOT is no longer the repository, so LLM_RUST_REF (set by whoever runs the suites; tests/run_all.py drops every LLM_HARNESS_* variable) names the reference harness.py
    _ref = os.environ.get("LLM_RUST_REF") or os.path.join(ROOT, "harness.py")
    # Comment (invariant): the reference finds its shipped files (knowledge/tags.list, playbooks) next to __file__, which was this shim's folder, so the library tag lookups came back empty; it runs as if loaded from its own path
    __file__ = os.path.abspath(_ref)
    with open(_ref, encoding="utf-8") as _f:
        exec(compile(_f.read(), _ref, "exec"), globals())
else:
    binary = os.environ.get("LLM_RUST_BIN") or os.path.join(ROOT, "rust", "target", "debug", "llm_harness" + (".exe" if os.name == "nt" else ""))
    # Comment (decision): LLM_HARNESS_PY must name an existing file, or the binary looks for harness.py beside itself and in the home folder and silently runs Python; this file is that target, so a fallback is counted instead of passing
    env = dict(os.environ, LLM_HARNESS_PY=os.path.abspath(__file__), LLM_RUST_SHIM_FALLBACK=str(os.getpid()), LLM_HARNESS_SELF=os.environ.get("LLM_HARNESS_SELF") or os.path.abspath(__file__))
    if os.name == "nt":
        import subprocess
        sys.exit(subprocess.call([binary] + sys.argv[1:], env=env))
    os.execve(binary, [binary] + sys.argv[1:], env)
