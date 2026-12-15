# /llm_harness/tests/session_tree_page_test.py
"""The session tree page follows the settled prototype (docs/prototypes/session_tree_live.html): the logo at the top left, the root is the goal card alone, the tab is titled '<project> - Session tree', and a session idle past a day is marked stale; the logo is copied beside the installed page."""
import os, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
os.chdir(ROOT)
import harness as hh  # noqa: E402

RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    " + str(detail)[:600])


html = hh.session_tree_html({})
check("the old black 'you' root is gone", "&#9679; you" not in html)
check("the root is the goal card", '<div class="node root"><div class="goal"><b>Goal</b>' in html)
check("the logo sits in the header as a link", 'class="brand-home"' in html and 'src="session_tree_logo.png"' in html and "TERMINAL-ONLY" not in html)
check("the tab is titled '<project> - Session tree'", "' - Session tree'" in html)
check("an idle session past a day is stale, with a chip and a dimmed card", "function stale(n){return n.status=='idle'&&age(n)>STALE_S;}" in html and "st-chip" in html and ".node.stale{" in html)
check("a Stale filter sits under Has", "stale:['stale (idle 1d+)'" in html)

tmp = tempfile.mkdtemp(prefix="harness-tree-")
hh.sessions_path = lambda: os.path.join(tmp, "sessions.json")
hh.write_session_tree({})
check("the page and its data are written beside the registry", os.path.isfile(os.path.join(tmp, "session_tree.html")) and os.path.isfile(os.path.join(tmp, "session_tree_data.js")))
check("the logo is copied beside the page", os.path.isfile(os.path.join(tmp, "session_tree_logo.png")), hh.session_tree_logo_src())

print("session tree page: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
