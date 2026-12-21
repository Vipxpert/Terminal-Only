# /llm_harness.swarm-readme-intro-integrate/tests/path_filter_list_test.py
"""path_filter takes a comma list of patterns (as in '@GREP x | in *.py,*.sh') and matches a path that any of them matches; a single glob and a substring work as before."""
import importlib.util, os, sys, tempfile

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RESULTS = []


def check(name, ok):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))


def main():
    os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="harness-pathfilter-")
    spec = importlib.util.spec_from_file_location("lh_path_filter", os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(REPO, "harness.py"))
    m = importlib.util.module_from_spec(spec)
    try:
        spec.loader.exec_module(m)
    except (ImportError, FileNotFoundError):
        print("SKIP path_filter_list (in-process; the Rust test suite_ports::path_filter_list has these checks)")
        sys.exit(0)
    f = m.path_filter("*.py,*.sh")
    check("a comma list of globs matches a file any of them matches", f("a/b.py") and f("run.sh") and not f("README.md"))
    f = m.path_filter("*.py, /docs/*")
    check("spaces after the comma and a rooted glob in the list work", f("x/y.py") and f("docs/a.md") and not f("other/a.md"))
    check("a single glob and a substring work as before", m.path_filter("*.md")("docs/a.md") and m.path_filter("tests")("tests/a.py") and not m.path_filter("tests")("docs/a.md"))
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
