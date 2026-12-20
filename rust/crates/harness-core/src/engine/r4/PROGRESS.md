# r4 progress (harness.py L19908-26514), worker port-r1

## Done
- host.rs: L19908-20253 (claude_plugin_ids, codex_mcp_ids, trim_toml, _json_at, _json_prune, trim_json, host_context_trim, new_turn_cli, turn_end_cli, agent_quiet, footer_repeat, rules_seen_peek, rules_seen)

- signals.rs: L20255-20683 (open_ledgers, brief_reason, rule_catalog, CONTEXT_FORMAT, the signal table with every _sig_ check, trust_record, harness_owner, _foot_listen, _foot_woke; LISTEN and WOKE registered in r1's FOOTER_RULES)

- layered.rs: L20685-20960 (LAYER_AUDIENCES, LAYER_GO, LAYER_ASPECTS, LAYER_TARGET_RE, layer_signal_known, layer_rule_applies, LAYER_REST_MAX, LAYER_REST_HOW, layer_rest_text, layer_rest_problem, layer_rule_check, layer_skill_check, layer_pos_new, layer_view, layer_move, layer_step, layer_brief_rule; py_repr/py_str helpers)

- context.rs: L20978-21110 (layers_core, layers_library, context_export, context_export_cli, LAYERED_SKILL_FILE, cli_workspace_dir, layer_skill_core)
- footer_body.rs: L21718-21928 (print_footer_body, split into print_footer_body and print_rules; rule_lines holds its two findall patterns). workspace.rs: L21930-21993 (is_install_home, registered_project, registered_anywhere, enter_workspace; r1's enter_workspace stub now calls it). layer_print.rs: L21534-21755 (WaitingSnapshot, layer_waiting_snapshot, layer_fan_out, layered_skill_rules, execute_rule_go, layer_rule_go, SESSION_GAP, script_gap_note). rule_ops.rs: L21294-21533 (install_stale, expanded_rules, execute_rule_op, _LAYER_MOVED, layer_tags_now, layer_signal_reason, layer_brief_reason, CASE_ASPECTS, layer_core_case_skill, layer_skills_active, layer_rule_key, layer_rule_hash, layer_pos_for, layer_positions, core_positions_shown, core_positions_save, layer_words_list); r1's layer_brief_reason stub now re-exports it. ctx_import.rs: L21111-21290 (layer_skill_read, layer_exit_words, layer_skill_md, context_import, context_import_cli, rule_wide, rule_states); cases.rs: L24107-24131 (l1_cases, case_signals, case_index), ported ahead of order so layers_core could be tested

## Uncertain
- harness.py never defines GIT_MODE, so layer_rule_applies raises NameError on a 'git'/'nogit' audience or requirement; per the leader (PM-046) the port answers from the workspace git mode (MODE == "git").
- The signal table is a LazyLock built by signal_section/signal (Python fills dicts at import); LAYER_SIGNALS is an ordered Vec, SIGNAL_GROUP holds Option<section>.
- r4/stubs.rs holds PORT-STUB r4 stand-ins for install_stale, layer_signal_reason, kb_hint_state and install_source until those later r4 sections are ported.
- codex_mcp_ids reads [mcp_servers.<id>] headers and [mcp_servers] keys by hand, and trim_toml does not parse its result back (no TOML crate allowed); Python uses tomllib for both.
- print_footer_body: CURRENT_PART is text in r1, so its two numbers are read in order (Python holds a tuple); a panic stands for any exception caught around layered_skill_rules, library_hint and kb_hint; only the read of workflow_commands.txt counts as Python's OSError branch (invalid UTF-8 also lands there); proof codes come from std RandomState, not the secrets module; L1_REFRESH, PING_ONLY, PROOF_TITLE and TRUST_FOOTER are r3 placeholders in r4/stubs.rs. enter_workspace returns '' for Python's None, as r1's stub signature has it; expanduser handles '~' and '~/' only. agent_quiet takes briefs as tag -> conditions (Python passes the whole briefs dict and reads briefs[tag][0]).
- r4/stubs.rs copies HOST_TRIM, HOST_TRIM_MARK, CODEX_TOP, CODEX_LEAN and CLAUDE_TOOLS_DENY from r3 (L19887-19905) so host trim can be tested; drop them at merge.
