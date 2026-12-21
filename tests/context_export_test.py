# /llm_harness.swarm-readme-intro-integrate/tests/context_export_test.py
"""Context export test: --context-export prints Terminal-Only's standing rules, cases, advisory rules, knowledge and skills as layered rules (terminal-only-context/2, docs/spec-context-format.md): a brief is two layers opened and closed by its signals, a case opens from its trigger, an advisory rule waits for words or its signal, a knowledge entry is a title that opens; the shipped content has no problems, and a brief with no rule or a case with a missing parent is reported."""
import importlib.util, json, os, subprocess, sys

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    " + str(detail)[-1500:])


def main():
    p = subprocess.run([sys.executable, HARNESS, "--context-export"], stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=120)
    try:
        d = json.loads(p.stdout.decode("ascii"))
    except Exception as e:
        check("--context-export prints ASCII JSON", False, (e, p.stdout[:500], p.stderr[-800:]))
        sys.exit(1)
    check("--context-export prints ASCII JSON in the layered format", d.get("format") == "terminal-only-context/2" and p.returncode == 0, (p.returncode, d.get("problems")))
    check("the shipped content holds together: no problems", d["problems"] == [], d["problems"][:5])
    sk = dict((s["id"], s) for s in d["skills"])
    core = dict((r["id"], r) for r in sk["core"]["rules"])
    dbg = core.get("L1-Debug") or {}
    ly = dbg.get("layers") or [{}, {}]
    check("a rule with a brief is two layers: the brief, opened by its signals, and the full rule, which goes back to the brief once none holds", [l.get("id") for l in ly] == ["brief", "full"] and "failed-code" in ly[0]["exits"][0]["when"]["any"] and ly[0]["exits"][0]["go"] == "next" and ly[1]["exits"][0] == {"when": {"none": ly[0]["exits"][0]["when"]["any"]}, "go": "first"} and len(ly[1]["text"]) > len(ly[0]["text"]), dbg)
    check("a rule for one audience says so, and a rule with no brief is one layer", core.get("L1-Harness@agent", {}).get("for") == ["agent"] and [l["id"] for l in core["L1-Scope"]["layers"]] == ["full"], list(core)[:20])
    adv = core.get("case:advisor") or {}
    al = dict((l["id"], l) for l in adv.get("layers") or [])
    check("a case opens from its trigger, keeps its text while a sub-case opens, and a sub-case goes back", al.get("trigger", {}).get("text") == "" and "words" in al["trigger"]["exits"][0]["when"] and al.get("open", {}).get("retain") is True and any(e["go"] == "advisor-start" for e in al["open"]["exits"]) and al.get("advisor-start", {}).get("exits", [{}])[-1].get("go") == "back", adv)
    st, hs = core.get("R-install-stale") or {}, core.get("R-handshake") or {}
    check("an advisory rule waits for its signal or for words the AI reports", st.get("layers", [{}])[0].get("exits") == [{"when": {"any": ["install-stale"]}, "go": "next"}] and "words" in hs["layers"][0]["exits"][0]["when"], (st, hs))
    kg = dict((r["id"], r) for r in sk.get("knowledge-go", {}).get("rules") or [])
    e = kg.get("go-json-any-slice-type-assertion") or {}
    check("a knowledge entry is a title that opens into the whole entry, keeping its fields and file", [l["id"] for l in e.get("layers", [])] == ["title", "entry"] and e.get("source") == "go.txt" and e.get("data", {}).get("fix"), e)
    check("the registered signals are listed with their meaning", any(s["name"] == "failed-code" and s["meaning"] for s in d["signals"]))
    check("the official tags are listed with their kind and other names", any(t["name"] == "python" and t["kind"] == "stack" and "py" in t["other_names"] for t in d["tags"]))
    spec = importlib.util.spec_from_file_location("hh_ctx", HARNESS)
    hh = importlib.util.module_from_spec(spec)
    try:
        spec.loader.exec_module(hh)
    except ImportError:
        hh = None
        print("SKIP context_export in-process check (the Rust test suite_ports::context_export_problems has it)")
    if hh is not None:
        bad = "- **L1 Rule - `[L1-A]`:** `full a`\n- **L1 Brief - `[L1-B]` (failed):** `brief b`\n- **L1 Case - `[c1]` (nope) when x happens:** `do y`\n"
        got = hh.layers_core(bad)[1]
        check("a brief with no rule and a case with a missing parent are reported", any("brief L1-B" in g for g in got) and any("c1" in g and "nope" in g for g in got), got)
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
