# r4 progress (harness.py L19908-26514), worker port-r1

## Done
- host.rs: L19908-20253 (claude_plugin_ids, codex_mcp_ids, trim_toml, _json_at, _json_prune, trim_json, host_context_trim, new_turn_cli, turn_end_cli, agent_quiet, footer_repeat, rules_seen_peek, rules_seen)

- signals.rs: L20255-20683 (open_ledgers, brief_reason, rule_catalog, CONTEXT_FORMAT, the signal table with every _sig_ check, trust_record, harness_owner, _foot_listen, _foot_woke; LISTEN and WOKE registered in r1's FOOTER_RULES)

## Uncertain
- The signal table is a LazyLock built by signal_section/signal (Python fills dicts at import); LAYER_SIGNALS is an ordered Vec, SIGNAL_GROUP holds Option<section>.
- r4/stubs.rs holds PORT-STUB r4 stand-ins for install_stale, layer_signal_reason, kb_hint_state and install_source until those later r4 sections are ported.
- codex_mcp_ids reads [mcp_servers.<id>] headers and [mcp_servers] keys by hand, and trim_toml does not parse its result back (no TOML crate allowed); Python uses tomllib for both.
- agent_quiet takes briefs as tag -> conditions (Python passes the whole briefs dict and reads briefs[tag][0]).
- r4/stubs.rs copies HOST_TRIM, HOST_TRIM_MARK, CODEX_TOP, CODEX_LEAN and CLAUDE_TOOLS_DENY from r3 (L19887-19905) so host trim can be tested; drop them at merge.
