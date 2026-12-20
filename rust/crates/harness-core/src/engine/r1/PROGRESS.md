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
- L2795-3060 footer_lean, parked_rows and the PARKED / SHARED PROJECT? / WORK MODE NOT SET / UPSTREAM rules, run_git_network, run_capped, start_hang_watch, _iso_time, CI_PENDING/CI_BAD -> footer_more.rs; _iso_time compared with harness.py
- L3060-3345 the CI wait (github_*, ci_*, _ci_key_wait, ci_wait) -> ci.rs; the asks are a CiAsk trait (GhAsk, RestAsker); ci_checks, ci_live_workflows, ci_none_text compared with harness.py
- L3345-3786 run_repo_ops -> repo_ops.rs, one function per action kind (repo_op_branch/worktree/tag/push/pull/merge/remote/account) and a dispatcher that stops where Python returns False; patterns tested, the git paths untested
- L3787-3920 pick_protected, git_pick_directive, pick_cli, pick_onto -> pick.rs (Python's try/finally as pick_in plus the cleanup after it)
- L3921-4088 git_policy, commit_message_problem, run_git_ops -> git_ops.rs; commit_message_problem compared with harness.py; run_git_ops tested on its refusals that need no stub
- L4089-4170 JUNK_EXTS, repo_files, run_list, run_xref, xref_text -> readonly.rs (strip_all_flag and word_occurs stand in for the lookaround regexes)
- L4172-4364 GRAPH_MODES (graph_mode), CBM_NOISE, find_cbm, run_cbm, cbm_clean, cbm_json, workspace_stamp, GAP_SECTIONS, index_gaps, print_coverage_note, ensure_graph_index, norm_key, graph_xref -> graph.rs; CODE_EXTS (L5787) lives there too
- L4367-4547 split_depth, split_verdict_filter, split_search_modifiers, vf_label, verdict_governor (Governor), verdict_passes, apply_verdict_filter, print_verdict_hidden, within_depth, glob_files, path_filter, run_find, grep_window, run_grep -> search.rs; verdict_items (L4956) and verdicts_path (L6058) live there too
- L4549-4882 GIT_WRITE_RE (git_write_search), kill_tree, _run_banner, RUN_WRITE_EXT, run_source_writes, run_command (RunCode), RUN_OWN_ENV, run_env, wsl_launcher, bash_keep_win_paths, bash_run_args, run_bash -> run.rs; RUN_PATH_PREFIX (L7313) copied there
- L4883-5060, L5410-5497 style_flags, toc_scope_name, print_toc, scope_around, tree_node_paths, tree_verdict_mark, active_campaigns, apply_campaigns, _foot_campaign (registered in FOOTER_RULES), legend_words, campaign_about, _tree_norm_key, _code_struct_tree (CodeNode), tree_find_file, tree_branch_skeleton, probe_tree, tree_file_name -> tree.rs (stubs.rs re-exports the four that were stubs)
- L5071-5408 tree_fix_file, _tree_insert_new_file, tree_sync_branch -> tree_sync.rs, with difflib.get_close_matches (get_close_matches over r1's get_matching_blocks)
- L5498-5786 TREE_HASHES_PATH (tree_hashes_path), stage_hash, load_tree_hashes, tree_hash_report, check_tree, UNUSED_* regexes, graph_definitions (+ parse_search_graph), text_definitions, check_unused (+ word_hits) -> tree_check.rs
- L5787-6057 IDENT_RE, CONST_RE (const_name), NOT_CALLS, repo_code_lines, definition_index, enclosing_definition, call_sites (call_hit), print_call_sites, refs_in_scope (call_prefix), CURRENT_SCRIPT/RUN/PART, inspections_path, read_units, FRAGMENT_LINES, WHOLE_CAP, note_fragments, note_inspection, warn_stale_reads, ctx, CONTEXT_LEDGER, print_context_ledger -> refs.rs (stubs.rs re-exports ctx, warn_stale_reads, print_call_sites, CURRENT_SCRIPT)
- L6058-6403 ATT_TARGET_RE, attached_inventory, verdict_inventory, verdict_changes, tree_description, record_verdicts, show_verdicts_for, verdict_provenance, confirm_verdict_cli, clear_verdicts, list_verdicts, norm_remote, folder_remotes, link_fingerprint, link_state, record_link, list_links, links_due, _foot_link (registered in FOOTER_RULES as LINK) -> verdicts.rs
- L6405-6503 run_probe -> probe.rs (line_slice for Python's clamped slices)
- L6505-6632 OutputTee (write, flush, text, hold, _arm, spill, release, _page), OUTPUT_BUDGET, HOLD_MAX_S -> tee.rs; STDOUT_TEE holds the tee stdout writes through, stdout_text reads it (stubs.rs re-exports it)
- r1 range complete (L1-6633); what stays open is the stubs of other ranges listed below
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
stdout_text for sys.stdout.text (r1 OutputTee L6525, until ported); RUN_WORKSPACE (global set at run time); host_session_id (L19835); desk_dir, desk_name (r2);
kill_tree (r1 L4594, until ported); solo_foreign_commits, solo_state, solo_path (solo mode); foot_session, scope_path_covers (r2); has_merge_rules (r4);
session_branch_mismatch (r2); trusted_pull (r3); merge_check; desk_send_cmd, project_checks, run_check_command (r2);
TRUSTED as trusted(), COMMIT_RECOMMEND (globals set at run time); commit_check_problem, checkpoint_commit_refusal (r3); foreign_uncommitted, desk_proxy_ready, desk_proxy_call, desk_queue_review, desk_recommend (r2);
verdict_changes, show_verdicts_for (r1, later in this range, until ported); literal_base (r2);
INSPECT_DIR (a Mutex<String> global set at run time, r4); TRUSTED["sandbox"] as trusted_sandbox(); ps_quote_problem, desk_send_run, run_console_output, run_console_input (r2); docker_run (return type guessed), dependency_command, sandbox_network, sandbox_args, unwrap_powershell, agent_run_args (r3); harness_call (r4).

Gaps (need the leader): github_get has no HTTP client among the allowed crates (unimplemented!); ci_wait cannot catch Ctrl+C (no signal crate); start_hang_watch cannot name the main thread's place.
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
- run_capped: env is the variables set on top of this process's own (every caller passes dict(os.environ, ...)); start_new_session is process_group(0) (a new process group, not a new session); output decoded with from_utf8_lossy.
- ci_checks: a started_at that is not text counts as missing (Python would raise TypeError).
- MEMORY_FILES: Python's dict maps each path to itself, so the list plus a membership test (commit_rel) gives the same lookup.
- run_git_ops: @GIT_FOLD's busy sessions are listed in sessions.json's sorted key order (Python: insertion order).
- workspace_stamp: a path git reports in a non-UTF-8 form is hashed as Rust's lossy text (Python: surrogateescape bytes); the non-git walk does not follow folder links (os.walk's default).
- print_coverage_note: gaps are taken in sorted key order (Python: insertion order).
- run_grep / path_filter: a /regex/ or 're:' pattern runs in the regex crate (no lookaround or backreferences: such a pattern prints the crate's error after "invalid regex"); '$' matches only at the very end (Python: also before a last newline).
- verdict_governor: verdicts come in serde_json's sorted key order before the stable sort, so equal-time ties may pick another record than Python.
- tree_node_paths returns [(line, path)] in line order (Python: a dict); campaigns' legends print in serde_json key order until preserve_order is on.
- tree_sync_branch: collect_strays tells nodes apart by identity (Python's 'not in' compares dicts by value, so two identical unmatched nodes count as one there).
- refs: CURRENT_PART is typed Option<String> (r4 sets it); warn_stale_reads takes text as &str (Python returns early on None); call_sites drops the unused limit argument; the inspection log's trim sorts ties in serde_json key order until preserve_order is on.
- verdicts: verdict_provenance prints the UTC date (no time crate) where Python prints the local one; attached_inventory changes the process cwd as Python's os.chdir does; folder_remotes returns [(name, identity)] in git's order for Python's dict.
- tee: OutputTee is not wired to print yet (the leader swaps print at merge, PM-029); _page catches panics where Python catches Exception, so a panic message still reaches stderr; the timer is a detached thread (Python's daemon Timer) and is never cancelled.
- GIT_WRITE_RE and run_source_writes: Python's lookarounds are checked by hand after each match (git_write_follow, find_paths); a match Python would reach only by backtracking into another way through '-c <value>' is not found.
- run_command: stdout and stderr share a temporary file (Python: one pipe); on timeout the output written so far is shown (Python: what a 5 s communicate gets); a spawn error's text is Rust's; console-run streams are waited for at most 2 s each, as Python's join(2); env keys keep their case on Windows (Python upper-cases them).
- run_gh / add_account: a child killed by a signal reports -1 (Python: minus the signal number); add_account's error text for an OSError is Rust's.
- ask_console: the prompt is written to CONOUT$ as UTF-8 bytes (Python's text mode uses the locale encoding); drain_console declares _kbhit/_getwch (Windows) and tcflush (unix) from the C runtime, as no allowed crate offers them.
