# /llm_harness/tests/role_test.py
"""Roles: workflow_commands.txt defines them (worker, advisor, leader); @ROLE list describes them; a session with none is a worker and its [L1-Role] says so and names the others; @ROLE <name> picks one once and the rules print then carries only that definition; a change is refused with the user's --session-role to send, which changes it; '@SPLIT <name> as <role>' gives a new session its role and enforces the role's limits; a stored 'guide' reads as advisor."""
import json, os, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
sys.path.insert(0, os.path.dirname(HARNESS))
import harness as hh  # noqa: E402

RESULTS = []
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "CLAUDE_CODE", "CODEX", "OPENCODE"))}


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def run(ws, session, *lines):
    text = "\n".join(["@WORKSPACE " + ws, "@SESSION %s | role test" % session] + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def reg(ws):
    with open(os.path.join(ws, ".llm_harness", "sessions.json"), encoding="utf-8") as f:
        return json.load(f)


def main():
    roles = {n: lim for n, lim, _ in hh.l1_roles()}
    check("workflow_commands.txt defines worker, advisor (one per project, docs/ only) and leader", list(roles) == ["worker", "advisor", "leader"] and "one per project" in roles["advisor"] and "docs/ only" in roles["advisor"], roles)
    check("a stored 'guide' reads as advisor, and no role is a worker", hh.session_role({"role": "guide"}) == "advisor" and hh.session_role({}) == "worker", "")
    ws = tempfile.mkdtemp(prefix="harness-role-")
    out = run(ws, "alpha", "@ROLE list")
    check("@ROLE list describes each role with its limits", "[ROLES]" in out and "advisor (one per project; docs/ only):" in out and "    leader (no files; without l1-debug, l1-script, l1-git gate):" in out, out[:2500])
    check("a session with no role is told it is a worker and which roles it may pick", "[L1-Role] you are a worker, the default" in out and "(advisor, leader)" in out, out[-3000:])
    out = run(ws, "alpha", "@ROLE leader")
    check("@ROLE picks a role", "[ROLE] alpha is now the leader" in out and reg(ws)["alpha"].get("role") == "leader", out[:1500])
    out = run(ws, "alpha", "@L1_REFRESH test | High", "@LIST_DIR /")
    check("the rules print then carries that role's definition, and no other's", "[L1-Role] you are the leader" in out and "you are a worker" not in out and "docs/ is yours" not in out, out[-3000:])
    out = run(ws, "alpha", "@ROLE advisor")
    check("changing a picked role is refused, with the user's command to send", "[ROLE REFUSED] alpha picked the leader role earlier" in out and "'@DESK --session-role alpha advisor'" in out and reg(ws)["alpha"]["role"] == "leader", out[:1500])
    cli = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--session-role", "alpha", "advisor"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=ENV).stdout.decode("utf-8", "replace")
    check("the user's --session-role changes it", "SESSION ROLE: alpha is now the advisor (it was the leader)" in cli and reg(ws)["alpha"]["role"] == "advisor", cli)
    bad = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--session-role", "alpha", "boss"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=ENV).stdout.decode("utf-8", "replace")
    check("an unknown role is refused with the roles there are", "usage:" in bad and "<worker|advisor|leader>" in bad and reg(ws)["alpha"]["role"] == "advisor", bad)
    out = run(ws, "alpha", "@SPLIT helper as leader | help with the swarm | | the swarm needs a leader; Decisions: none yet; Left: everything")
    check("@SPLIT <name> as <role> gives the new session its role", reg(ws).get("helper", {}).get("role") == "leader" and reg(ws)["helper"].get("unclaimed"), out[:2000])
    out = run(ws, "alpha", "@SPLIT second as advisor | plan | | another planner; Decisions: none yet; Left: everything")
    check("a split refuses a role whose limit another session holds", "[SESSION REFUSED] second was not created: alpha is already the project's advisor (one per project)" in out and "second" not in reg(ws), out[:2000])
    ws2 = tempfile.mkdtemp(prefix="harness-role-leader-")
    with open(os.path.join(ws2, "a.py"), "w") as f:
        f.write("x = 1\n")
    run(ws2, "coder", "@SCOPE code | a.py")
    out = run(ws2, "coder", "@ROLE leader")
    check("a session holding files cannot become the leader", "[ROLE REFUSED] coder holds files (/a.py), and the leader holds none" in out, out[:1500])
    run(ws2, "boss", "@ROLE leader")
    out = run(ws2, "boss", "@SCOPE fix | a.py")
    check("the leader claims no files, so it changes none", "claims no files, its workers change them" in out and not (reg(ws2)["boss"].get("scope") or {}).get("paths"), out[:1500])
    out = run(ws2, "coder", "@DELEGATE coder2 | a.py | x", "@DELEGATE boss | a.py | fix it")
    check("work cannot be handed to the leader", "[DELEGATE REFUSED] session boss is the leader, which holds no files" in out, out[:2000])
    out = run(ws2, "boss", "@L1_REFRESH test | High", "@LIST_DIR /")
    check("the leader's rules print leaves out the rules for changing work", "[L1-Role] you are the leader" in out and "\n[L1-Debug]" not in out and "\n[L1-Script]" not in out and "\n[L1-Scope]" in out, out[-3000:])
    print("roles: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
