# /llm_harness/tests/harness_source.py
"""The source a suite checks for printed text: harness.py itself, or the Rust engine's sources when the suites run against the Rust engine (tools/rust_suite.sh hands them its shim), so text checks keep guarding whichever engine runs."""
import glob
import json
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ENGINE = os.path.join(ROOT, "rust", "crates", "harness-core", "src", "engine")
STORAGE = os.path.join(ROOT, "rust", "crates", "harness-core", "src", "storage.rs")
OLD_DIR, NEW_DIR = ".llm_harness", ".terminal-only"


def is_rust(harness):
    """True when the harness given is the suite shim that runs the Rust engine."""
    # Comment: read as bytes, since a suite given the engine binary itself crashed here on UnicodeDecodeError
    try:
        with open(harness, "rb") as f:
            return b"LLM_RUST_BIN" in f.read()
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


def approve_team(proj, names, leader="lead"):
    """Records a team the user approved, so a suite's leader may open these workers (each one needs the user's approval by name)."""
    d = os.path.join(proj, ".git", "terminal-only")
    os.makedirs(d, exist_ok=True)
    with open(os.path.join(d, "team.json"), "w", encoding="utf-8") as f:
        json.dump({"proposals": {"T": {"leader": leader, "status": "approved", "updated_at": 1.0, "members": [{"name": n} for n in names]}}}, f)


def move_on():
    """Whether the Rust engine gives a new project the new folder name: MOVE_ON in storage.rs, or LLM_MOVE_ON=1/0 for an engine built from a copy with it switched."""
    env = os.environ.get("LLM_MOVE_ON")
    if env in ("0", "1"):
        return env == "1"
    try:
        with open(STORAGE, encoding="utf-8") as f:
            return re.search(r"^pub const MOVE_ON: bool = true;", f.read(), re.M) is not None
    except OSError:
        return False


def project_dir(harness=None):
    """The name of a new project's memory folder (beside .git, never the home folder's ~/.llm_harness) for the harness a suite tests, by default the one named on its command line."""
    if harness is None:
        harness = sys.argv[1] if len(sys.argv) > 1 else ""
    # Comment (invariant): harness.py is frozen (N035) and keeps the old name, so only the Rust engine follows MOVE_ON
    return NEW_DIR if is_rust(harness) and move_on() else OLD_DIR
