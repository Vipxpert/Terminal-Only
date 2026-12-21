# /llm_harness.swarm-readme-intro-integrate/tests/harness_source.py
"""The source a suite checks for printed text: harness.py itself, or the Rust engine's sources when the suites run against the Rust engine (tools/rust_suite.sh hands them its shim), so text checks keep guarding whichever engine runs."""
import glob
import os
import re

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ENGINE = os.path.join(ROOT, "rust", "crates", "harness-core", "src", "engine")


def is_rust(harness):
    """True when the harness given is the suite shim that runs the Rust engine."""
    try:
        with open(harness, encoding="utf-8") as f:
            return "LLM_RUST_BIN" in f.read()
    except OSError:
        return False


def source_text(harness):
    """harness.py's text, or every Rust engine source joined, for a check that a message is still printed."""
    if not is_rust(harness):
        with open(harness, encoding="utf-8") as f:
            return f.read()
    parts = []
    for p in sorted(glob.glob(os.path.join(ENGINE, "**", "*.rs"), recursive=True)):
        with open(p, encoding="utf-8") as f:
            parts.append(f.read())
    return "\n".join(parts)


def directives(harness):
    """The directive names the harness knows, in its own order."""
    src = source_text(harness)
    if is_rust(harness):
        m = re.search(r"pub const DIRECTIVES: &str = concat!\((.*?)\);", src, re.S)
        return " ".join(re.findall(r'"([^"]*)"', m.group(1))).split() if m else []
    m = re.search(r'^DIRECTIVES = \(?((?:\s*"[^"]*"\s*)+)\)?', src, re.M)
    return " ".join(re.findall(r'"([^"]*)"', m.group(1))).split() if m else []
