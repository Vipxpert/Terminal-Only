# /llm_harness.swarm-readme-intro-integrate/tests/tree_hashes_merge_test.py
"""Tree-hashes merge test: the merge keeps both sides' nodes and the newer one on a conflict, a malformed side raises instead of destroying the file, and the shipped default .gitattributes and .gitignore text name tree_hashes.json. Imports the given harness."""
import importlib.util, json, os, sys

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
        print("SKIP tree_hashes_merge (in-process; the Rust test suite_ports::tree_hashes_merge has these checks)")
        sys.exit(0)
    base = json.dumps({"nodes": {}})
    ours = json.dumps({"nodes": {"a": {"hash": "1", "time": 10}, "c": {"hash": "3", "time": 5}}})
    theirs = json.dumps({"nodes": {"a": {"hash": "2", "time": 20}, "b": {"hash": "9", "time": 1}, "c": {"hash": "x", "time": 1}}})
    out = json.loads(mod.merge_tree_hashes_text(base, ours, theirs))["nodes"]
    check("the merge keeps both sides' nodes and the newer one on a conflict", set(out) == {"a", "b", "c"} and out["a"]["hash"] == "2" and out["c"]["hash"] == "3")
    try:
        mod.merge_tree_hashes_text(base, "[1]", theirs)
        raised = False
    except ValueError:
        raised = True
    check("a malformed side raises instead of destroying the file", raised)
    check("the shipped defaults name the tree hashes file", "tree_hashes.json merge=llm-harness-treehashes" in mod.GITATTRIBUTES_DEFAULT and "!.llm_harness/tree_hashes.json" in mod.GITIGNORE_DEFAULT and mod.MERGE_DRIVERS.get("llm-harness-treehashes") == "treehashes")
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
