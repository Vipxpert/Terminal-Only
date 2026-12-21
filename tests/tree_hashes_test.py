# /llm_harness.swarm-readme-intro-integrate/tests/tree_hashes_test.py
"""Tree-hashes test: the tree check has no baseline until a node is confirmed, '| Check | Confirm' records a # Stage node's current hash, a changed stage is listed as CHANGED while an untouched one is not, and confirming it again clears the list. Temp workspace, against the given harness."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
WS = tempfile.mkdtemp(prefix="harness-treehash-")
RESULTS = []
STEP = [0]
TREE = "/docs/trees/tree_master.txt"


def run(*lines):
    STEP[0] += 1
    head = ["@SCRIPT [P: treehash %d]" % STEP[0], "@WORKSPACE " + WS]
    p = subprocess.run([sys.executable, HARNESS], input="\n".join(head + list(lines) + [""]).encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60)
    return p.stdout.decode("utf-8", "replace").split("=== L1 CONTRACT")[0].replace("\r", "")


def put(rel, text):
    path = os.path.join(WS, rel)
    os.makedirs(os.path.dirname(path) or WS, exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + out[-900:].replace("\n", "\n    "))


def app(load_value):
    return "# /%s/app.py\ndef main():\n    # Stage: Load (read the input)\n    x = %s\n    # Stage: Save (write it)\n    y = 2\n" % (os.path.basename(WS), load_value)


def main():
    proj = os.path.basename(WS)
    put("app.py", app(1))
    put("docs/trees/tree_master.txt", "\n".join(["# /%s/docs/trees/tree_master.txt" % proj, "/%s (Root)" % proj, "|-- app.py (App)", "    |-- # Stage: Load (Reads)", "    |-- # Stage: Save (Writes)", ""]))
    out = run("@PROBE %s | Check" % TREE)
    check("without a baseline the check says so and lists nothing as changed", "no baseline yet" in out and "CHANGED:" not in out, out)
    out = run("@PROBE %s | Check | Confirm all" % TREE)
    check("Confirm all records every stage node", "[CONFIRMED] 2 node(s)" in out, out)
    out = run("@PROBE %s | Check" % TREE)
    check("right after confirming nothing is changed", "0 changed since confirmed, 0 never confirmed" in out, out)
    put("app.py", app(2))
    out = run("@PROBE %s | Check" % TREE)
    check("a changed stage is listed as CHANGED and the untouched one is not", "CHANGED: " in out and "Stage: Load" in out and "Stage: Save" not in out and "1 changed" in out, out)
    run("@PROBE %s | Check | Confirm Stage: Load" % TREE)
    out = run("@PROBE %s | Check" % TREE)
    check("confirming the stage clears the list", "0 changed since confirmed" in out and "CHANGED:" not in out, out)
    put("app.py", app(3))
    out = run("@PROBE %s | Check" % TREE)
    check("a stage whose code changed again is listed as CHANGED", "CHANGED: " in out and "Stage: Load" in out, out)
    put("docs/trees/tree_master.txt", "\n".join(["# /%s/docs/trees/tree_master.txt" % proj, "/%s (Root)" % proj, "|-- app.py (App)", "    |-- # Stage: Load (Reads the input now)", "    |-- # Stage: Save (Writes)", ""]))
    out = run("@PROBE %s | Check" % TREE)
    check("editing the description makes it count as reviewed: refreshed, not CHANGED", "[REFRESHED] 1 node(s)" in out and "CHANGED:" not in out, out)
    out = run("@PROBE %s | Check" % TREE)
    check("the refresh was saved: nothing changed and no second refresh", "0 changed since confirmed" in out and "[REFRESHED]" not in out, out)
    nested_src = """# /demo/nested.py
def chunky():
    # stage 1 looping fun
    for i in range(3):
        # stage 1 first step of fun
        x = i + 1
        # stage 1 second step of fun
        y = x * 2
    return 0
"""
    with open(os.path.join(WS, "nested.py"), "w", encoding="utf-8") as f:
        f.write(nested_src)
    out_skel = run("@TREE /nested.py")
    check("@TREE /file builds nested skeleton for layered # stage comments",
          "chunky" in out_skel and "# stage 1 looping fun" in out_skel and "    " in out_skel and "# stage 1 first step of fun" in out_skel, out_skel)
    import importlib.util as _iu
    _sp = _iu.spec_from_file_location("hh_th", HARNESS)
    _hh = _iu.module_from_spec(_sp)
    try:
        _sp.loader.exec_module(_hh)
    except ImportError:
        print("SKIP the nested stage_hash check (in-process; the Rust test suite_ports::tree_hashes has it)")
        _hh = None
    if _hh is not None:
        h_outer1 = _hh.stage_hash(nested_src, "stage 1 looping fun")
        h_inner1 = _hh.stage_hash(nested_src, "stage 1 first step of fun")
        h_inner2 = _hh.stage_hash(nested_src, "stage 1 second step of fun")
        nested_mod = nested_src.replace("x = i + 1", "x = i + 99")
        check("nested stage_hash updates outer and modified inner stage while leaving sibling inner stage unchanged",
              h_outer1 and h_inner1 and h_inner2
              and _hh.stage_hash(nested_mod, "stage 1 looping fun") != h_outer1
              and _hh.stage_hash(nested_mod, "stage 1 first step of fun") != h_inner1
              and _hh.stage_hash(nested_mod, "stage 1 second step of fun") == h_inner2,
              (h_outer1, h_inner1, h_inner2))
    put("docs/trees/tree_master.txt", "\n".join([
        "# /%s/docs/trees/tree_master.txt" % proj,
        "/%s (Root)" % proj,
        "|-- app.py (App)",
        "|-- nested.py (Nested demo)",
        "    |-- chunky (Carefully written description of chunky)",
        "        |-- # stage 1 looping fun (Custom outer stage note)",
        "        |-- # stage 1 frist step of fun (Old typo branch that must not be deleted)",
        "",
    ]))
    out_sync = run("@SESSION th | sync nested tree", "@SCOPE sync nested tree | /docs/trees/tree_master.txt", "@TREE sync /nested.py")
    tree_after = open(os.path.join(WS, "docs/trees/tree_master.txt"), encoding="utf-8").read()
    check("@TREE sync preserves existing descriptions, adds missing nested branches, keeps typo branch intact, and reports closest match",
          "Carefully written description of chunky" in tree_after
          and "Custom outer stage note" in tree_after
          and "# stage 1 first step of fun (L" in tree_after
          and "# stage 1 second step of fun (L" in tree_after
          and "# stage 1 frist step of fun (Old typo branch that must not be deleted)" in tree_after
          and "[UNMATCHED KEPT]" in out_sync
          and "closest new code node: # stage 1 first step of fun" in out_sync,
          out_sync + "\n---TREE---\n" + tree_after)
    out_sync2 = run("@SESSION th | sync nested tree", "@TREE sync /nested.py")
    tree_after2 = open(os.path.join(WS, "docs/trees/tree_master.txt"), encoding="utf-8").read()
    check("@TREE sync is idempotent on repeat run (no duplicate branches)",
          tree_after2.count("# stage 1 second step of fun") == 1 and tree_after2.count("# stage 1 frist step of fun") == 1,
          out_sync2 + "\n---TREE---\n" + tree_after2)
    agent_env = dict(os.environ, LLM_HARNESS_AGENT="test-host", LLM_HARNESS_HOST_SESSION="h-prune")
    p_ref = subprocess.run([sys.executable, HARNESS], input=("\n".join(["@SCRIPT [P: prune-guard]", "@WORKSPACE " + WS, "@SESSION th | prune", "@TREE sync /nested.py | prune", ""])).encode("utf-8"), env=agent_env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60)
    out_guard = p_ref.stdout.decode("utf-8", "replace")
    tree_guard = open(os.path.join(WS, "docs/trees/tree_master.txt"), encoding="utf-8").read()
    check("@TREE sync | prune in auto-shell requires user confirmation and deletes nothing on its own",
          "TREE PRUNE CONFIRMATION" in out_guard and "[REFUSED]" in out_guard and "# stage 1 frist step of fun" in tree_guard,
          out_guard)
    out_prune = run("@SESSION th | prune confirmed", "@TREE sync /nested.py | prune")
    tree_pruned = open(os.path.join(WS, "docs/trees/tree_master.txt"), encoding="utf-8").read()
    check("@TREE sync | prune removes confirmed-gone unmatched nodes while preserving matched descriptions",
          "[PRUNED]" in out_prune and "# stage 1 frist step of fun" not in tree_pruned and "Carefully written description of chunky" in tree_pruned and "Custom outer stage note" in tree_pruned,
          out_prune + "\n---TREE---\n" + tree_pruned)
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
