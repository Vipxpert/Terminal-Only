# /llm_harness/tests/tree_sync_repeat_test.py
"""2026-12-19: @TREE sync /harness.py grew by about 20 'unmatched kept' nodes per sync, since same-named nested helpers (emit, walk, load) matched only one existing node each. Syncing the real harness.py branch of the real tree twice must add nothing the second time, a prune keeps the described node of a name over its bare line-range copy, and a commit of earlier verified code plus this script's changelog line is moved, not refused. Imports the given harness."""
import contextlib
import io
import os
import sys
import tempfile

HARNESS = os.path.abspath(sys.argv[1])
os.environ["LLM_HARNESS_HOME"] = tempfile.mkdtemp(prefix="tree-repeat-home-")
sys.path.insert(0, os.path.dirname(HARNESS))
import harness as hh  # noqa: E402

ROOT = os.path.dirname(HARNESS)
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name)
    if not ok and out:
        print("    " + str(out)[-900:])


tree = open(os.path.join(ROOT, "docs", "trees", "tree_master.txt"), encoding="utf-8").read().split("\n")
code = open(HARNESS, encoding="utf-8").read().split("\n")
# Comment (constraint): the tree's format check wants its root line to name the folder it runs in, which is /work in the sandbox
ws = os.path.join(tempfile.mkdtemp(prefix="tree-repeat-ws-"), tree[1].strip().split(" (")[0].lstrip("/") if len(tree) > 1 and tree[1].strip().startswith("/") else "llm_harness")
os.makedirs(ws)
os.chdir(ws)
m1, a1, p1, u1, e1 = hh.tree_sync_branch(tree, "harness.py", code)
m2, a2, p2, u2, e2 = hh.tree_sync_branch(m1, "harness.py", code)
check("a first sync of the real harness.py branch works", e1 is None, e1)
check("a second sync right after adds nothing", e2 is None and not a2, a2[:10])
check("and keeps no more unmatched nodes than the first", len(u2) <= len(u1), (len(u1), len(u2)))
check("and leaves the tree as it was", m2 == m1, len(m2) - len(m1))


def dup_before(lines, marker, desc):
    i = next(n for n, ln in enumerate(lines) if marker in ln)
    return lines[:i] + [lines[i].replace(desc, "(L1-L2)")] + lines[i:], lines[i].strip()


for marker, desc in (("# Stage: Code graph (optional", "(callers / callees / impact through the CBM CLI with a labelled text fallback)"),
                     ("graph_xref() (Runs", "(Runs trace_path, resolves shared names, falls back to text matches labelled NOT proven)")):
    if not any(marker in ln and desc in ln for ln in m1):
        check("the tree still holds " + marker, False, "the test's sample line changed")
        continue
    dup, described = dup_before(m1, marker, desc)
    m3, a3, p3, u3, e3 = hh.tree_sync_branch(dup, "harness.py", code, prune=True)
    left = [ln.strip() for ln in (m3 or []) if marker.split(" (")[0] in ln]
    check("a prune of a line-range copy keeps the described " + marker.split(" (")[0], e3 is None and any(described in ln for ln in left) and not any("(L1-L2)" in ln for ln in left), (e3, left, u3[:3]))

g = hh.run_git.__globals__
g["MODE"] = "git"
P = {"ops": [{"file": "CHANGELOG.md"}], "git": [{"kind": "commit", "paths": ["/harness.py", "/CHANGELOG.md"], "after_edit": True, "msg": "fix: earlier verified work"}]}
buf = io.StringIO()
with contextlib.redirect_stdout(buf):
    g["commit_order_warning"](P)
check("a commit of earlier verified code after a changelog edit is moved, not refused", "[COMMIT MOVED]" in buf.getvalue() and "REFUSED" not in buf.getvalue(), buf.getvalue())
P = {"ops": [{"file": "harness.py"}], "git": [{"kind": "commit", "paths": ["/harness.py"], "after_edit": True, "msg": "fix: unchecked"}]}
buf = io.StringIO()
with contextlib.redirect_stdout(buf):
    g["commit_order_warning"](P)
check("code edited in the same script with no check is still refused, and named", "[COMMIT REFUSED]" in buf.getvalue() and "(/harness.py)" in buf.getvalue(), buf.getvalue())
print("tree sync repeat: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
