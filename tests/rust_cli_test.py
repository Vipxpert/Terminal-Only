# /llm_harness/tests/rust_cli_test.py
"""The installed program (llm_harness): its own options, its menu over a pipe, and that a script piped in runs on the one engine however it arrives."""
import json, os, subprocess, sys, tempfile

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RESULTS = []


def check(name, ok, out=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and out:
        print("    ..." + out[-900:].replace("\n", "\n    "))


def find_bin():
    # The suite runner names the engine; the program stands beside it
    engine = os.environ.get("LLM_RUST_BIN", "")
    near = os.path.join(os.path.dirname(engine), "llm_harness" + os.path.splitext(engine)[1]) if engine else ""
    debug = os.path.join(REPO, "rust", "target", "debug", "llm_harness")
    for cand in (os.environ.get("LLM_HARNESS_BIN"), engine if os.path.splitext(os.path.basename(engine))[0] == "llm_harness" else "", near, debug, debug + ".exe"):
        if cand and os.path.isfile(cand):
            return cand
    return None


def main():
    prog = find_bin()
    if not prog:
        print("SKIP rust binary not built (set LLM_HARNESS_BIN or run cargo build)")
        return 0
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as top:
        ws, home = os.path.join(top, "ws"), os.path.join(top, "home")
        os.makedirs(ws)
        os.makedirs(home)
        env = {k: v for k, v in os.environ.items() if not k.startswith(("LLM_HARNESS_", "CLAUDE", "CODEX", "OPENCODE"))}
        env.update(HOME=home, USERPROFILE=home, LLM_HARNESS_HOME=os.path.join(home, ".llm_harness"), LLM_HARNESS_FETCH="off", LLM_HARNESS_NO_REAL_TABS="1", LLM_HARNESS_WORK_MODE="solo", LLM_HARNESS_ROLE="developer")

        def run(*args, **kw):
            e = dict(env, **kw.get("env", {}))
            p = subprocess.run([prog] + list(args), input=kw.get("input", ""), cwd=kw.get("cwd", ws), capture_output=True, text=True, encoding="utf-8", errors="replace", env=e, timeout=60)
            return p.returncode, p.stdout + p.stderr

        def script(title, *lines):
            return "\n".join(["@SCRIPT [C: %s]" % title, "@SESSION s1 | program test", "@WORKSPACE " + ws] + list(lines) + [""])

        def git(*args):
            subprocess.run(["git"] + list(args), cwd=ws, capture_output=True, check=True)

        git("init", "-q", "-b", "main")
        git("config", "user.email", "t@example.com")
        git("config", "user.name", "Test")
        with open(os.path.join(ws, "hello.py"), "w") as fh:
            fh.write("print('hi')\n")
        git("add", "-A")
        git("commit", "-qm", "init")

        rc, out = run("--version")
        check("--version names the version", rc == 0 and "llm_harness v3." in out, out)
        rc, out = run("--help")
        check("--help names the engine and no second runner", rc == 0 and "--engine" in out and "--native" not in out, out)

        for how, args in (("without options", ()), ("with --workspace", ("--workspace", ws)), ("with --engine", ("--engine",))):
            name = "new%d.txt" % len(args)
            rc, out = run(*args, input=script(how, "@SCOPE files | /" + name, "@NEW_FILE /" + name, "x", "@END_NEW_FILE", "@LIST_DIR /"))
            check("a piped script %s runs on the engine" % how, rc == 0 and "[ASSIGNED] " in out and "=== THIS SESSION: s1" in out and "hello.py" in out and os.path.isfile(os.path.join(ws, name)), out)
        rc, out = run("--native", input=script("old option", "@NEW_FILE /never.txt", "x", "@END_NEW_FILE"))
        # Comment (decision): an option the program does not handle goes on to the engine (8bc8143), which names it as unknown, prints the real ones and exits 0, as harness.py did and tests/rust_command_test.py compares; what matters is that the script piped with it never runs
        check("the removed --native option is named as unknown and runs nothing", "unknown option(s): --native" in out and not os.path.exists(os.path.join(ws, "never.txt")), out)

        paths = [os.path.join(top, n) for n in ("b.json", "o.json", "t.json")]
        for path, buckets in zip(paths, ({"a": {"tokens": 10, "pastes": 1, "chars": 40}}, {"a": {"tokens": 15, "pastes": 2, "chars": 60}}, {"a": {"tokens": 12, "pastes": 1, "chars": 48}, "b": {"tokens": 5, "pastes": 1, "chars": 20}})):
            with open(path, "w") as fh:
                json.dump({"buckets": buckets}, fh)
        rc, out = run("--merge-tokens", *paths)
        merged = json.loads(out)["buckets"] if rc == 0 else {}
        check("--merge-tokens adds both sides' counts", merged.get("a", {}).get("tokens") == 17 and merged.get("b", {}).get("tokens") == 5, out)

        rc, out = run("--kb", "ssh", cwd=REPO)
        check("--kb searches the knowledge files", rc == 0 and "ssh-windows-quoting-nonlogin-path" in out, out)

        turns = [run("--workspace", ws, "--new-turn", ev, "--last-only", env={"LLM_HARNESS_HOST_SESSION": "h1"})[1] for ev in ("ev1", "ev1", "ev2")]
        check("--new-turn counts prompts", "TURN 1 starts" in turns[0] and "TURN 1 continues" in turns[1] and "TURN 2 starts" in turns[2], "".join(turns))

        dist = os.path.join(top, "ui_out")
        rc, out = run("--export-ui", dist)
        check("--export-ui writes the page's data", rc == 0 and os.path.isfile(os.path.join(dist, "projects.json")) and os.path.isfile(os.path.join(dist, "homeData.js")), out)

        # The hooks act only in a harness project, which the memory folder this writes makes of ws
        one, two = run("--workspace", ws, "--work-mode", "solo"), run("--workspace", ws, "--portable-sessions", "redact", "--local")
        check("--work-mode and --portable-sessions are kept", one[0] == 0 and "Solo" in one[1] and two[0] == 0 and "Redact" in two[1], one[1] + " || " + two[1])

        denied = lambda o: '"decision":"deny"' in o.replace(" ", "")
        call = lambda name, args: json.dumps({"conversationId": "c9", "toolCall": {"name": name, "args": args}})
        rc, out = run("--hook-pretool", "antigravity", input=call("update_steps", {}))
        check("--hook-pretool denies a tool beside the harness", rc == 0 and denied(out), out)
        rc, out = run("--hook-pretool", "antigravity", input=call("run_command", {"CommandLine": "Remove-Item important; # llm_harness"}))
        check("--hook-pretool denies a command that only mentions llm_harness", rc == 0 and denied(out), out)
        rc, out = run("--hook-turn", "antigravity", input=json.dumps({"conversationId": "c9", "turnOutput": "AGENT TURN 2 continues (ev)"}))
        check("--hook-turn is silent when a turn goes on", rc == 0 and not out.strip(), out)
        first, again = [run("--hook-turn", "antigravity", input=json.dumps({"conversationId": "auto-c1", "lastUserInput": "hello"})) for _ in range(2)]
        check("--hook-turn briefs a new turn once", "MODE: auto-shell" in first[1] and again[0] == 0 and not again[1].strip(), first[1] + " || " + again[1])

        asset = run("--release-asset")[1].strip()
        src, dst, rel = [os.path.join(top, n) for n in ("release_bin", "installed_bin", "release.json")]
        with open(src, "wb") as fh:
            fh.write(b"FAKE_RUST_BINARY")
        with open(rel, "w") as fh:
            json.dump({"tag_name": "v3.22.0", "assets": [{"name": asset, "browser_download_url": "file://" + src.replace("\\", "/")}]}, fh)
        rc, out = run("--update", "--release-json", rel, "--dest", dst)
        check("--update installs the release's file", rc == 0 and "v3.22.0" in out and os.path.isfile(dst), out)

        rc, out = run("--workspace", ws, "--session-role", "qa1", "qa")
        check("--session-role sets a role", rc == 0 and "[ROLE SET]" in out, out)

        rc, out = run("--menu", "--workspace", ws, input="7\nb\nq\n")
        paste = next((l.split(")")[0].strip() for l in out.splitlines() if ") Paste a script" in l), "?")
        rc, out = run("--menu", "--workspace", ws, input="7\n%s\n" % paste + script("pasted", "@SCOPE files | /pasted.txt", "@NEW_FILE /pasted.txt", "x", "@END_NEW_FILE") + "END\nb\nq\n")
        check("the menu's 'Paste a script' runs on the engine", rc == 0 and "[ASSIGNED] " in out and os.path.isfile(os.path.join(ws, "pasted.txt")), out)
        rc, out = run("--menu", "--workspace", ws, input="2\n1\nb\n2\nb\n6\n4\nb\nq\n")
        check("--menu over a pipe reaches the page's and the engine's actions", rc == 0 and "Open the web UI" in out and "=== Sessions " in out and "=== Unfinished work ===" in out and "Not done" not in out, out)

        rc, out = run("--workspace", ws, "--install-hooks", "antigravity", "--bin", prog)
        check("--install-hooks writes Antigravity's hooks.json", rc == 0 and "[HOOKS INSTALLED]" in out and os.path.isfile(os.path.join(ws, ".gemini", "config", "hooks.json")), out)
        rc, out = run("--workspace", ws, "--switch-rust", "--bin", prog)
        check("--switch-rust sets both hosts' hooks", rc == 0 and "[SWITCHED TO RUST] antigravity" in out and "[SWITCHED TO RUST] claude-code" in out, out)

    print("rust cli: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
