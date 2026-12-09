# /llm_harness/tests/context_export_test.py
"""Context export test: --context-export prints Terminal-Only's rules, briefs, cases, expandable rules, knowledge, skills and tags as JSON in the shape docs/spec-context-format.md describes, the shipped rules hold together (no problems), and a brief with no rule or a case with a missing parent is reported."""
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
    check("--context-export prints ASCII JSON with the format name", d.get("format") == "terminal-only-context/1" and p.returncode == 0, (p.returncode, d.get("problems")))
    check("the shipped rules hold together: no problems", d["problems"] == [], d["problems"])
    dbg = [r for r in d["rules"] if r["id"] == "L1-Debug"]
    check("a rule carries its brief and the signals that expand it", dbg and dbg[0]["brief"] and "failed-code" in dbg[0]["expand_when"] and len(dbg[0]["text"]) > len(dbg[0]["brief"]), dbg)
    check("a rule written for one audience says so", any(r["id"] == "L1-Harness" and r["for"] == "agent" for r in d["rules"]) and any(r["for"] == "always" for r in d["rules"]))
    ids = set(c["id"] for c in d["cases"])
    check("cases nest by parent, top cases have none", any(c["parent"] is None for c in d["cases"]) and all(c["parent"] in ids for c in d["cases"] if c["parent"]) and all(c["trigger"] for c in d["cases"]), d["cases"][:3])
    check("expandable rules carry their signals", any(e["id"] == "R-install-stale" and "install-stale" in e["signals"] for e in d["expandable"]), d["expandable"][:3])
    go = [k for k in d["knowledge"] if k["id"] == "go-json-any-slice-type-assertion"]
    check("knowledge entries carry their fields and the file they live in", go and go[0]["source"] == "go.txt" and go[0]["symptom"] and go[0]["trap"] and go[0]["fix"], go)
    check("the official tags are listed with their kind and other names", any(t["name"] == "python" and t["kind"] == "stack" and "py" in t["other_names"] for t in d["tags"]))
    check("skills are a list", isinstance(d["skills"], list))
    spec = importlib.util.spec_from_file_location("hh_ctx", HARNESS)
    hh = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(hh)
    bad = "- **L1 Rule - `[L1-A]`:** `full a`\n- **L1 Brief - `[L1-B]` (failed):** `brief b`\n- **L1 Case - `[c1]` (nope) when x happens:** `do y`\n"
    got = hh.context_export(bad)["problems"]
    check("a brief with no rule and a case with a missing parent are reported", any("brief L1-B" in g for g in got) and any("c1" in g and "nope" in g for g in got), got)
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
