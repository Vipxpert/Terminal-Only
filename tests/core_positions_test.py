# /llm_harness/tests/core_positions_test.py
"""Standing rules on layer positions: where each rule of the rules print stands is kept as a layer position 'core/<tag>' (its layer, brief or full, its hash, and the anchor of the rules window it was printed in full in), not a separate list; a compact turn leaves out what is held under the current anchor, a refresh's new anchor makes them print again, and the user's --rules lists them."""
import json, os, subprocess, sys, tempfile
from harness_source import project_dir
MEMORY_DIR = project_dir()

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "CLAUDE_CODE", "CODEX", "OPENCODE"))}


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def run(ws, *lines):
    text = "\n".join(["@WORKSPACE " + ws, "@SESSION alpha | core positions test"] + list(lines or ["@LIST_DIR /"])) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def rec(ws):
    with open(os.path.join(ws, MEMORY_DIR, "sessions.json"), encoding="utf-8") as f:
        return json.load(f)["alpha"]


def main():
    ws = tempfile.mkdtemp(prefix="harness-corepos-")
    run(ws)
    r = rec(ws)
    lp, anc = r.get("layer_pos") or {}, r.get("l1_anchor")
    check("a full print stores each rule's layer position under core/, held in this rules window", lp.get("core/[L1-Scope]", {}).get("at") == "full" and lp["core/[L1-Scope]"].get("shown") == anc and lp["core/[L1-Scope]"].get("hash"), lp)
    check("a rule with a brief that stays brief is at its brief layer", lp.get("core/[L1-Debug]", {}).get("at") == "brief", lp.get("core/[L1-Debug]"))
    check("the old separate list is gone", "l1_shown_full" not in r, sorted(r))
    out = run(ws)
    check("a compact turn leaves out the rules held under the current anchor", "[L1-Scope]" not in out and "unchanged standing rule" in out, out[-1500:])
    out = run(ws, "@L1_REFRESH test | High", "@LIST_DIR /")
    r = rec(ws)
    check("a refresh prints them again and holds them under the new anchor", "[L1-Scope]" in out and r["l1_anchor"] != anc and r["layer_pos"]["core/[L1-Scope]"]["shown"] == r["l1_anchor"], out[-800:])
    lst = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--rules"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=ENV).stdout.decode("utf-8", "replace")
    check("the user's --rules lists them, without the anchor", "[core/[L1-Scope]] alpha: at layer full; printed in full in this rules window" in lst and r["l1_anchor"] not in lst, lst[-1500:])
    print("core positions: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
