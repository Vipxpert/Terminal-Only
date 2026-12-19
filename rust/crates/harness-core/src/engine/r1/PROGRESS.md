# r1 progress (harness.py lines 1-6633)

Done:
- L1-50 constants and globals -> consts.rs
- L52-77 apply_line_edits -> edits.rs
- L79-205 Stage: IO helpers -> io.rs
- L206-300 Stage: Line-1 header (project_name, ensure_line1_header, is_tree_file) -> header.rs
- L302-309 sanitize_tree -> header.rs
- L311-602 Stage: Scope resolution -> scope.rs (JS_METHOD and BRACE_METHOD lookarounds by hand; def_info and block_bounds checked line by line against harness.py by a differential test)
- L603-813 Stage: Matching -> matching.rs
- L815-901 Stage: Syntax checks and rollback -> checks.rs (pre-images as PreImage)
- L903-1336 Stage: Payload parser (DIRECTIVES, DEBUG_SKELETON, parse_payload) -> payload.rs; P is a JSON object (tuples as arrays, the 'seen' set as an array); a differential test compares it with harness.py's P key by key
- L1338-1711 Stage: Executing file operations, first part (NEXT_STEPS, tree reminders, line-edit tips, removed definition/comment reports, resent_hint) -> fileops.rs; difflib.SequenceMatcher(autojunk=False).get_opcodes -> difflib.rs; the printed reports are built by *_lines / line_edit_tips functions and compared with harness.py's stdout
- L1713-1956 execute_ops -> execute.rs (with the RUN_FAILED / FAIL_KINDS globals of L5895-5897); builds, untested until warn_stale_reads, tree_fix_file, tree_sync_branch, run_git (r1) and the r3/r4 report stubs are real
- L1958-2213 Stage: Journal and undo -> journal.rs; its round-trip test (save_history, history_path, journal_entries, run_undo) is #[ignore] until r2's session_tree_after_save is real, since save_json calls it
- L2211-2405 Stage: Git, first part (GIT_READS, run_git, git_blockers, .gitignore/.gitattributes defaults, carry_state, git_init, upstream_ref, git_status_report, MEMORY_FILES, COMMIT_TYPES, REPO_KINDS, ACTIVE_S, park_tokens, unpark_tokens) -> git.rs; RUN_MARKS is now a JSON map, as Python's dict
- L2416-2600 Stage: Git, guards and accounts (repo_guard .. account_problem) -> git_accounts.rs; account_problem returns an enum for Python's tuples; parsers and new_branch_problem compared with harness.py
- L2602-2780 count_pair, upstream_status, checkpoint_upstream, the footer rule registry (FOOTER_RULES filled at first use with r1's rules, footer_rule for other ranges; FootText for Python's str-or-list), INSTALL STALE / GIT ACCOUNT / UNPUSHED rules, unpushed_age, user_runs_path, user_messages_path, tell_chat, tell_cli -> footer_git.rs
- L2783-2990 record_user_run, user_runs_line, desk_deliver_done_runs, show_user_runs, USER_RUNS_ROOM, user_runs_fit -> user_runs.rs; user_runs_fit compared with harness.py
- ODict (odict.rs): insertion-ordered map for Python dicts whose order shows in output
- os.path pieces r1 needs -> pyos.rs (pub(crate)-style helpers, not re-exported; candidates for engine::common)

Stubs (stubs.rs, private): sessions_path, session_tree_after_save, run_project_checks (r2), CURRENT_SESSION (r2 global);
print (stand-in for a redirectable common::print, asked of the leader in PM-026); scope_around, _tree_norm_key (r1 L4914, L5020, until ported);
agent_mode (r3), note_audience (r4, guessed -> (who Value, text, own)); tree_node_paths, tree_file_name (r1 L4927, L5495, until ported);
session_write_limit, outside_paths (r3); warn_stale_reads, tree_fix_file, tree_sync_branch, checkpoint_upstream (r1, until ported); set_mode, merge_tokens_text (r4);
prune_emptied_parents, report_pruned (r3); report_kb_format, kb_touch (r4); CURRENT_SCRIPT (global set at run time);
state_lock, chat_link, path_in, scope_owner (r2); content_fingerprint, start/poll/stop_tty_focus, TTY_FOCUS["active"] as tty_focus_active, ask_key (r3);
run_git_network, ctx (r1, until ported); home_lock (r2); SOLO_FETCH_EVERY (copied value), solo_on, trust_path, trust_key, GLOSSARY as glossary(key), gloss_due (r3);
layer_brief_reason, install_blocked, home_dir, enter_workspace, arg_value (r4);
stdout_text for sys.stdout.text (r1 OutputTee L6525, until ported); RUN_WORKSPACE (global set at run time); host_session_id (L19835); desk_dir, desk_name (r2).
Note from the leader (PM-027): serde_json preserve_order is switched on at integration, so JSON maps will keep insertion order there.

Skipped: none

Uncertain:
- SELF_PATH / CODE_PATH: the program's own path (or LLM_HARNESS_SELF); RULES_PATH follows it.
- decode_bytes / encode_text: surrogateescape bytes kept as U+10FF80-U+10FFFF private-use chars.
- save_json panics where Python raises OSError; unpack returns None on corrupt data where Python raises.
- recent_harness_writes keys: a non-string path or sha becomes "None".
- os.path.join on Windows: a rooted part without drive restarts the path (ntpath keeps the drive).
- check_files: .py syntax checked by the python on PATH (UNCHECKED when none); a .json error text is serde_json's, not json.loads'.
- sessions.json written by the tree reminders: serde_json sorts keys, Python keeps insertion order (same data, other byte order).
- tree_txt_files: glob's '*.txt' matched with common::fnmatch; directories named *.txt are skipped (glob would list them and read_text fail).
- execute_ops: Python's OSError on read/write/remove is a panic; st_mode on Windows rebuilt as CPython does (0o444/0o666 plus exec bits for .exe/.bat/.cmd/.com).
- journal: a history entry's "files" are walked in serde_json's sorted key order, not the order they were written, so @UNDO prints files alphabetically.
- _FOOTER_GIT: the cache key is "git" plus the NUL-joined args (Python: a tuple), "up" for the upstream lookup.
- park_tokens: a tokens.json that is not valid UTF-8 is treated like an unreadable one (None); Python would raise.
- new_branch_problem: the policy pattern runs in the regex crate as ^(?:pattern); one it cannot compile counts as not matching.
- user_runs: float(x) of an unreadable "at" is 0 (Python raises ValueError); str() of a non-string JSON value is serde_json's text.
- run_gh / add_account: a child killed by a signal reports -1 (Python: minus the signal number); add_account's error text for an OSError is Rust's.
- ask_console: the prompt is written to CONOUT$ as UTF-8 bytes (Python's text mode uses the locale encoding); drain_console declares _kbhit/_getwch (Windows) and tcflush (unix) from the C runtime, as no allowed crate offers them.
