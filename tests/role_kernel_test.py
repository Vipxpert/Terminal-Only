# /llm_harness/tests/role_kernel_test.py
"""3-primitive role-set (worker, advisor, leader) and 2-scope (worker_scope, advisor_scope) kernel tests."""
import json
from harness_source import project_dir
MEMORY_DIR = project_dir()
import os
import subprocess
import sys
import tempfile

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(REPO_ROOT, "harness.py")
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1200:].replace("\n", "\n    "))


def run(ws, session, *lines):
    text = "\n".join(["@WORKSPACE " + ws, "@SESSION %s | kernel test" % session] + list(lines)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def owner(ws, session, role):
    """The owner's own command: --session-role <session> <role>. A chat's @ROLE keeps the privileges it holds, and only the owner narrows them (owner, settled 2026-12-24, PM-416)."""
    run(ws, session, "@LIST_DIR /")
    return subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--session-role", session, role], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL, timeout=60, env=ENV).stdout.decode("utf-8", "replace")


def reg(ws):
    with open(os.path.join(ws, MEMORY_DIR, "sessions.json"), encoding="utf-8") as f:
        return json.load(f)


def main():
    ws = tempfile.mkdtemp(prefix="harness-role-kernel-")
    for p, body in (("src/a.py", "x = 1\n"), ("docs/plan.md", "# plan\n"), ("tests/t_test.py", "assert True\n")):
        full = os.path.join(ws, p)
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, "w", encoding="utf-8") as f:
            f.write(body)

    # 1. Default root session holds [worker, advisor], shown in THIS SESSION, can edit code and set @CONTRACT.
    out = run(ws, "root", "@SCOPE work | src/a.py", "@CONTRACT src/a.py | keep x positive")
    check("default root session holds [worker, advisor] and shows roles in THIS SESSION",
          "may: worker, advisor" in out and "[L1-Role] default role set [worker+advisor]" in out, out[-2500:])
    check("default root [worker, advisor] can claim code and set @CONTRACT",
          "[SCOPE] root scope set" in out and "[CONTRACT SET] C001" in out, out[:2000])

    # 2. Pure advisor has zero file writes, can probe, and can set @CONTRACT.
    out = run(ws, "adv", "@ROLE advisor")
    check("pure advisor picks [advisor]", "[ROLE] adv now holds [advisor]" in out and reg(ws)["adv"].get("roles") == ["advisor"], out[:1500])
    out = run(ws, "adv", "@SCOPE docs | docs/plan.md")
    check("pure advisor cannot claim or write even docs/", "[REFUSED]" in out and "claims no files" in out, out[:1500])
    out = run(ws, "adv", "@PROBE /src/a.py | Lines | 1-5", "@CONTRACT src/a.py | advisor invariant")
    check("pure advisor can read/probe and set @CONTRACT", "x = 1" in out and "[CONTRACT SET] C002" in out, out[:2000])

    # 3. Existing unlabeled session (root) automatically aligns to true pure [worker] once an explicit advisor owns its territory.
    out = run(ws, "root", "@CONTRACT src/a.py | worker try")
    check("unlabeled session aligns to pure [worker] under explicit advisor and cannot set @CONTRACT",
          "may: worker |" in out and "[CONTRACT REFUSED]" in out and "no advisor_scope" in out, out[:2500])

    # 4. Pure leader cannot write files AND cannot read/probe files.
    out = run(ws, "boss", "@ROLE leader")
    check("pure leader picks [leader]", "[ROLE] boss now holds [leader]" in out and reg(ws)["boss"].get("roles") == ["leader"], out[:1500])
    out = run(ws, "boss", "@PROBE /src/a.py | Lines | 1-5")
    check("pure leader is refused file reads (@PROBE)", "[REFUSED] pure leader cannot read project files" in out and "x = 1" not in out, out[:1500])
    out = run(ws, "boss", "@SCOPE boss | src/a.py")
    check("pure leader is refused file writes (@SCOPE)", "[REFUSED]" in out and "claims no files" in out, out[:1500])

    # 5. Functional leader+advisor (or pm lens) CAN read/probe files, CANNOT write files.
    cli = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--session-role", "boss", "leader+advisor"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=ENV).stdout.decode("utf-8", "replace")
    # Note: adv already holds whole-project advisor, so test leader+advisor in a fresh workspace without a whole-project advisor.
    ws2 = tempfile.mkdtemp(prefix="harness-role-kernel2-")
    for p, body in (("src/a.py", "x = 1\n"), ("docs/plan.md", "# plan\n"), ("tests/t_test.py", "assert True\n")):
        full = os.path.join(ws2, p)
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, "w", encoding="utf-8") as f:
            f.write(body)
    out = run(ws2, "pmc", "@ROLE pm")
    check("a chat's own '@ROLE pm' picks the role and keeps the privileges it holds", "[ROLE] pmc picked the role pm" in out and "privileges stay as they were" in out and reg(ws2)["pmc"].get("roles") in (None, ["worker", "advisor"]), (out[:1500], reg(ws2).get("pmc")))
    out = owner(ws2, "pm1", "pm")
    check("the owner's --session-role pm narrows the session to [leader+advisor]", "pm1 now holds [leader+advisor]" in out and reg(ws2)["pm1"].get("roles") == ["leader", "advisor"], (out[:1500], reg(ws2).get("pm1")))
    out = run(ws2, "pm1", "@PROBE /src/a.py | Lines | 1-5")
    check("leader+advisor CAN read/probe files", "x = 1" in out and "pure leader cannot read" not in out, out[:1500])
    out = run(ws2, "pm1", "@SCOPE pm | docs/plan.md")
    check("leader+advisor still has zero file writes", "[REFUSED]" in out and "claims no files" in out, out[:1500])

    # 5b. Watch-only pm does NOT block ba/architect or downgrade default [worker, advisor], and cannot set @CONTRACT.
    out = run(ws2, "pm1", "@CONTRACT src/a.py | pm try")
    check("watch-only pm cannot set @CONTRACT", "[CONTRACT REFUSED]" in out, out[:1500])
    out = run(ws2, "dev2", "@SCOPE work | src/a.py")
    check("watch-only pm does NOT downgrade default [worker, advisor] session", "may: worker, advisor" in out, out[-2500:])
    out = run(ws2, "pm1", "@L1_REFRESH test | High")
    check("pm keeps [L1-Compaction] while shedding [L1-Debug] and [L1-Script]",
          "[L1-Compaction]" in out and "\n[L1-Debug]" not in out and "\n[L1-Script]" not in out, out[-4000:])
    out = run(ws, "boss", "@L1_REFRESH test | High")
    check("pure leader keeps [L1-Compaction] while shedding [L1-Script]",
          "[L1-Compaction]" in out and "\n[L1-Script]" not in out, out[-4000:])
    out = run(ws, "adv", "@L1_REFRESH test | High")
    check("pure advisor sheds [L1-Debug] and [L1-Git Gate] while keeping [L1-Compaction]",
          "[L1-Compaction]" in out and "\n[L1-Debug]" not in out and "\n[L1-Git Gate]" not in out, out[-4000:])

    # 6. Narrowed doc sub-scopes + ba/architect coexistence + qa watch-only contracts + preemptive scope + tree-sync exemption.
    ws3 = tempfile.mkdtemp(prefix="harness-role-kernel3-")
    for p, body in (
        ("src/ui/a.py", "x = 1\n"),
        ("docs/specs/ui.md", "# spec\n"),
        ("docs/prototypes/ui.html", "<h1>ui</h1>\n"),
        ("docs/trees/tree_master.txt", "/proj\n|-- src/\n"),
        ("docs/plan.md", "# plan\n"),
        ("tests/t_test.py", "assert True\n"),
    ):
        full = os.path.join(ws3, p)
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, "w", encoding="utf-8") as f:
            f.write(body)
    # Comment: the limits themselves, reached the way the owner sets them now: --session-role <session> ba narrows the privileges; a chat cannot widen them back
    # Comment: ba0 gets a territory beside ba1's (src/api/** next to src/ui/**): a whole-project ba would rightly refuse ba1 (one advisor per territory), checked on its own in ws5 below
    out = owner(ws3, "ba0", "ba on src/api/**")
    check("the owner's --session-role ba narrows to [advisor+worker] limited to docs/prototypes/, docs/specs/", reg(ws3)["ba0"].get("roles") == ["advisor", "worker"] and reg(ws3)["ba0"].get("worker_limit") == ["docs/prototypes/", "docs/specs/"], (out[:1200], reg(ws3).get("ba0")))
    out = run(ws3, "ba0", "@SCOPE code | src/ui/a.py")
    check("a ba the owner narrowed is refused code", "[REFUSED]" in out and "docs/prototypes/, docs/specs/" in out and "[SCOPE] ba0 scope set" not in out, out[:1500])
    out = run(ws3, "ba0", "@ROLE developer")
    check("and cannot widen its own privileges by picking another role", "[ROLE REFUSED]" in out and reg(ws3)["ba0"].get("worker_limit") == ["docs/prototypes/", "docs/specs/"], (out[:1500], reg(ws3).get("ba0")))
    # Comment: an advisor's territory ('on <globs>') was a chat's '@ROLE ba on src/ui/**'; the owner's --session-role must reach it too (PM-416: no owner way left is a fault, not a test to drop)
    out = owner(ws3, "ba1", "ba on src/ui/**")
    check("ba lens expands to [advisor+worker] with narrowed docs/prototypes/, docs/specs/ limit",
          reg(ws3)["ba1"].get("roles") == ["advisor", "worker"] and reg(ws3)["ba1"].get("worker_limit") == ["docs/prototypes/", "docs/specs/"] and reg(ws3)["ba1"].get("advisor_domain") == "ba", (out[:1500], reg(ws3).get("ba1")))
    out = run(ws3, "ba1", "@SCOPE spec | docs/specs/ui.md", "@CONTRACT src/ui/** | keep ui responsive")
    check("ba claims docs/specs/ and sets behavioral @CONTRACT on src/ui/**", "[SCOPE] ba1 scope set" in out and "[CONTRACT SET] C001" in out, out[:2000])
    out = run(ws3, "ba0", "@SCOPE tree | docs/trees/tree_master.txt")
    check("ba cannot claim docs/trees/tree_master.txt", "[REFUSED]" in out and "docs/prototypes/, docs/specs/" in out, out[:1500])

    # Architect coexists with BA on overlapping src/ui/** territory, owns docs/trees/ and docs/plan.md.
    out = owner(ws3, "arch1", "architect on src/ui/**")
    check("architect coexists with ba on overlapping src/ui/** territory",
          "arch1 now holds [advisor+worker]" in out and reg(ws3)["arch1"].get("advisor_domain") == "architect" and reg(ws3)["arch1"].get("worker_limit") == ["docs/trees/", "docs/plan.md"], out[:1500])
    out = owner(ws3, "ba2", "ba on src/ui/**")
    check("second ba on overlapping src/ui/** is still refused", "ba1 is already the advisor" in out and reg(ws3)["ba2"].get("advisor_domain") != "ba", (out[:1500], reg(ws3).get("ba2")))

    # QA is watch-only on src/ui/**: sees BA's @CONTRACT on src/ui/**, cannot set @CONTRACT, claims non-existent tests/new_suite/invite_test.py preemptively, and gets no TREE SYNC REMINDER.
    out = owner(ws3, "qa0", "qa")
    check("the owner's --session-role qa makes a watch-only advisor limited to tests/, docs/debug/", reg(ws3)["qa0"].get("advisor_watch") is True and reg(ws3)["qa0"].get("worker_limit") == ["tests/", "docs/debug/"], (out[:1200], reg(ws3).get("qa0")))
    out = owner(ws3, "qa1", "qa on src/ui/**")
    out += run(ws3, "qa1", "@LIST_DIR /")
    check("qa lens is watch-only on src/ui/** and sees BA contract",
          reg(ws3)["qa1"].get("advisor_watch") is True and reg(ws3)["qa1"].get("worker_limit") == ["tests/", "docs/debug/"] and "CONTRACT C001" in out, out[-3000:])
    out = run(ws3, "qa0", "@CONTRACT src/ui/** | qa try")
    check("watch-only qa cannot set @CONTRACT", "[CONTRACT REFUSED]" in out, out[:1500])
    out2 = run(ws3, "qa0", "@SCOPE new tests | tests/new_suite/invite_test.py", "@NEW_FILE /tests/new_suite/invite_test.py", "def test_invite():\n    assert True", "@END_NEW_FILE")
    check("qa preemptively claims non-existent subfolder and gets no TREE SYNC REMINDER",
          "[SCOPE] qa0 scope set" in out2 and "TREE SYNC REMINDER" not in out2 and os.path.isfile(os.path.join(ws3, "tests", "new_suite", "invite_test.py")), out2[:2500])
    out3 = run(ws3, "qa0", "@SCOPE code | src/ui/a.py")
    check("qa is refused src/", "[REFUSED]" in out3 and "tests/, docs/debug/" in out3, out3[:1500])

    ws5 = tempfile.mkdtemp(prefix="harness-role-kernel5-")
    owner(ws5, "whole", "ba")
    out = owner(ws5, "part", "ba on src/ui/**")
    check("a ba of the whole project refuses a second ba on part of it (one advisor per territory)", "already the advisor" in out and reg(ws5)["part"].get("advisor_domain") != "ba", (out[:1200], reg(ws5).get("part")))

    # 7. Manual chat in-script @ROLE change confirmed interactively at the terminal (N015/N031 parity): the question is answered at a pseudo-terminal as a person does.
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    import tty_answer as T
    ws4 = tempfile.mkdtemp(prefix="harness-role-manual-")
    run(ws4, "proj-advisor", "@LIST_DIR /")
    # Comment: the session starts as a plain advisor; its record is set in the registry file, as an earlier @ROLE advisor would have left it
    sessions = reg(ws4)
    # Comment: with a role picked (job), '@ROLE ba' is a change, which is the user's and asked at the terminal; a first pick asks nothing
    sessions["proj-advisor"].update(role="advisor", roles=["advisor"], job="developer")
    with open(os.path.join(ws4, MEMORY_DIR, "sessions.json"), "w", encoding="utf-8") as f:
        json.dump(sessions, f)
    script = ("@WORKSPACE %s\n@SESSION proj-advisor | kernel test\n@ROLE ba\n" % ws4).encode("utf-8")
    no = T.at_terminal([sys.executable, HARNESS], script, [("or type n to keep", "n")], ENV)
    name = "manual chat @ROLE change refused when user answers n at terminal"
    if T.typed(no, name):
        check(name, no.done and "you answered no" in no.out and reg(ws4)["proj-advisor"].get("job") == "developer" and reg(ws4)["proj-advisor"]["roles"] == ["advisor"], (no.out[-1500:], reg(ws4).get("proj-advisor")))
    # Comment (constraint): the same script text again is taken as a replay ('This script already ran'), so the y run sends a script of its own
    yes = T.at_terminal([sys.executable, HARNESS], script + b"@LIST_DIR /\n", [("or type n to keep", "y")], ENV)
    r4 = reg(ws4)["proj-advisor"]
    check("manual chat @ROLE ba confirmed with y at the terminal changes the role from developer to ba in-script",
          yes.done and r4.get("job") == "ba", (yes.done, yes.out[-1200:], r4))

    # 8. @SCOPE_END + @ROLE in the same script runs @SCOPE_END first so releasing files and switching to a narrower/no-files role works in one step.
    out_sr = run(ws3, "release-and-lead", "@SCOPE temp | src/ui/a.py")
    out_sr2 = run(ws3, "release-and-lead", "@SCOPE_END", "@ROLE leader")
    check("@SCOPE_END + @ROLE leader in one script releases scope first and succeeds",
          "[SCOPE] release-and-lead scope released" in out_sr2 and "[ROLE] release-and-lead now holds [leader]" in out_sr2 and reg(ws3)["release-and-lead"].get("roles") == ["leader"], out_sr2[:2000])

    print("role kernel: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
