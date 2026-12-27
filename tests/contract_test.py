# /llm_harness/tests/contract_test.py
"""Contracts (owner, 2026-12-15): an advisor's '@CONTRACT [standing] <globs> | <text>' binds every session holding files under those globs without the user's y, labelled with the advisor and never as the user's; a pin must lie inside the advisor's territory, tests/<p> allowed when src/<p> is; only an advisor sets one; only its advisor, the session that opened the work or the user closes one; a delivery contract outlives its advisor and closes when the opening session ends; standing ones are capped per glob and kept in the project memory; ids are never reused."""
import json, os, subprocess, sys, tempfile
from harness_source import project_dir
MEMORY_DIR = project_dir()

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "harness.py")
CMD = [sys.executable, HARNESS] if HARNESS.endswith(".py") else [HARNESS]
# Comment (decision): the Rust engine is tested by these suites too, where harness.py cannot be imported; the one check that calls it in-process is skipped there, since it lives on as the Rust test suite_ports::contract
hh = None
if HARNESS.endswith(".py"):
    sys.path.insert(0, os.path.dirname(HARNESS))
    try:
        import harness as hh  # noqa: E402
    except ImportError:
        hh = None

RESULTS = []
# Comment: the sessions here pick their roles with @ROLE and @SPLIT ... as, and a pick over the runner's stand-in LLM_HARNESS_ROLE is a change of role (PM-363), which waits for the user; so the stand-in is dropped
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_ROLE", "LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "CLAUDE_CODE", "CODEX", "OPENCODE"))}
BRIEF = "brief; Decisions: none yet; Left: all"


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-1500:].replace("\n", "\n    "))


def run(ws, session, *lines):
    text = "\n".join(["@WORKSPACE " + ws, "@SESSION %s | contract test" % session] + list(lines)) + "\n"
    p = subprocess.run(CMD, input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def load(path):
    try:
        with open(path, encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return {}


def main():
    if hh is None:
        print("SKIP a pin outside the territory is outside (in-process; the Rust test suite_ports::contract has it)")
    else:
      check("a pin outside the territory is outside, the tests twin of a src path is not, and an advisor of the whole project may pin anywhere",
          hh.contract_pin_outside(["tests/ui/x.py", "tests/api/y.py", "src/ui/a/**", "src/api/**"], ["src/ui/**"]) == ["tests/api/y.py", "src/api/**"] and hh.contract_pin_outside(["src/api/**"], []) == [], "")
    ws = tempfile.mkdtemp(prefix="harness-contract-")
    for p in ("src/ui/a.py", "src/api/b.py", "tests/ui/t.py"):
        os.makedirs(os.path.dirname(os.path.join(ws, p)), exist_ok=True)
        with open(os.path.join(ws, p), "w") as f:
            f.write("x = 1\n")
    run(ws, "root", "@ROLE leader", "@SCOPE work | src/ui/a.py, src/api/b.py, tests/ui/t.py")
    run(ws, "root", "@SPLIT ui-ba as ba on src/ui/** | settle the ui | | ba " + BRIEF)
    out = run(ws, "ui-ba", "@CONTRACT src/api/** | use REST")
    check("a pin outside the advisor's territory is refused", "[CONTRACT REFUSED] src/api/** lies outside this advisor's territory (src/ui/**)" in out, out[:2000])
    out = run(ws, "ui-ba", "@CONTRACT src/ui/**, tests/ui/** | buttons take their colours from theme.py")
    check("an advisor sets a delivery contract on its territory and the tests twin, without the user", "[CONTRACT SET] C001 (delivery)" in out and "closes when root ends" in out and "[DESK]" not in out, out[:2000])
    mem = lambda d: ".terminal-only" if os.path.isdir(os.path.join(d, ".terminal-only")) else MEMORY_DIR
    run(ws, "root", "@SPLIT ui-dev as developer | build the ui | src/ui/a.py | dev " + BRIEF)
    run(ws, "root", "@SPLIT ui-qa as qa | test the ui | tests/ui/t.py | qa " + BRIEF)
    out = run(ws, "ui-dev", "@LIST_DIR /")
    check("a worker holding covered files sees the contract, labelled as the advisor's and not the user's", "CONTRACT C001, set by advisor ui-ba, for src/ui/**, tests/ui/**: buttons take their colours from theme.py" in out and "set by an advisor, not by the user" in out, out[-3000:])
    out = run(ws, "ui-qa", "@LIST_DIR /")
    check("the qa holding the tests twin sees it too", "CONTRACT C001, set by advisor ui-ba" in out, out[-3000:])
    out = run(ws, "root", "@LIST_DIR /")
    check("a session whose files no pin covers does not see it", "CONTRACT C001" not in out, out[-3000:])
    out = run(ws, "ui-dev", "@CONTRACT src/ui/** | mine")
    check("only an advisor sets a contract", "[CONTRACT REFUSED] only an advisor sets a contract, and this session holds [worker]" in out, out[:2000])
    out = run(ws, "ui-dev", "@CONTRACT_CLOSE C001")
    check("a worker it binds cannot close it", "[CONTRACT REFUSED] C001 is ui-ba's" in out and "C001" in load(os.path.join(ws, mem(ws), "contracts.json")), out[:2000])
    out = run(ws, "ui-ba", "@CONTRACT standing src/ui/** | " + "x" * 700)
    check("a standing contract is set", "[CONTRACT SET] C002 (standing)" in out, out[:2000])
    out = run(ws, "ui-ba", "@CONTRACT standing src/ui/** | " + "y" * 200)
    check("standing contracts past the cap on a glob are refused", "[CONTRACT REFUSED] standing contracts on src/ui would hold 900 characters, past the cap of 800" in out, out[:2000])
    run(ws, "ui-ba", "@SESSION_END")
    out = run(ws, "ui-dev", "@LIST_DIR /")
    check("the delivery contract outlives its advisor, and says whom to ask instead", "set by advisor ui-ba (ended: ask root, then the user)" in out and "CONTRACT C001" in out, out[-3000:])
    out = run(ws, "root", "@SESSION_END")
    run(ws, "root", "@LIST_DIR /src")
    out = run(ws, "ui-dev", "@CONTRACTS")
    check("the delivery contract closes for good when the session that opened the work ends, even when a new session takes that name; the standing one stays", "CONTRACT C001" not in out and "CONTRACT C002" in out and "C001" not in load(os.path.join(ws, mem(ws), "contracts.json")), out[:2500])
    cli = subprocess.run(CMD + ["--workspace", ws, "--contract-close", "C002"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=ENV).stdout.decode("utf-8", "replace")
    out = run(ws, "ui-dev", "@CONTRACTS", "@LIST_DIR /src")
    check("the user closes any contract", "CONTRACT CLOSED BY THE USER: C002" in cli and "no open contracts" in out, cli + out[:1500])
    check("a closed contract's id is never given again", load(os.path.join(ws, mem(ws), "contracts_seq.json")).get("n") == 2, "")
    ws2 = tempfile.mkdtemp(prefix="harness-contract-git-")
    subprocess.run(["git", "init", "-q", ws2], stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    run(ws2, "root", "@ROLE leader", "@SPLIT ba as ba on src/** | x | | ba " + BRIEF)
    out = run(ws2, "ba", "@CONTRACT src/a/** | d1", "@CONTRACT standing src/b/** | s1")
    standing, delivery = load(os.path.join(ws2, mem(ws2), "contracts.json")), load(os.path.join(ws2, ".git", "terminal-only", "contracts.json"))
    check("in git a standing contract goes in the project memory and a delivery one stays on this machine", list(standing) == ["C002"] and list(delivery) == ["C001"], [standing, delivery, out[:1500]])
    print("contracts: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
