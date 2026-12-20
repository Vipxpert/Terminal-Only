# /llm_harness.swarm-readme-intro-desk-suites/tests/desk_chat_state_test.py
"""The desk's chat state: after --new-turn the chat shows as in its turn, after --turn-end (Claude Code's Stop hook) as done, and a new prompt makes it working again; the header carries the sign; a session with no turn shows none."""
import importlib.util, json, os, subprocess, sys, tempfile

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HARNESS = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(REPO, "harness.py")
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    " + str(out)[-800:])


def main():
    base = tempfile.mkdtemp(prefix="harness-chatstate-")
    home, ws = os.path.join(base, "home"), os.path.join(base, "ws")
    os.makedirs(home)
    subprocess.run(["git", "init", "-q", ws])
    env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE_CODE_SESSION", "CODEX_", "OPENCODE_"))}
    env.update(LLM_HARNESS_HOME=home, LLM_HARNESS_HOST_SESSION="h1", LLM_HARNESS_AGENT="claude-code", LLM_HARNESS_NO_REAL_TABS="1")

    def cli(*args):
        p = subprocess.run([sys.executable, HARNESS, "--workspace", ws] + list(args), env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60)
        return p.stdout.decode("utf-8", "replace")

    os.environ["LLM_HARNESS_HOME"] = home
    try:
        spec = importlib.util.spec_from_file_location("lh_chat_state", HARNESS)
        m = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(m)
    except (ImportError, FileNotFoundError):
        m = None
        print("SKIP desk chat state in-process checks (the Rust test suite_ports_desk::desk_chat_state_suite has these checks)")
    out = cli("--new-turn", "ev1")
    if m is None:
        end_out = cli("--turn-end")
        check("--turn-end (the Stop hook) prints TURN ENDED", "TURN ENDED" in end_out, end_out)
        cli("--new-turn", "ev2")
        print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
        sys.exit(0 if all(RESULTS) else 1)
    m.enter_workspace(ws)
    path = m.agent_turn_path()
    data = json.load(open(path))
    data["hosts"]["h1"]["session"] = "s"
    json.dump(data, open(path, "w"))
    check("a session with no turn shows no sign", m.desk_chat_state("other") is None and m.desk_chat_chip("other") == "")
    st = m.desk_chat_state("s")
    check("after a prompt starts, a host that never marked an end shows the turn as begun", st and st[0] == "turn", (out, st))
    json.dump({"s": {"last_active": m.time.time()}}, open(m.sessions_path(), "w"))
    check("such a host shows the working sign while its session ran a script lately", "CHAT WORKING" in m.desk_chat_chip("s"), m.desk_chat_chip("s"))
    json.dump({"s": {"last_active": m.time.time() - 3600}}, open(m.sessions_path(), "w"))
    check("and shows it quiet once no script ran for a while", "chat quiet" in m.desk_chat_chip("s") and "CHAT WORKING" not in m.desk_chat_chip("s"), m.desk_chat_chip("s"))
    out = cli("--turn-end")
    st = m.desk_chat_state("s")
    check("--turn-end (the Stop hook) shows the chat done", "TURN ENDED" in out and st and st[0] == "done" and "CHAT DONE" in m.desk_chat_chip("s"), (out, st))
    cli("--new-turn", "ev2")
    st = m.desk_chat_state("s")
    check("the next prompt shows it working, a turning mark in the header", st and st[0] == "working" and "CHAT WORKING" in m.desk_header("s", {"view": "both", "outputs": True, "follow": True}, 200)[0], st)
    print("\n%d/%d passed" % (sum(RESULTS), len(RESULTS)))
    sys.exit(0 if all(RESULTS) else 1)


if __name__ == "__main__":
    main()
