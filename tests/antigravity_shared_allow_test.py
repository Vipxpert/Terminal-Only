# /llm_harness/tests/antigravity_shared_allow_test.py
"""Setup puts the harness folder's Allow rule in the Antigravity app's shared config.json (userSettings.globalPermissionGrants.allow) as well as the CLI's settings.json, keeps the rest of the file, adds it once, removes it on uninstall, and leaves a missing config.json alone."""
import importlib.util, json, os, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
spec = importlib.util.spec_from_file_location("agi", os.path.join(ROOT, "adapters", "antigravity", "install_antigravity_hooks.py"))
agi = importlib.util.module_from_spec(spec)
spec.loader.exec_module(agi)

RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    " + str(detail)[:800])


tmp = tempfile.mkdtemp(prefix="agyallow-")
cfg = os.path.join(tmp, "config.json")
rule = "write_file(C:/Users/x/.llm_harness)"
check("no config.json: nothing written", agi.shared_allow(cfg, rule) == "" and not os.path.exists(cfg))
with open(cfg, "w") as f:
    json.dump({"theme": "dark", "userSettings": {"other": 1, "globalPermissionGrants": {"allow": ["command(git)"], "deny": ["command(rm -rf)"]}}}, f)
agi.shared_allow(cfg, rule)
agi.shared_allow(cfg, rule)
d = json.load(open(cfg))
g = d["userSettings"]["globalPermissionGrants"]
check("the rule is added once, next to the user's own", g["allow"] == ["command(git)", rule], g)
check("the rest of the file is kept", d["theme"] == "dark" and d["userSettings"]["other"] == 1 and g["deny"] == ["command(rm -rf)"], d)
agi.shared_allow(cfg, rule, remove=True)
check("uninstall removes only the rule", json.load(open(cfg))["userSettings"]["globalPermissionGrants"]["allow"] == ["command(git)"])
cli = os.path.join(tmp, "settings.json")
agi.cli_allow(cli, rule)
check("the CLI's settings.json still gets permissions.allow", json.load(open(cli))["permissions"]["allow"] == [rule])
hh = None
if os.name == "nt":
    try:
        sys.path.insert(0, ROOT)
        import harness as hh
        names = [rel for _, rel in hh.install_shipped(ROOT)]
        check("setup's change check covers the Antigravity and Codex installers", "install_antigravity_hooks.py" in names and "install_codex_hooks.py" in names, names[-12:])
    except (ImportError, FileNotFoundError):
        hh = None
        print("SKIP antigravity in-process harness checks (the Rust test suite_ports_skills::antigravity_shared_allow_suite has these checks)")
proj = os.path.join(tmp, "proj")
os.makedirs(os.path.join(proj, ".git"))
check("a git project gets its .git/terminal-only rule", agi.state_rule(proj) == "write_file(%s/.git/terminal-only)" % proj.replace("\\", "/"), agi.state_rule(proj))
check("a folder without .git gets none", agi.state_rule(tmp) == "")
check("a project on a local drive gets the one rule", agi.state_rules(proj) == [agi.state_rule(proj)], agi.state_rules(proj))
os.makedirs(os.path.join(proj, ".git", "llm_harness"))
check("a state folder that still has its old name keeps a rule of its own", agi.state_rules(proj) == [agi.state_rule(proj), agi.state_rule(proj).replace("terminal-only", "llm_harness")], agi.state_rules(proj))
os.rmdir(os.path.join(proj, ".git", "llm_harness"))
keys = ("userSettings", "globalPermissionGrants")
agi.shared_allow(cfg, "write_file(E:/a/.git/llm_harness)")
agi.shared_allow(cfg, "write_file(E:/b/.git/llm_harness)")
agi.shared_allow(cfg, "write_file(E:/b/.git/terminal-only)")
first = agi.renamed_rules(cfg, keys, "app")
second = agi.renamed_rules(cfg, keys, "app")
g = json.load(open(cfg))["userSettings"]["globalPermissionGrants"]["allow"]
check("setup gives a project whose state folder has a rule under its old name the rule for the new one, once", len(first) == 1 and second == [] and sorted(g) == sorted(["command(git)"] + ["write_file(E:/%s/.git/%s)" % (p, n) for p in "ab" for n in ("llm_harness", "terminal-only")]), (first, second, g))
check("a missing or odd settings file gives none", agi.renamed_rules(os.path.join(tmp, "none.json"), keys, "app") == [] and agi.renamed_rules(cli, keys, "app") == [])
if os.name != "nt":
    real, network = os.path.realpath, "/" + os.path.realpath(proj)
    os.path.realpath = lambda p: network if p == proj else real(p)
    rules = agi.state_rules(proj)
    os.path.realpath = real
    check("a project on a mapped drive gets a rule for its network path too", rules == [agi.state_rule(proj), "write_file(%s/.git/terminal-only)" % network], rules)
if os.name == "nt" and hh is not None:
    import time as _t
    t0, msg = _t.time(), ""
    try:
        with hh.file_lock(tmp):
            pass
    except RuntimeError as e:
        msg = str(e)
    check("a lock the system refuses to open says so at once, not 'another run holds it'", "may not write its state folder" in msg and _t.time() - t0 < 5, msg)
print("antigravity shared allow: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
