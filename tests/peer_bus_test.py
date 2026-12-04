# /llm_harness/tests/peer_bus_test.py
"""Cross-workspace peer messaging test: --peer registration outside both repos, @MESSAGE <peer>:<session> (PM-###, replay-idempotent), recipient inbox delivery, @MSG_ACK PM-###, and @WAIT_MSG reply wakeup."""
import os, subprocess, sys, tempfile

HARNESS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.expanduser("~"), ".llm_harness", "harness.py")
RESULTS = []
COUNT = [0]


def check(name, ok, out=""):
    RESULTS.append(ok)
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + str(out)[-900:].replace("\n", "\n    "))


def run(ws, session, *lines, env_extra=None):
    COUNT[0] += 1
    text = "\n".join(["@SCRIPT [P: peer %d]" % COUNT[0], "@WORKSPACE " + ws, "@SESSION %s | peer bus test" % session] + list(lines)) + "\n"
    env = dict(os.environ)
    if env_extra:
        env.update(env_extra)
    p = subprocess.run([sys.executable, HARNESS], input=text.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, env=env)
    return p.stdout.decode("utf-8", "replace").replace("\r", "")


def main():
    peer_dir = tempfile.mkdtemp(prefix="harness-peer-bus-")
    ws_orig = tempfile.mkdtemp(prefix="harness-orig-")
    ws_clone = tempfile.mkdtemp(prefix="harness-clone-")
    env = {"LLM_HARNESS_PEER_DIR": peer_dir, "LLM_HARNESS_AUTO_WAIT_SECS": "1"}

    r1 = subprocess.run([sys.executable, HARNESS, "--peer", "orig", ws_orig], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=dict(os.environ, **env)).stdout.decode("utf-8", "replace")
    r2 = subprocess.run([sys.executable, HARNESS, "--peer", "clone", ws_clone], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=dict(os.environ, **env)).stdout.decode("utf-8", "replace")
    rl = subprocess.run([sys.executable, HARNESS, "--peer", "list"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=dict(os.environ, **env)).stdout.decode("utf-8", "replace")
    check("--peer registers and lists peer workspaces in external peer dir", "PEER REGISTERED: orig" in r1 and "PEER REGISTERED: clone" in r2 and "PEERS (2):" in rl, r1 + r2 + rl)

    bad = run(ws_clone, "builder", "@MESSAGE unknown:advisor | hello", env_extra=env)
    check("unknown peer alias is refused with --peer registration hint", "[NOT SENT] peer message to 'unknown:advisor': unknown peer 'unknown'" in bad, bad)

    # Send before advisor session even exists in ws_orig; replay must return duplicate PM-001
    COUNT[0] += 1
    payload = "\n".join(["@SCRIPT [P: send-slice-1]", "@WORKSPACE " + ws_clone, "@SESSION builder | clone HR", "@MESSAGE orig:advisor | Need spec for HR-ATT-001"]) + "\n"
    p_first = subprocess.run([sys.executable, HARNESS], input=payload.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=dict(os.environ, **env)).stdout.decode("utf-8", "replace")
    p_dup = subprocess.run([sys.executable, HARNESS], input=payload.encode("utf-8"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=dict(os.environ, **env)).stdout.decode("utf-8", "replace")
    check("@MESSAGE <peer>:<session> sends PM-001 before target boots and deduplicates replay", "[SENT] peer message [PM-001] to orig:advisor: Need spec for HR-ATT-001" in p_first and "[REPLAY]" in p_dup and "PM-002" not in p_dup, p_first + p_dup)

    # Advisor boots in ws_orig and sees PM-001 in PEER MESSAGES FOR THIS SESSION until @MSG_ACK
    adv1 = run(ws_orig, "advisor", "@LIST_DIR /", env_extra=env)
    adv2 = run(ws_orig, "advisor", "@LIST_DIR /", env_extra=env)
    check("recipient inbox surfaces PM-001 across turns until acknowledged", "=== PEER MESSAGES FOR THIS SESSION" in adv1 and "[PM-001] from clone:builder: Need spec for HR-ATT-001" in adv1 and "[PM-001] from clone:builder:" in adv2, adv1 + adv2)

    adv_ack = run(ws_orig, "advisor", "@MSG_ACK PM-001 | accepted | Inspecting attendance module", env_extra=env)
    adv_after = run(ws_orig, "advisor", "@LIST_DIR /", env_extra=env)
    check("@MSG_ACK PM-001 records receipt and clears inbox", "[MSG_ACK] PM-001 -> accepted (by advisor): Inspecting attendance module" in adv_ack and "PEER MESSAGES FOR THIS SESSION" not in adv_after, adv_ack + adv_after)

    # Builder sends PM-002 and waits with @WAIT_MSG last while advisor replies PM-003
    wait_script = "\n".join(["@SCRIPT [P: ask-and-wait]", "@WORKSPACE " + ws_clone, "@SESSION builder | clone HR", "@MESSAGE orig:advisor | Edge cases for HR-ATT-001?", "@WAIT_MSG last | ack | 8"]) + "\n"
    proc = subprocess.Popen([sys.executable, HARNESS], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=dict(os.environ, **env))
    proc.stdin.write(wait_script.encode("utf-8"))
    proc.stdin.close()
    import time
    time.sleep(0.5)
    run(ws_orig, "advisor", "@MESSAGE clone:builder | HR-ATT-001 allows grace period 15m", env_extra=env)
    # Comment (workaround): stdin is already closed here, and communicate() flushes it first, which raises 'flush of closed file' on Linux; waiting and then reading the pipe needs no stdin
    try:
        proc.wait(timeout=15)
    except subprocess.TimeoutExpired:
        proc.kill()
        proc.wait()
    wait_out = proc.stdout.read().decode("utf-8", "replace")
    check("@WAIT_MSG last wakes on peer reply PM-003", "=== WAIT_MSG: PM-002" in wait_out and "[REPLY] [PM-003] from orig:advisor: HR-ATT-001 allows grace period 15m" in wait_out and "[WAIT_MSG] reached" in wait_out, wait_out)

    plist = run(ws_clone, "builder", "@PEER list", env_extra=env)
    pnoterm = run(ws_clone, "builder", "@PEER extra " + ws_orig, env_extra=env)
    pagent = run(ws_clone, "builder", "@PEER extra " + ws_orig, env_extra=dict(env, LLM_HARNESS_AGENT="test-host"))
    check("in-script @PEER list works, @PEER registration requires terminal confirmation, and auto-shell refuses @PEER", "[PEER] 2 registered:" in plist and "[PEER NOT CHANGED] it needs you at a terminal to answer" in pnoterm and "[PEER REFUSED]" in pagent, plist + pnoterm + pagent)

    rm = subprocess.run([sys.executable, HARNESS, "--peer", "remove", "orig"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60, env=dict(os.environ, **env)).stdout.decode("utf-8", "replace")
    check("--peer remove deletes alias", "PEER REMOVED: orig" in rm, rm)

    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
