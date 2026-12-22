# /llm_harness/tests/one_engine_test.py
"""One engine: every directive the separate native runner (harness-core script.rs) reads, and every one README.md and workflow_commands.txt name, is one the engine chats use reads too. @PREFETCH was built and documented on 2026-12-21 in the native runner alone, so chats' splits ignored it."""
import os, re, sys

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
# A name ending in _ is a family written with a star (GIT_*), not a directive


def text(*parts):
    with open(os.path.join(ROOT, *parts), encoding="utf-8") as f:
        return f.read()


def main():
    engine = text("rust", "crates", "harness-core", "src", "engine", "r1", "payload.rs")
    known = set(re.findall(r"@([A-Z][A-Z0-9_]+)", engine.split("pub const DIRECTIVES", 1)[1].split(");", 1)[0]))
    ok = True
    runner = set(re.findall(r'"@([A-Z][A-Z0-9_]+)', text("rust", "crates", "harness-core", "src", "script.rs").split("#[cfg(test)]")[0]))
    cases = [("the native runner reads", runner)] + [("%s names" % n, set(re.findall(r"(?<![\w`/.-])`?@([A-Z][A-Z0-9_]+)\b", text(n)))) for n in ("README.md", "workflow_commands.txt")]
    for who, names in cases:
        missing = sorted(n for n in names - known if not n.startswith("END_") and not n.endswith("_"))
        ok = ok and bool(names) and not missing
        print("%s every directive %s is one the engine reads%s" % ("PASS" if names and not missing else "FAIL", who, ": missing " + ", ".join(missing) if missing else ""))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
