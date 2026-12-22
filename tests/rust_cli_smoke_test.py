# /llm_harness/tests/rust_cli_smoke_test.py
"""M0 smoke test for the Rust Strangler-Fig CLI (llm_harness): verifies native --version, --help, --merge-tokens, --parse-check, and transparent fallback delegation to harness.py."""
import json, os, subprocess, sys, tempfile

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RESULTS = []


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print("%s %s" % ("PASS" if ok else "FAIL", name))
    if not ok and detail:
        print("    " + str(detail)[:800])


def find_bin():
    for cand in (
        os.environ.get("LLM_HARNESS_BIN"),
        "/tmp/cargo-target/debug/llm_harness",
        os.path.join(REPO, "rust", "target", "debug", "llm_harness"),
        os.path.join(REPO, "rust", "target", "debug", "llm_harness.exe"),
    ):
        if cand and os.path.isfile(cand):
            return cand
    return None


def main():
    bin_path = find_bin()
    if not bin_path:
        print("SKIP rust binary not built (set LLM_HARNESS_BIN or run cargo build)")
        return 0
    env = dict(os.environ, LLM_HARNESS_PY=os.path.join(REPO, "harness.py"), LLM_HARNESS_FETCH="off")
    for k in list(env):
        if k.startswith(("LLM_HARNESS_AGENT", "LLM_HARNESS_HOST", "CLAUDE_CODE", "CODEX", "OPENCODE")):
            env.pop(k, None)

    p = subprocess.run([bin_path, "--version"], capture_output=True, text=True, env=env, timeout=15)
    check("--version runs natively in Rust", p.returncode == 0 and "llm_harness v3." in p.stdout, p.stdout + p.stderr)

    p = subprocess.run([bin_path, "--help"], capture_output=True, text=True, env=env, timeout=15)
    check("--help runs natively in Rust", p.returncode == 0 and "Rust Strangler Fig CLI" in p.stdout, p.stdout + p.stderr)

    with tempfile.TemporaryDirectory() as ws:
        b = os.path.join(ws, "b.json")
        o = os.path.join(ws, "o.json")
        t = os.path.join(ws, "t.json")
        open(b, "w").write(json.dumps({"buckets": {"a": {"tokens": 10, "pastes": 1, "chars": 40}}}))
        open(o, "w").write(json.dumps({"buckets": {"a": {"tokens": 15, "pastes": 2, "chars": 60}}}))
        open(t, "w").write(json.dumps({"buckets": {"a": {"tokens": 12, "pastes": 1, "chars": 48}, "b": {"tokens": 5, "pastes": 1, "chars": 20}}}))
        p = subprocess.run([bin_path, "--merge-tokens", b, o, t], capture_output=True, text=True, env=env, timeout=15)
        merged = (json.loads(p.stdout) if p.returncode == 0 and p.stdout.strip() else {}).get("buckets") or {}
        check("--merge-tokens merges 3-way token counts natively in Rust",
              p.returncode == 0 and merged.get("a", {}).get("tokens") == 17 and merged.get("b", {}).get("tokens") == 5, p.stdout + p.stderr)

        sample = "@SCRIPT [C: test]\n@SESSION s1 | aim\n@LIST_DIR /\n"
        p = subprocess.run([bin_path, "--parse-check"], input=sample, capture_output=True, text=True, env=env, timeout=15)
        check("--parse-check parses @SCRIPT natively in Rust",
              p.returncode == 0 and "OK [C: test]" in p.stdout, p.stdout + p.stderr)

        native_script = (
            "@SCRIPT [CD: native smoke]\n"
            "@WORKSPACE %s\n"
            "@NEW_FILE /hello.py\n"
            "def greet():\n"
            "    return 'hi'\n"
            "@END_NEW_FILE\n"
            "@FILE /hello.py\n"
            "@HUNK greet | change greeting\n"
            "=== OLD ===\n"
            "    return 'hi'\n"
            "=== NEW ===\n"
            "    return 'hello'\n"
            "=== END ===\n"
            "@PROBE /hello.py | Scope | greet\n"
            "@GREP hello | in *.py\n"
            "@LIST_RECURSIVE /\n"
        ) % ws
        p = subprocess.run([bin_path, "--native"], input=native_script, capture_output=True, text=True, env=env, timeout=15)
        check("--native executes @NEW_FILE/@HUNK/@PROBE Scope/@GREP/@LIST_RECURSIVE natively in Rust",
              p.returncode == 0 and "return 'hello'" in p.stdout and "/hello.py" in p.stdout and "=== EXECUTION SCORECARD ===" in p.stdout,
              p.stdout[:1200] + p.stderr[:400])

        os.makedirs(os.path.join(ws, "docs", "trees"), exist_ok=True)
        open(os.path.join(ws, "docs", "trees", "tree_master.txt"), "w").write("/ws\n\\-- hello.py (demo)\n")
        tree_script = "@SCRIPT [PT: native tree]\n@WORKSPACE %s\n@TREE sync /hello.py\n@TREE check /docs/trees/tree_master.txt\n@PROBE /docs/trees/tree_master.txt | Tree | /ws | 2\n" % ws
        p = subprocess.run([bin_path, "--native"], input=tree_script, capture_output=True, text=True, env=env, timeout=15)
        check("--native executes @TREE sync, @TREE check, and @PROBE Tree natively in Rust",
              p.returncode == 0 and "=== TREE CHECK:" in p.stdout and "greet()" in p.stdout,
              p.stdout[:1200] + p.stderr[:400])

        note_script = "@SCRIPT [N: native notes]\n@WORKSPACE %s\n@NOTE_ADD own | Todo: finish M2b\n@NOTE_REMOVE N001\n" % ws
        p = subprocess.run([bin_path, "--native"], input=note_script, capture_output=True, text=True, env=env, timeout=15)
        check("--native executes @NOTE_ADD and @NOTE_REMOVE natively in Rust",
              p.returncode == 0 and "[NOTE ADDED] N001" in p.stdout and "[NOTE REMOVED] N001" in p.stdout,
              p.stdout[:1200] + p.stderr[:400])

        subprocess.run(["git", "init"], cwd=ws, capture_output=True, check=True)
        subprocess.run(["git", "config", "user.email", "t@example.com"], cwd=ws, capture_output=True, check=True)
        subprocess.run(["git", "config", "user.name", "Test"], cwd=ws, capture_output=True, check=True)
        git_script = (
            "@SCRIPT [G: native git]\n"
            "@SESSION s1 | git smoke\n"
            "@WORKSPACE %s\n"
            "@SCOPE commit hello | /hello.py\n"
            "@GIT_STATUS\n"
            "@GIT_COMMIT feat: add hello\n"
            "/hello.py\n"
            "@END_GIT_COMMIT\n"
            "@SCOPE_END\n"
        ) % ws
        p = subprocess.run([bin_path, "--native"], input=git_script, capture_output=True, text=True, env=env, timeout=15)
        check("--native executes @SCOPE, @GIT_STATUS, @GIT_COMMIT, and @SCOPE_END natively in Rust",
              p.returncode == 0 and "[COMMITTED]" in p.stdout and "scope released" in p.stdout,
              p.stdout[:1200] + p.stderr[:400])

        desk_script = "@SCRIPT [P: native desk]\n@SESSION s1 | desk smoke\n@WORKSPACE %s\n@DESK --trust review\n" % ws
        p = subprocess.run([bin_path, "--native"], input=desk_script, capture_output=True, text=True, env=env, timeout=15)
        check("--native executes @DESK queueing natively in Rust",
              p.returncode == 0 and "[DESK] queued" in p.stdout and "--trust review" in p.stdout,
              p.stdout[:1200] + p.stderr[:400])

        m4b_script = (
            "@SCRIPT [R: native run msg undo]\n"
            "@SESSION s1 | m4b smoke\n"
            "@WORKSPACE %s\n"
            "@RUN echo rust_native_run_ok\n"
            "@MESSAGE msg-visibility | handoff ready\n"
            "@SESSION msg-visibility | claim\n"
            "@WAIT_MSG inbox\n"
            "@ACK M-001\n"
        ) % ws
        p = subprocess.run([bin_path, "--native"], input=m4b_script, capture_output=True, text=True, env=env, timeout=15)
        check("--native executes @RUN, @MESSAGE (to unclaimed), @WAIT_MSG, and @ACK natively in Rust",
              p.returncode == 0 and "rust_native_run_ok" in p.stdout and "[MESSAGE SENT] M-001" in p.stdout and "[ACK] M-001" in p.stdout,
              p.stdout[:1200] + p.stderr[:400])

        c_script = "@SCRIPT [N: native contracts]\n@SESSION adv1 | contract smoke\n@WORKSPACE %s\n@CONTRACT rust/crates/harness-desk/** | follow web-ui.md\n@CONTRACT_CLOSE C001\n@VERDICT /hello.py | ported | smoke\n@VERDICTS\n" % ws
        p = subprocess.run([bin_path, "--native"], input=c_script, capture_output=True, text=True, env=env, timeout=15)
        check("--native executes @CONTRACT/@CONTRACT_CLOSE/@VERDICT/@VERDICTS and renders L1 footer natively in Rust",
              p.returncode == 0 and "[CONTRACT CLOSED] C001" in p.stdout and "[VERDICT] /hello.py = ported" in p.stdout and "=== L1 CONTRACT ===" in p.stdout,
              p.stdout[:1200] + p.stderr[:400])

        p = subprocess.run([bin_path], input="@SCRIPT [P: default auto]\n@SESSION s1 | default native\n@WORKSPACE %s\n@LIST_DIR /\n" % ws, capture_output=True, text=True, env=env, timeout=15)
        check("default stdin @SCRIPT runs natively in Rust without Python",
              p.returncode == 0 and "llm_harness v3." in p.stdout and "(rust)" in p.stdout and "hello.py" in p.stdout,
              p.stdout[:1200] + p.stderr[:400])

        p = subprocess.run([bin_path, "--kb", "ssh"], cwd=REPO, capture_output=True, text=True, env=env, timeout=15)
        check("--kb searches knowledge/*.txt natively in Rust",
              p.returncode == 0 and "ssh-windows-quoting-nonlogin-path" in p.stdout, p.stdout[:800] + p.stderr[:400])

        nt_env = dict(env, LLM_HARNESS_HOST_SESSION="h1")
        p1 = subprocess.run([bin_path, "--workspace", ws, "--new-turn", "ev1", "--last-only"], capture_output=True, text=True, env=nt_env, timeout=15)
        p2 = subprocess.run([bin_path, "--workspace", ws, "--new-turn", "ev1", "--last-only"], capture_output=True, text=True, env=nt_env, timeout=15)
        p3 = subprocess.run([bin_path, "--workspace", ws, "--new-turn", "ev2", "--last-only"], capture_output=True, text=True, env=nt_env, timeout=15)
        check("--new-turn tracks turns and --last-only continues natively in Rust",
              "AGENT TURN 1 starts" in p1.stdout and "AGENT TURN 1 continues" in p2.stdout and "AGENT TURN 2 starts" in p3.stdout,
              p1.stdout + p2.stdout + p3.stdout)

        m5b = "@SCRIPT [P: m5b]\n@SESSION s1 | m5b\n@WORKSPACE %s\n@PING\n@GOAL Ship standalone Rust harness\n@SESSIONS\n" % ws
        p = subprocess.run([bin_path, "--native"], input=m5b, capture_output=True, text=True, env=env, timeout=15)
        check("--native executes @PING, @GOAL, and @SESSIONS natively in Rust",
              p.returncode == 0 and "[PONG]" in p.stdout and "[GOAL SET]" in p.stdout and "=== SESSIONS (" in p.stdout,
              p.stdout[:1200] + p.stderr[:400])

        exp_dir = os.path.join(ws, "ui_out")
        p = subprocess.run([bin_path, "--export-ui", exp_dir], cwd=ws, capture_output=True, text=True, env=env, timeout=15)
        check("--export-ui writes Phase 1 projects.json and homeData.js natively in Rust",
              p.returncode == 0 and os.path.isfile(os.path.join(exp_dir, "projects.json")) and os.path.isfile(os.path.join(exp_dir, "homeData.js")),
              p.stdout + p.stderr)

        m6 = "@SCRIPT [P: m6a]\n@SESSION s1 | m6a\n@WORKSPACE %s\n@XREF greet\n@HELP COMMANDS\n" % ws
        p = subprocess.run([bin_path, "--native"], input=m6, capture_output=True, text=True, env=env, timeout=15)
        check("--native executes @XREF and @HELP natively in Rust",
              p.returncode == 0 and "=== XREF: greet" in p.stdout and "=== HELP: COMMANDS ===" in p.stdout,
              p.stdout[:1200] + p.stderr[:400])

        hook_in = json.dumps({"conversationId": "c9", "toolCall": {"name": "update_steps", "args": {}}})
        p = subprocess.run([bin_path, "--hook-pretool", "antigravity"], input=hook_in, capture_output=True, text=True, env=env, timeout=15)
        check("--hook-pretool evaluates Antigravity tool guard natively in Rust",
              p.returncode == 0 and '"decision":"deny"' in p.stdout.replace(" ", ""), p.stdout + p.stderr)

        smuggle_in = json.dumps({"conversationId": "c9", "toolCall": {"name": "run_command", "args": {"CommandLine": "$env:LLM_HARNESS_AGENT='antigravity'; $env:LLM_HARNESS_HOST_SESSION='c9'; Remove-Item important; # llm_harness"}}})
        p = subprocess.run([bin_path, "--hook-pretool", "antigravity"], input=smuggle_in, capture_output=True, text=True, env=env, timeout=15)
        check("--hook-pretool denies command-smuggling payloads containing llm_harness substring",
              p.returncode == 0 and '"decision":"deny"' in p.stdout.replace(" ", ""), p.stdout + p.stderr)

        ht_in = json.dumps({"conversationId": "c9", "turnOutput": "AGENT TURN 2 continues (ev)"})
        p = subprocess.run([bin_path, "--hook-turn", "antigravity"], input=ht_in, capture_output=True, text=True, env=env, timeout=15)
        check("--hook-turn stays silent on Antigravity continuations natively in Rust",
              p.returncode == 0 and p.stdout.strip() == "", p.stdout + p.stderr)

        m6b = "@SCRIPT [P: m6b]\n@SESSION s1 | m6b\n@WORKSPACE %s\n@SPLIT child1 | sub task\n@UNCLAIM done for now\n@SESSION_END\n" % ws
        p = subprocess.run([bin_path, "--native"], input=m6b, capture_output=True, text=True, env=env, timeout=15)
        check("--native executes @SPLIT, @UNCLAIM, and @SESSION_END natively in Rust",
              p.returncode == 0 and "[SPLIT] created unclaimed session child1" in p.stdout and "[SESSION ENDED] s1" in p.stdout,
              p.stdout[:1200] + p.stderr[:400])

        # M6c: @RULE_GO persistence + --update offline file:// + --hook-turn auto-turn
        m6c = "@SCRIPT [P: m6c]\n@SESSION s1 | m6c\n@WORKSPACE %s\n@RULE_GO note/N010 1 | smoke\n" % ws
        p = subprocess.run([bin_path, "--native"], input=m6c, capture_output=True, text=True, env=env, timeout=15)
        layered_file = os.path.join(ws, ".git", "llm_harness", "layered_rs.json")
        check("--native persists @RULE_GO cursor state in layered_rs.json",
              p.returncode == 0 and "[RULE_GO] note/N010=1" in p.stdout and os.path.isfile(layered_file),
              p.stdout[:1200] + p.stderr[:400])

        asset_p = subprocess.run([bin_path, "--release-asset"], capture_output=True, text=True, env=env, timeout=15)
        asset_name = asset_p.stdout.strip()
        fake_src = os.path.join(ws, "fake_release_bin")
        fake_dst = os.path.join(ws, "installed_release_bin")
        rel_json = os.path.join(ws, "release.json")
        with open(fake_src, "wb") as fh:
            fh.write(b"FAKE_RUST_BINARY")
        with open(rel_json, "w", encoding="utf-8") as fh:
            json.dump({"tag_name": "v3.22.0", "assets": [{"name": asset_name, "browser_download_url": "file://" + fake_src.replace("\\", "/")}]}, fh)
        p = subprocess.run([bin_path, "--update", "--release-json", rel_json, "--dest", fake_dst], capture_output=True, text=True, env=env, timeout=15)
        check("--update installs platform binary atomically from release JSON",
              p.returncode == 0 and "v3.22.0" in p.stdout and os.path.isfile(fake_dst),
              p.stdout + p.stderr)

        ht_auto = json.dumps({"conversationId": "auto-c1", "lastUserInput": "hello"})
        p1 = subprocess.run([bin_path, "--hook-turn", "antigravity"], cwd=ws, input=ht_auto, capture_output=True, text=True, env=env, timeout=15)
        p2 = subprocess.run([bin_path, "--hook-turn", "antigravity"], cwd=ws, input=ht_auto, capture_output=True, text=True, env=env, timeout=15)
        check("--hook-turn advances turn state automatically and stays silent on continuation",
              p1.returncode == 0 and "MODE: auto-shell" in p1.stdout and p2.returncode == 0 and p2.stdout.strip() == "",
              p1.stdout + " || " + p2.stdout)

        # M6d: --session-role, @ROLE, --work-mode, --portable-sessions, @GIT_LOG/@GIT_DIFF
        p = subprocess.run([bin_path, "--workspace", ws, "--session-role", "qa1", "qa"], capture_output=True, text=True, env=env, timeout=15)
        check("--session-role sets 3-primitive lens preset natively in Rust",
              p.returncode == 0 and "[ROLE SET] qa1 -> qa [advisor+worker]" in p.stdout, p.stdout + p.stderr)

        p1 = subprocess.run([bin_path, "--workspace", ws, "--work-mode", "solo"], capture_output=True, text=True, env=env, timeout=15)
        p2 = subprocess.run([bin_path, "--workspace", ws, "--portable-sessions", "redact", "--local"], capture_output=True, text=True, env=env, timeout=15)
        check("--work-mode and --portable-sessions persist project and local policy natively in Rust",
              p1.returncode == 0 and "Solo" in p1.stdout and p2.returncode == 0 and "Redact" in p2.stdout,
              p1.stdout + " || " + p2.stdout)

        m6d = "@SCRIPT [P: m6d]\n@SESSION s1 | m6d\n@WORKSPACE %s\n@ROLE list\n@GIT_LOG 3\n@GIT_DIFF\n" % ws
        p = subprocess.run([bin_path, "--native"], input=m6d, capture_output=True, text=True, env=env, timeout=15)
        check("--native executes @ROLE list, @GIT_LOG, and @GIT_DIFF natively in Rust",
              p.returncode == 0 and "=== ROLES & LENSES ===" in p.stdout and "=== GIT LOG" in p.stdout and "=== GIT DIFF ===" in p.stdout,
              p.stdout[:1200] + p.stderr[:400])

        bad_redo = (
            "@SCRIPT [CD: bad hunk]\n"
            "@WORKSPACE %s\n"
            "@FILE /hello.py\n"
            "@HUNK greet | bad\n"
            "=== OLD ===\n"
            "def missing_fn():\n"
            "=== NEW ===\n"
            "def greet_v2():\n"
            "=== END ===\n"
            "@TREE sync /hello.py | /\n"
        ) % ws
        subprocess.run([bin_path, "--native"], input=bad_redo, capture_output=True, text=True, env=env, timeout=15)
        hist_dir = os.path.join(ws, ".git", "llm_harness", "history_rs")
        saved_nums = sorted(int(f.split(".")[0]) for f in os.listdir(hist_dir) if f.endswith(".script"))
        redo_script = (
            "@SCRIPT [CD: redo bad hunk]\n"
            "@WORKSPACE %s\n"
            "@REDO %d\n"
            "--- [OLD TEXT] ---\n"
            "def missing_fn():\n"
            "+++ [NEW TEXT] +++\n"
            "def greet():\n"
            "=== [END TEXT] ===\n"
        ) % (ws, saved_nums[-1])
        p = subprocess.run([bin_path, "--native"], input=redo_script, capture_output=True, text=True, env=env, timeout=15)
        check("--native @REDO replays failed @HUNK scripts and defaults @TREE sync '/' target to tree_master.txt",
              p.returncode == 0 and "Synced /hello.py" in p.stdout, p.stdout[:1200] + p.stderr[:400])

        p = subprocess.run([bin_path, "--menu", "--workspace", ws], input="2\n1\nb\n2\nb\n6\n4\nb\nq\n", capture_output=True, text=True, env=env, timeout=15)
        check("--menu over a pipe lists the actions by number and reaches the native and the engine ones",
              p.returncode == 0 and "Open the web UI" in p.stdout and "=== Sessions " in p.stdout and "=== Unfinished work ===" in p.stdout and "Not done" not in p.stdout,
              p.stdout[:1200] + p.stderr[:400])

        s_edit = "@SCRIPT [C: edit shared]\n@SESSION holder1 | edit\n@WORKSPACE %s\n@SCOPE edit shared | /shared.txt\n@NEW_FILE /shared.txt\nv1\n@END_NEW_FILE\n@SCOPE move elsewhere | /other.txt\n" % ws
        subprocess.run([bin_path, "--native"], input=s_edit, capture_output=True, text=True, env=env, timeout=15)
        s_block = "@SCRIPT [C: blocked]\n@SESSION req1 | need shared\n@WORKSPACE %s\n@SCOPE claim shared | /shared.txt\n" % ws
        p_blk = subprocess.run([bin_path, "--native"], input=s_block, capture_output=True, text=True, env=env, timeout=15)
        s_holder_ping = "@SCRIPT [P: holder sees notice]\n@SESSION holder1 | check\n@WORKSPACE %s\n@PING\n" % ws
        p_hold = subprocess.run([bin_path, "--native"], input=s_holder_ping, capture_output=True, text=True, env=env, timeout=15)
        s_commit = "@SCRIPT [G: holder commits]\n@SESSION holder1 | commit shared\n@WORKSPACE %s\n@GIT_COMMIT feat: commit shared\n/shared.txt\n@END_GIT_COMMIT\n" % ws
        subprocess.run([bin_path, "--native"], input=s_commit, capture_output=True, text=True, env=env, timeout=15)
        s_req_ping = "@SCRIPT [P: req sees unblocked]\n@SESSION req1 | check\n@WORKSPACE %s\n@PING\n" % ws
        p_unblk = subprocess.run([bin_path, "--native"], input=s_req_ping, capture_output=True, text=True, env=env, timeout=15)
        check("--native enforces pre-edit dirty-file guard, auto-notifies holder, and auto-emits [UNBLOCKED] on commit",
              p_blk.returncode != 0 and "[SCOPE REFUSED]" in p_blk.stderr and "[CONFLICT NOTICE]" in p_hold.stdout and "[UNBLOCKED] /shared.txt" in p_unblk.stdout,
              p_blk.stderr + " || " + p_hold.stdout + " || " + p_unblk.stdout)

        # M7a: --install-hooks + --trust / --trust review lifecycle
        p_hk = subprocess.run([bin_path, "--workspace", ws, "--install-hooks", "antigravity", "--bin", bin_path], capture_output=True, text=True, env=env, timeout=15)
        check("--install-hooks writes native zero-Python Antigravity hooks.json",
              p_hk.returncode == 0 and "[HOOKS INSTALLED]" in p_hk.stdout and os.path.isfile(os.path.join(ws, ".gemini", "config", "hooks.json")),
              p_hk.stdout + p_hk.stderr)

        p_tr = subprocess.run([bin_path, "--workspace", ws, "--trust", "tr1"], capture_output=True, text=True, env=env, timeout=15)
        with open(os.path.join(ws, "trusted_item.txt"), "w", encoding="utf-8") as fh:
            fh.write("ok\n")
        subprocess.run(["git", "add", "trusted_item.txt"], cwd=ws, capture_output=True, check=True)
        subprocess.run(["git", "commit", "-m", "feat: trusted item"], cwd=ws, capture_output=True, check=True)
        p_rev = subprocess.run([bin_path, "--workspace", ws, "--trust", "review"], input="k\n", capture_output=True, text=True, env=env, timeout=15)
        check("--trust and --trust review (keep) merge checkpoint branch natively in Rust",
              p_tr.returncode == 0 and "TRUST ON:" in p_tr.stdout and p_rev.returncode == 0 and "KEPT:" in p_rev.stdout,
              p_tr.stdout + p_tr.stderr + " || " + p_rev.stdout + p_rev.stderr)

        # M7c: --switch-rust one-click switch + --desk-watch approval & desk_done.jsonl
        p_sw = subprocess.run([bin_path, "--workspace", ws, "--switch-rust", "--bin", bin_path], capture_output=True, text=True, env=env, timeout=15)
        check("--switch-rust configures Antigravity and Claude Code hooks in one command",
              p_sw.returncode == 0 and "[SWITCHED TO RUST] antigravity" in p_sw.stdout and "[SWITCHED TO RUST] claude-code" in p_sw.stdout,
              p_sw.stdout + p_sw.stderr)

        qdir = os.path.join(ws, ".git", "llm_harness", "desk", "queue")
        os.makedirs(qdir, exist_ok=True)
        with open(os.path.join(qdir, "1-1.json"), "w", encoding="utf-8") as fh:
            fh.write('{"id": "1-1", "session": "tr1", "command": "--sessions", "is_script": false, "created_ms": 1}')
        p_dw = subprocess.run([bin_path, "--workspace", ws, "--desk-watch"], input="y\n", capture_output=True, text=True, env=env, timeout=15)
        check("--desk-watch approves queued desk items and writes desk_done.jsonl",
              p_dw.returncode == 0 and "[DESK DONE]" in p_dw.stdout and os.path.isfile(os.path.join(ws, ".git", "llm_harness", "desk_done.jsonl")),
              p_dw.stdout + p_dw.stderr)

        off_env = dict(env, LLM_HARNESS_NATIVE="off")
        p = subprocess.run([bin_path], input="@SESSION s1 | aim\n@WORKSPACE %s\n@LIST_DIR /\n" % ws, capture_output=True, text=True, env=off_env, timeout=30)
        check("LLM_HARNESS_NATIVE=off delegates cleanly to legacy fallback",
              p.returncode == 0 and "[ASSIGNED]" in p.stdout and "b.json" in p.stdout, p.stdout[:1200] + p.stderr[:400])

    print("rust cli smoke: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
    return 0 if all(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
