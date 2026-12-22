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
          "roles: worker, advisor" in out and "[L1-Role] default role set [worker+advisor]" in out, out[-2500:])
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
          "roles: worker |" in out and "[CONTRACT REFUSED]" in out and "no advisor_scope" in out, out[:2500])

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
    out = run(ws2, "pm1", "@ROLE pm")
    check("pm lens expands to [leader+advisor]", "[ROLE] pm1 now holds [leader+advisor]" in out and reg(ws2)["pm1"].get("roles") == ["leader", "advisor"], out[:1500])
    out = run(ws2, "pm1", "@PROBE /src/a.py | Lines | 1-5")
    check("leader+advisor CAN read/probe files", "x = 1" in out and "pure leader cannot read" not in out, out[:1500])
    out = run(ws2, "pm1", "@SCOPE pm | docs/plan.md")
    check("leader+advisor still has zero file writes", "[REFUSED]" in out and "claims no files" in out, out[:1500])

    # 5b. Watch-only pm does NOT block ba/architect or downgrade default [worker, advisor], and cannot set @CONTRACT.
    out = run(ws2, "pm1", "@CONTRACT src/a.py | pm try")
    check("watch-only pm cannot set @CONTRACT", "[CONTRACT REFUSED]" in out, out[:1500])
    out = run(ws2, "dev2", "@SCOPE work | src/a.py")
    check("watch-only pm does NOT downgrade default [worker, advisor] session", "roles: worker, advisor" in out, out[-2500:])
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
    out = run(ws3, "ba1", "@ROLE ba on src/ui/**")
    check("ba lens expands to [advisor+worker] with narrowed docs/prototypes/, docs/specs/ limit",
          reg(ws3)["ba1"].get("roles") == ["advisor", "worker"] and reg(ws3)["ba1"].get("worker_limit") == ["docs/prototypes/", "docs/specs/"] and reg(ws3)["ba1"].get("advisor_domain") == "ba", out[:1500])
    out = run(ws3, "ba1", "@SCOPE spec | docs/specs/ui.md", "@CONTRACT src/ui/** | keep ui responsive")
    check("ba claims docs/specs/ and sets behavioral @CONTRACT on src/ui/**", "[SCOPE] ba1 scope set" in out and "[CONTRACT SET] C001" in out, out[:2000])
    out = run(ws3, "ba1", "@SCOPE tree | docs/trees/tree_master.txt")
    check("ba cannot claim docs/trees/tree_master.txt", "[REFUSED]" in out and "docs/prototypes/, docs/specs/" in out, out[:1500])

    # Architect coexists with BA on overlapping src/ui/** territory, owns docs/trees/ and docs/plan.md.
    out = run(ws3, "arch1", "@ROLE architect on src/ui/**")
    check("architect coexists with ba on overlapping src/ui/** territory",
          "[ROLE] arch1 now holds [advisor+worker]" in out and reg(ws3)["arch1"].get("advisor_domain") == "architect" and reg(ws3)["arch1"].get("worker_limit") == ["docs/trees/", "docs/plan.md"], out[:1500])
    out = run(ws3, "ba2", "@ROLE ba on src/ui/**")
    check("second ba on overlapping src/ui/** is still refused", "[ROLE REFUSED]" in out and "ba1 is already the advisor" in out, out[:1500])

    # QA is watch-only on src/ui/**: sees BA's @CONTRACT on src/ui/**, cannot set @CONTRACT, claims non-existent tests/new_suite/invite_test.py preemptively, and gets no TREE SYNC REMINDER.
    out = run(ws3, "qa1", "@ROLE qa on src/ui/**")
    check("qa lens is watch-only on src/ui/** and sees BA contract",
          reg(ws3)["qa1"].get("advisor_watch") is True and reg(ws3)["qa1"].get("worker_limit") == ["tests/", "docs/debug/"] and "CONTRACT C001" in out, out[-3000:])
    out = run(ws3, "qa1", "@CONTRACT src/ui/** | qa try")
    check("watch-only qa cannot set @CONTRACT", "[CONTRACT REFUSED]" in out, out[:1500])
    out2 = run(ws3, "qa1", "@SCOPE new tests | tests/new_suite/invite_test.py", "@NEW_FILE /tests/new_suite/invite_test.py", "def test_invite():\n    assert True", "@END_NEW_FILE")
    check("qa preemptively claims non-existent subfolder and gets no TREE SYNC REMINDER",
          "[SCOPE] qa1 scope set" in out2 and "TREE SYNC REMINDER" not in out2 and os.path.isfile(os.path.join(ws3, "tests", "new_suite", "invite_test.py")), out2[:2500])
    out3 = run(ws3, "qa1", "@SCOPE code | src/ui/a.py")
    check("qa is refused src/", "[REFUSED]" in out3 and "tests/, docs/debug/" in out3, out3[:1500])

    # 7. Manual chat in-script @ROLE change confirmed interactively at the terminal (N015/N031 parity).
    sys.path.insert(0, os.path.dirname(HARNESS))
    import harness as hh
    import contextlib, io
    ws4 = tempfile.mkdtemp(prefix="harness-role-manual-")
    old_cwd = os.getcwd()
    try:
        os.chdir(ws4)
        hh.MODE = "nogit"
        hh.GIT_DIR = None
        os.makedirs(hh.HARNESS_DIR, exist_ok=True)
        hh.save_json(hh.sessions_path(), {"proj-advisor": {"aim": "advise", "role": "advisor", "roles": ["advisor"]}})
        old_ask, old_agent = hh.ask_console, hh.agent_mode
        hh.agent_mode = lambda: False
        try:
            hh.ask_console = lambda prompt: "n"
            buf_no = io.StringIO()
            with contextlib.redirect_stdout(buf_no):
                hh.role_directive({"session": "proj-advisor", "role": "ba"})
            check("manual chat @ROLE change refused when user answers n at terminal",
                  "you answered no" in buf_no.getvalue() and hh.load_json(hh.sessions_path(), {})["proj-advisor"]["roles"] == ["advisor"], buf_no.getvalue())

            hh.ask_console = lambda prompt: "y"
            buf_yes = io.StringIO()
            with contextlib.redirect_stdout(buf_yes):
                hh.role_directive({"session": "proj-advisor", "role": "ba"})
            r4 = hh.load_json(hh.sessions_path(), {})["proj-advisor"]
            check("manual chat @ROLE ba confirmed with y switches advisor -> ba in-script",
                  "changed from [advisor]" in buf_yes.getvalue() and r4.get("roles") == ["advisor", "worker"] and r4.get("lens") == "ba" and r4.get("worker_limit") == ["docs/prototypes/", "docs/specs/"], (buf_yes.getvalue(), r4))
        finally:
            hh.ask_console, hh.agent_mode = old_ask, old_agent
    finally:
        os.chdir(old_cwd)

    # 8. @SCOPE_END + @ROLE in the same script runs @SCOPE_END first so releasing files and switching to a narrower/no-files role works in one step.
    out_sr = run(ws3, "release-and-lead", "@SCOPE temp | src/ui/a.py")
    out_sr2 = run(ws3, "release-and-lead", "@SCOPE_END", "@ROLE leader")
    check("@SCOPE_END + @ROLE leader in one script releases scope first and succeeds",
          "[SCOPE] release-and-lead scope released" in out_sr2 and "[ROLE] release-and-lead now holds [leader]" in out_sr2 and reg(ws3)["release-and-lead"].get("roles") == ["leader"], out_sr2[:2000])

    print("role kernel: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
