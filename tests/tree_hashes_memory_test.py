# /llm_harness.swarm-readme-intro-integrate/tests/tree_hashes_memory_test.py
"""Tree-hashes memory test: tree_hashes.json is one of the harness's memory files, so a commit may name it and the harness commits it by itself. Imports the given harness and reads its source."""
import importlib.util, os, sys

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []


def check(name, ok):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))


def main():
    spec = importlib.util.spec_from_file_location("lh", HARNESS)
    mod = importlib.util.module_from_spec(spec)
    try:
        spec.loader.exec_module(mod)
    except ImportError:
        print("SKIP tree_hashes_memory (in-process; the Rust test suite_ports::tree_hashes_memory has these checks)")
        sys.exit(0)
    key = mod.WORKSPACE_NOTES_DIR + "/tree_hashes.json"
    check("a commit may name tree_hashes.json (it is in MEMORY_FILES)", mod.MEMORY_FILES.get(key) == key)
    src = open(HARNESS, encoding="utf-8").read()
    check("the harness's own memory commit lists tree_hashes.json", '"git.json", "tree_hashes.json"' in src)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
