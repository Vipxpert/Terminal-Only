# r3 progress (harness.py 13264-19907), worker port-r2

Read this first after a restart. Test: `cargo test --manifest-path rust/Cargo.toml -p harness-core --offline -j 2 engine::r3`.

Layout: r3/stubs.rs re-exports r2's stand-ins (`pub use crate::engine::r2::stubs::*`, same worker, one signature each) and adds r3's own; r3 modules import `crate::engine::r2::*` (ported r2 code), `crate::engine::r2::pyutil::*` and `super::util::*` (dumps_noascii, uuid4 / uuid4_hex, py_format, expand_home). When an r3 function that r2/stubs.rs stubs gets ported (trust_path, trust_key, messages_path, copy_to_clipboard, pygments_ready / pygments_install ...), replace the r2 stub with `pub use crate::engine::r3::<name>;`. r3/mod.rs has the same PM-030 println!/print! macros as r2.

Done:
- 13264-13640 swarm_launch, swarm_pause, swarm_tidy, swarm_close, SWARM_RESUME, SWARM_RESUME_PROMPT, COMPACT_L1_RE (a span function; lookahead by hand), COMPACT_MARK / _MIN_CHARS / _COLD_S, claude_session_file, compact_strip (Err for a non-JSON line), SURGERY_MODES, session_surgery(_path, _log_path, _report, _log, _chat, _cli), session_context_tokens, swarm_compact (swarmlife.rs). 13641-13976 swarm_compact_move, swarm_spawn, SWARM_CONTINUE_*, swarm_runs, swarm_new_runs, SWARM_CUT_OFF_RE, swarm_run_path, swarm_spawn_host, swarm_run_cli, SWARM_STREAM_*, agy_stream_args, swarm_stream_cli, swarm_env, swarm_log_tail, swarm_agy_dirs, AGY_CONVERSATION_RE, SWARM_UNCLAIMED_PROMPT, swarm_host_conversation, swarm_unclaimed_dead (swarmrun.rs; the loop runs current_exe, not python <file>; its sys.stdout swap is RUN_LOG; r4 stub gitfile_dirs); next: 13977 swarm_wake

Notes for the leader:
- PM-035 Rust-only fix (not done; Python behaviour ported as is): worktrees should inherit the main checkout's work mode. The place is swarm_launch in r3/swarmlife.rs, where the worker's trust record is written with save_trust(norm_real_path(wt_path), {...}) from the leader's record `lead`: copy the leader's work-mode fields into that record (and wherever the worktree's own state.json is seeded) there.
- swarm_launch's [WATCH] line names current_exe where Python named its own file after `python`.
- JSON written through dumps_noascii / dumps has sorted keys until preserve_order (PM-028).
