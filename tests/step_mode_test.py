# /llm_harness/tests/step_mode_test.py
"""Step mode: by default the rules tell the AI to go on through the backlog by itself ([L1-Pace] for nostep) and stop only for the user's decisions; the user's --step on (kept per project on this machine) swaps in the stop-after-each-request rule, off swaps it back, and a script cannot switch it."""
import os, re, subprocess, sys, tempfile

HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []
ENV = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "CLAUDE_CODE", "CODEX", "OPENCODE"))}


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def run(ws, title, *extra):
    # Comment (order): @L1_REFRESH prints every standing rule in full, so each check sees the pace rule that applies now rather than a compact line
    text = "\n".join(["@SCRIPT [C: %s]" % title, "@WORKSPACE " + ws, "@SESSION step-test | step test", "@L1_REFRESH test | High", "@LIST_DIR /"] + list(extra)) + "\n"
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def step(ws, *words):
    p = subprocess.run([sys.executable, HARNESS, "--workspace", ws, "--step"] + list(words), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=ENV)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def pace(out):
    return [l for l in out.split("\n") if re.match(r"(\[CHANGED\] )?\[L1-Pace\]", l)]


def main():
    ws = tempfile.mkdtemp(prefix="harness-step-")
    out = run(ws, "default")
    check("by default the rules say to go on through the backlog and stop only for the user's decisions", any("go on in the same turn" in l for l in pace(out)) and "Pace is step" not in out, pace(out))
    check("and [L1-Scope] points to it instead of 'Current request ONLY'", "Current request first, then what [L1-Pace] says" in out and "Current request ONLY" not in out, out[-3000:])
    check("--step alone reports that it is off", "STEP MODE IS OFF" in step(ws))
    check("--step on switches it on and says so", "STEP MODE IS ON" in step(ws, "on"))
    out = run(ws, "step on")
    check("with step mode on the rules say to stop after the request, and the go-on rule is gone", any("Pace is step" in l for l in pace(out)) and "go on in the same turn" not in out, pace(out))
    hs = subprocess.run([sys.executable, HARNESS, "--workspace", ws], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=ENV).stdout.decode("utf-8", "replace")
    check("the handshake's states line names step mode", "step mode ON" in hs, [l for l in hs.split("\n") if "HARNESS STATES" in l])
    step(ws, "off")
    out = run(ws, "step off")
    check("switching it off brings the go-on rule back", "go on in the same turn" in out and "Step mode is on" not in out, pace(out))
    out = run(ws, "attempt", '@RUN python "%s" --workspace "%s" --step on' % (HARNESS, ws))
    check("a script that runs --step is refused and changes nothing", "[REFUSED]" in out and "STEP MODE IS OFF" in step(ws), out[-1500:])
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
