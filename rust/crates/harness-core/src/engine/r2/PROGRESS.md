# Range r2 progress (harness.py 6634-13263)

Done:
- 6634-6771 output paging (output.rs)
- 6772-6990 runs, locks, numbers, state, pid, inflight (state.rs)
- 6991-7290 session registry, portable manifests, touch_session, chat links (sessions.rs)
- 7290-7380 project check commands, --check, --link (checks.rs); run_check_command returns CheckRc (Code / Timeout / NoStart for Python's int / "timeout" / None)
- 7380-7559 reply waits, deadlocks, unfinished-work report, _FOOT_CTX and foot_* (unfinished.rs); unfinished_report has no try/except equivalent
- 7560-7759 advisor territory, tree_link, wait_inbox, advisor_for, contract files, held_paths (advisors.rs)
- 7792-7905 contract pins/ops/directive/--contract-close, foot_contracts/advisor, recent_milestones, session_describe (contracts.rs)
- 7906-7990 footer session-group rules (footlines.rs): Python's @footer_rule decorators are register_footer_rules_r2(), which main must call once at startup; renderers return Value (String, or Array for a list)
- 7992-8178 LENT/BORROWING/MILESTONES/OTHER SESSIONS rules (register_footer_rules_r2b, call after r2) and session_tree* (sessiontree.rs)
- 8179-8545 tree page template (session_tree_head.txt / session_tree_js.txt copied verbatim, include_str!), write_session_tree, logo, session_tree_after_save, request/flush_session_tree, purge_closed_contracts, sessions_tree_listing, print_sessions, SESSIONS_SHOWN (treepage.rs)
  - LEADER: Python's save_json calls session_tree_after_save(path, obj) after every save; common::save_json has no such hook, so it must be wired where save_json is reached
  - webbrowser.open is cmd start / open / xdg-open
- 8546-8759 show_state_if_missing, name_session (CURRENT_PART), print_footer, path_in, literal_base, scope_item, touches_symbol, sym_range, auto_commit_memory, spaced_entry_problem (py_glob in pyutil), scope_overlap (returns the pairs, as Python), granted, scope_lapsed, scope_owner (scopes.rs)
- 8759-8955 wake_waiters, session_end_other_refusal, apply_scope_change (takes &mut P, returns Result for state_lock), note_waiting, ENDED_HOST (scopechange.rs)
- 8956-9169 check_waiting (Result), own_scope_covers, _is_doc_commit_path, commit_order_warning, incoming_files, stray_file, guard_ops (Result), CLASH_RELAYS, unsettled_clashes, UNSETTLED CLASH rule (register_footer_rules_r2c, call after r2b), watch_other_scopes (ScopeWatch struct), report_scope_changes (guard.rs); show_state_if_missing / print_footer now return Result
- 9170-9329 announce_scope_changes (Result), session_branch_mismatch, uncommitted_sessions, foreign_uncommitted, own_uncommitted, log_event (events.rs)
- 9330-9437 hand_over_work, take_back_work, NEW_UNCLAIMED, machine_shell, first_script, SWARM_CAP, SWARM_PROMPT (a str.format template; fill by replacement) (delegate.rs)
- 9439-9706 swarm_path, pid_alive (the later 9444 definition replaced the 6914 one in state.rs), pid_stop, swarm_gate, swarm_worktree (Err = Python's returned reason), swarm_worktree_remove, SWARM_LEAN, swarm_lean, desktop_shell_launch, _watch_pid_path, win_launch_tab (Launch enum; desk_show_window's STARTUPINFO not settable from std), SWARM_WATCH_GRACE_S, swarm_watch_waits, _watch_spawn (runs current_exe, not python harness.py), swarm_watch_open, _watch_pad, swarm_run_text (swarm.rs)
- 9698-9769 swarm_history_text, swarm_watch_status, swarm_pace_line, swarm_watch_all_open (swarmwatch.rs)
- 9772-9903 DESK_AGENT_ENV, paint, paint_line, NETWORK_FS, path_on_network, desk_dir, desk_name, desk_*_path, desk_available, desk_wanted, desk_trust_elsewhere, desk_script, desk_queue, desk_queued_same, desk_same_note, desk_pending (desk.rs)
- 9906-10164 desk_wait, desk_tab_alive, desk_beat, desk_proxy_ready/call/serve_once/worker, desk_beat_once, desk_claim_live, desk_show_window (bool), wt_hidden_pids, desk_cmd_item (deskproxy.rs)
- 10167-10385 desk_queue_review, desk_crash_*, desk_open (Option<Value>: pid, "test", "wt", "explorer"), desk_send, desk_widens, desk_cmd_rows, desk_live_path, desk_stop_run, desk_record_halt, desk_spawn_run (setsid on unix), desk_run_cli, DESK_NOT_APPLIED_RE, desk_runs_in_view (deskopen.rs)
- 10388-10727 desk_not_applied, desk_gray, desk_color_output, desk_feed_rows, desk_ask_body, desk_item_summary, recommendation, desk_is_review, DESK_REC, desk_review_choices (lookahead by hand), git_head_stamp, desk_review_rows, desk_send_cmd (shlex_split in pyutil), desk_script_console (deskreview.rs); next: desk_watch_close at 10730
- 10730-10985 desk_watch_close (SetConsoleCtrlHandler FFI), DESK_ARM_S, DESK_BURST_S, desk_mark_answer, desk_answer_label, desk_key_too_soon, desk_too_soon_reason, desk_in_front / desk_answer_context (user32 FFI), desk_front_is_mine, DESK_RETRY_RE, desk_retry_fits, ps_quote_problem, desk_needs_console, desk_put, desk_take_back, desk_run_cmd, desk_send_run, desk_note_cancel; DESK_RAW (harness.py 12414) is the DeskRaw struct there (deskguard.rs); next: desk_hunk_view at 10998
  - LEADER: the cfg(windows) FFI in desk.rs, deskguard.rs and swarm.rs is not compiled by the Linux sandbox's tests; build once for Windows at merge
- 10998-11256 desk_hunk_view (difflib opcodes = pyutil::sequence_opcodes), code_lines (always Python's no-Pygments path; pyg_color and _PYG_LEXERS deferred), CODE_LANGS / CODE_C_EXTS / CODE_KEYWORDS / CODE_COLORS, code_lang, code_paint, diff_row, desk_preview, desk_page (LINES or 40 rows), desk_handle (deskview.rs)
- 11259-11540 DESK_RUN_FAILED_RE, desk_exit_log, desk_flush_keys, run_console_output/input, desk_console_in, desk_act (stdout_piped bool; merged pipe via std::io::pipe in run_lines_merged; no KeyboardInterrupt path), desk_ensure_user_run (Result), DESK_FEED_KEEP and key maps, ANSI_TOKEN, desk_code_stamp (stamps current_exe), desk_run_output, desk_run_recorded, desk_feed_path/add, desk_track, desk_follow_* (deskact.rs)
- 11552-11795 sgr_apply (SgrState: ordered pairs), ansi_wrap, desk_items, desk_script_rows, desk_entries (DeskCache struct for Python's mixed-key dict; DeskEntry struct; background review lands in cache.pending), DESK_WAIT_CODE (12036) early, DESK_CHANGE_RE as desk_script_cat's word check (no lookahead), desk_in_view, desk_layout (deskfeed.rs)
- 11758-12033 desk_anchor, desk_find, desk_prefs_path, desk_guide_open (DeskCache.prefs_*), desk_guide_toggle, desk_pref_set (takes an object), desk_window_group, desk_join_mode, desk_window_prefs, desk_tab_zoom, desk_zoom_note, desk_send_zoom / desk_console_font / desk_find_window / desk_window_rect / desk_window_restore (user32 + kernel32 FFI; hwnd 0 = None), desk_title_names (lookarounds by hand), desk_other_tab_alive, desk_window_remember (deskwin.rs)
- 12039-12263 desk_settled_row, desk_restore_view (base_font: &mut Option), desk_focus_on (DeskCache.focus_*), desk_focus_toggle, NOTIFY_PS, desk_notify_cmd, no_real_tabs, desk_notify_on, desk_notify, desk_raise_window (FFI), desk_chat_state (f64 seconds, truncated), DESK_TURN_QUIET_S (deskalert.rs)
- 12266-12470 desk_chat_chip, desk_header, desk_frame (DeskFrame struct; the caller holds Python's st["_lay"] cache; anchor as JSON [key,line,row,at], anchor_of), desk_entry_plain, desk_step, desk_key_decode, desk_key_assemble (nxt as FnMut), desk_log_line, desk_note_raw (deskscreen.rs); desk_frame untested here since its header reaches the r4 stub agent_turn_path
- 12473-12870 + 13041-13075 desk_read_key (Windows: _kbhit/_getwch FFI; posix: poll/read FFI declared locally), desk_offer_pygments, desk_tui (st as JSON, its sets and caches as locals; console run split out as console_run; raw mode via stty; no KeyboardInterrupt paths), term_size (env, console info or `stty size`), OutStream (Write through write_out), win_console_modes, win_restore_console_modes (desktui.rs)
- 12873-13038 + 13078-13262 desk_cli (a caught panic stands in for `except Exception`; restart runs current_exe), _watch_short, _vt_on, _WatchScreen as WatchScreen, _WatchTrack as WatchTrack (tracks kept in a Vec for Python's dict order), swarm_watch_cli (deskcli.rs). RANGE DONE.
- PM-030: r2/mod.rs defines println!/print! macros that shadow std's in every r2 module and call stubs::print / write_out (working stand-ins with push_capture / pop_capture); at merge point them at engine::common

Uncertain / notes for the leader:
- atexit: Python's atexit.register is ATEXIT in state.rs; main must call atexit_run() before it exits (process::exit skips it).
- state_lock / home_lock / file_lock take `by` (Python read the caller's name from sys._getframe(2)).
- Python exceptions (RuntimeError from file_lock) are Err(String).
- pyutil.rs holds small Python-semantics helpers (char lengths, truthiness, os.path); not re-exported.
- JSON key order: serde_json is built without preserve_order, so dicts written by the port come out key-sorted where Python keeps insertion order (asked the leader).
- harness.py defines pid_alive twice (6914 and 9444); Python uses the later one. state.rs holds the first; reconcile at 9444.
- socket.gethostname is gethostname() in sessions.rs (GetComputerNameExW / libc gethostname).

Stubs (other ranges) are in stubs.rs; lines marked "r2 pending" are this range's own functions not ported yet.
