# /llm_harness/tests/context_import_test.py
"""Context import test (docs/spec-context-format.md): in a fresh project with its own harness home, inbox and skill folders, the whole export imports back unchanged and writes nothing; a layered skill (the README's debugging rule) given with --dry-run writes nothing, then written as layers.json and a SKILL.md that passes the skill check, waits for approval, exports with the same rules and imports again unchanged; a new knowledge entry goes to the inbox and comes back unchanged, while one that changes a library entry under its id is refused; a changed core rule is refused, since core rules are edited in workflow_commands.txt; a file with an unknown signal and an exit to a missing layer writes nothing and exits 1."""
import json, os, shutil, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py"))
RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    " + str(detail)[-1500:])


def main():
    tmp = tempfile.mkdtemp(prefix="ctximp_")
    proj = os.path.join(tmp, "proj")
    os.makedirs(proj)
    env = dict(os.environ, LLM_HARNESS_HOME=os.path.join(tmp, "home"), LLM_HARNESS_KB_INBOX=os.path.join(tmp, "inbox"), LLM_HARNESS_PERSONAL_SKILLS=os.path.join(tmp, "personal"), LLM_HARNESS_SKILLS=os.path.join(tmp, "hskills"))

    def run(*args):
        p = subprocess.run([sys.executable, HARNESS] + list(args), cwd=proj, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=120)
        return p.returncode, p.stdout.decode("utf-8", "replace") + p.stderr.decode("utf-8", "replace")

    def put(name, data):
        path = os.path.join(tmp, name)
        with open(path, "w", encoding="utf-8") as f:
            json.dump(data, f)
        return path

    def export():
        rc, out = run("--context-export")
        return json.loads(out[:out.rindex("}") + 1])

    def written():
        return sorted(os.path.relpath(os.path.join(d, f), tmp) for d, _, fs in os.walk(tmp) for f in fs if not f.endswith(".json") or "skills" in d)

    try:
        doc = export()
        core = next(s for s in doc["skills"] if s["id"] == "core")
        check("the export of a fresh project carries the core rules and no problems", len(core["rules"]) > 10 and doc["problems"] == [], (len(core["rules"]), doc["problems"][:3]))
        before = written()
        rc, out = run("--context-import", put("all.json", doc))
        check("the whole export imports back unchanged and writes nothing", rc == 0 and "unchanged: core" in out and "wrote" not in out and "added" not in out and written() == before, out[-1500:])
        W = lambda w, go: {"when": {"words": w}, "go": go}
        skill = {"id": "debugging-ladder", "kind": "skill", "description": "Escalating debugging: fix directly, then a ledger and a test, then bring the system in", "tags": ["python"], "rules": [{"id": "debug", "layers": [
            {"id": "brief", "text": "Fix directly when the cause is proven.", "exits": [W("the same bug survives 2 fixes", "next")]},
            {"id": "ledger", "retain": True, "text": "Keep a bug ledger; write a test and iterate until it passes.", "exits": [W("the test passes but the same code in the system still fails", "next")]},
            {"id": "clash", "text": "Bring the system's surrounding features into the test one at a time until it fails.", "exits": [W("this shows the test itself was wrong", "back")]}],
            "exits": [W("the fix works in the system", "first")]}]}
        sp = put("skill.json", skill)
        folder = os.path.join(proj, ".agents", "skills", "debugging-ladder")
        rc, out = run("--context-import", sp, "--dry-run")
        check("--dry-run says what a layered skill would become and writes nothing", rc == 0 and "would write skill debugging-ladder" in out and not os.path.exists(folder), out[-800:])
        rc, out = run("--context-import", sp)
        check("a layered skill becomes a project skill folder with layers.json and a SKILL.md, waiting for the owner's approval", rc == 0 and os.path.isfile(os.path.join(folder, "layers.json")) and os.path.isfile(os.path.join(folder, "SKILL.md")) and "--skills approve debugging-ladder" in out, out[-800:])
        got = next((s for s in export()["skills"] if s["id"] == "debugging-ladder"), {})
        check("it exports back with the same rules, marked layered and unapproved, and its SKILL.md passes the skill check", got.get("rules") == skill["rules"] and got.get("layered") is True and got.get("approval") == "unapproved" and got.get("warnings") == [], got)
        rc, out = run("--context-import", sp)
        check("importing it again changes nothing", rc == 0 and "unchanged: skill debugging-ladder" in out, out[-800:])
        entry = {"tags": "go, json, high-confidence", "symptom": "a test symptom for the import", "trap": "a test trap", "fix": "a test fix", "observed": "tests/context_import_test.py, 2026-12-09", "variables": "none", "verified": "by this test"}
        kb = {"id": "knowledge-go", "kind": "knowledge", "tags": ["go"], "rules": [{"id": "go-import-test-entry", "data": entry, "layers": [{"id": "title", "text": "go-import-test-entry", "exits": [W("needed", "next")]}, {"id": "entry", "text": "the entry"}], "exits": [W("done", "first")]}]}
        rc, out = run("--context-import", put("kb.json", kb))
        inbox = os.path.join(tmp, "inbox", "go.txt")
        check("a new knowledge entry goes to the knowledge inbox", rc == 0 and os.path.isfile(inbox) and "## go-import-test-entry" in open(inbox, encoding="utf-8").read(), out[-800:])
        rc, out = run("--context-import", put("kb.json", kb))
        check("importing that entry again changes nothing", rc == 0 and "unchanged: knowledge go-import-test-entry" in out, out[-800:])
        kb["rules"][0]["data"] = dict(entry, fix="another fix")
        rc, out = run("--context-import", put("kb2.json", kb))
        check("an entry that changes a library entry under its id is refused, pointing to replaces", rc == 1 and "replaces: go-import-test-entry" in out, out[-800:])
        core["rules"][0]["layers"][-1]["text"] += " (changed)"
        rc, out = run("--context-import", put("core.json", core))
        check("a changed core rule is refused: core rules are edited in workflow_commands.txt", rc == 1 and "edited in workflow_commands.txt" in out and core["rules"][0]["id"] in out, out[-800:])
        bad = {"id": "bad-skill", "description": "x", "rules": [{"id": "r", "layers": [{"id": "a", "text": "A", "exits": [{"when": {"any": ["level_is_hard"]}, "go": "next"}]}, {"id": "b", "text": "B", "exits": [W("x", "nowhere")]}]}]}
        rc, out = run("--context-import", put("bad.json", bad))
        check("a file with an unknown signal and an exit to a missing layer writes nothing and exits 1", rc == 1 and "level_is_hard" in out and "nowhere" in out and "nothing was written" in out and not os.path.exists(os.path.join(proj, ".agents", "skills", "bad-skill")), out[-800:])
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
