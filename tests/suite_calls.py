# /llm_harness.swarm-readme-intro-integrate/tests/suite_calls.py
"""Lists each suite that still loads harness.py in-process (no ImportError skip yet) with the harness functions it calls: the work list for porting suites to Rust tests."""
import glob, os, re, sys

here = os.path.dirname(os.path.abspath(__file__))
rows = []
for f in sorted(glob.glob(os.path.join(here, "*_test.py"))):
    src = open(f, encoding="utf-8").read()
    if "exec_module" not in src or re.search(r"except \(?[\w, ]*ImportError", src):
        continue
    names = set(re.findall(r"(\w+)\s*=\s*importlib\.util\.module_from_spec", src))
    names |= set(re.findall(r"exec_module\((\w+)\)", src))
    calls = set()
    for n in names:
        calls |= set(re.findall(r"\b%s\.(\w+)" % re.escape(n), src))
    calls.discard("loader")
    rows.append((len(calls), os.path.basename(f)[:-8], sorted(calls)))
rows.sort()
for n, name, calls in rows:
    print("%3d %-28s %s" % (n, name, " ".join(calls)[:300] if "-v" in sys.argv else ""))
print("suites:", len(rows), "distinct functions:", len({c for r in rows for c in r[2]}))
