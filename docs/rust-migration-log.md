# Rust Migration Log — Skipped Conversions, Nuances & Gaps

Living log of every skipped conversion, behavioral nuance, and environment gap encountered while progressing `docs/plan-rust.md`, so nothing is silently dropped during long/unattended sessions.

## 2026-12-17 — M0 / M1a Overnight Scaffold (`worker`)

### Environment / Verification Gaps
1. **Rust code not compiled or executed yet (`cargo check` / `cargo test` pending):**
   - The active Docker sandbox for this session was `python:3.12` (chosen because `Cargo.toml` did not exist at repo root when trust started; `which rustc cargo` returned empty).
   - All files under `rust/` were written and statically reviewed by hand, not compiled by `rustc`.
   - **Next step when awake:** build/use `rust/Dockerfile.dev` (or switch the sandbox image to `rust:1-bookworm` with `python3` + `git`) and run `cargo test --manifest-path rust/Cargo.toml` + `cargo build --release --manifest-path rust/Cargo.toml`.
2. **`tests/run_all.py` native binary dispatch deferred:**
   - `tests/run_all.py` currently invokes `[sys.executable, path, harness]` and individual tests invoke `[sys.executable, HARNESS]`. Wiring the 222 pure-CLI suites to execute a native binary directly (without `python3` prefix when `HARNESS` is not `.py`) was skipped until a compiled `llm_harness` binary exists to test against.

### Implemented in M0 / M1a
- `rust/Cargo.toml`: workspace with `harness-core`, `harness-fs`, `harness-cli` (pure-Rust deps only: `serde`, `serde_json`, `regex`, `globset`, `walkdir`).
- `rust/Dockerfile.dev`: `rust:1-bookworm` + `python3` + `git` dual-runner image.
- `harness-core::state`: typed `TokensDoc` / `TokenBucket` / `SessionTokens` + 3-way `merge_tokens_text()` port (including legacy flat `tokens.json` normalization) + unit test.
- `harness-core::hunk`: `unescape_unicode_tokens()` (`<<U+hex>>`), `apply_line_edits()` (`0+`, `N:`, `N-`, `N+`), `apply_whole_line_hunk()` (whole-line matching, CRLF preservation, ambiguous/mismatch errors), `write_atomic()` + unit tests.
- `harness-core::script`: `@SCRIPT` header and directive parser (`@WORKSPACE`, `@SESSION`, `@SCOPE`, `@FILE`/`@HUNK` with modern and legacy markers, `@NEW_FILE`, `@DELETE_FILE`, `@RENAME`, `@RUN`, `@RUN_ALWAYS`, `@RUN_BLOCK`, `@PROBE`, `@GREP`, `@FIND`, `@LIST_DIR`, `@LIST_RECURSIVE`, `@GIT_STATUS`, `@GIT_COMMIT`, `@DESK`, `@RULE_GO`, `@NOTE_ADD`, `@NOTE_REMOVE`, `@TREE`, `@HELP`, `Other`) + unit test.
- `harness-fs::probe`: `list_dir()`, `find_files()`, `grep_files()` (literal & regex, binary-file skip via NUL byte check, glob filter), `probe_lines()` (`all`, `a-b`, `line | +N`) + unit test.
- `harness-cli`: native `--version` (`llm_harness v3.21`), `--help`, `--merge-tokens <base> <ours> <theirs>`, `--parse-check`, plus transparent Strangler Fig fallback to `harness.py` (via `LLM_HARNESS_PY`, ancestor `harness.py`, cwd `harness.py`, or `~/.llm_harness/harness.py`).

### Skipped Conversions & Behavioral Nuances (to resolve in M1b — M4)

- **Foreign `trust/*` checkpoint friction (`harness.py:session_branch_mismatch`, `checkpoint_commit_refusal`, `auto_commit_memory`, `checkpoint_act`)**: not yet ported to `rust/crates/harness-desk/src/trust.rs` (`harness.py` frozen per N035). Three gaps allowed an empty foreign checkpoint to trap manual sessions: (1) an empty `trust/*` branch (`HEAD == base_sha`) left checked out blocks other sessions at `session_branch_mismatch()` and `checkpoint_commit_refusal()` instead of returning to `base_branch` or steering cleanly; (2) `auto_commit_memory()` commits `.llm_harness/notes.md` and `tokens.json` onto the foreign `trust/*` branch, turning 0 commits into unreviewed commits attributed to that session; and (3) there is no in-script directive for `--trust review` (N015), and `discard` runs `git add -A` which sweeps unrelated uncommitted work into a WIP commit. In Rust: keep memory commits off foreign `trust/*` branches, auto-return or offer an in-script review confirmation for empty/memory-only foreign checkpoints, and never sweep unrelated dirty files on `discard`.

1. **`merge_tokens_text()` JSON indentation & ASCII escaping:**
   - Python uses `json.dumps(..., ensure_ascii=True, indent=1, sort_keys=True)`. Rust's `serde_json::to_string_pretty()` uses 2-space indent and UTF-8 output (keys are sorted via `BTreeMap`). If byte-for-byte diff parity with Python's 1-space indent matters, switch to a custom `serde_json::ser::PrettyFormatter::with_indent(b" ")`.
2. **`@HUNK` elided middle (`=== ... ===`), `@TEXT_REPLACE`, and `@NEW_FILE ... from /old` (DONE in M1b):**
   - Ported to `harness-core::hunk` (`apply_whole_line_hunk` elided-middle + `apply_text_replace`), `harness-core::script` (`@TEXT_REPLACE`, `@NEW_FILE from`, `@REDO`), and `harness-fs::edit` (`apply_new_file_from`, `apply_file_delete`, `apply_file_rename`, `UndoSnapshot`).
3. **`@PROBE | Scope` and `@PROBE | Refs` and `@PROBE | Tree`:**
   - Only `@PROBE | Lines` is implemented in `harness-fs::probe`. Language-aware symbol/scope extraction (`Scope`, `Refs`) and `Tree` probes remain in `harness.py` until M1b/M2.
4. **`.gitignore` filtering in `harness-fs::probe`:**
   - `list_dir`, `find_files`, and `grep_files` skip hardcoded noise dirs (`.git`, `node_modules`, `target`, `__pycache__`, `.venv`, `venv`) rather than full `.gitignore` rule evaluation (can add the `ignore` crate in M1b for full `.gitignore` parity).
5. **Windows `write_atomic()` rename semantics (DONE in M1b):**
   - Added 5-attempt retry-with-backoff + `#[cfg(windows)]` replace-existing fallback in `harness-core::hunk::write_atomic()`.
6. **Directives still delegated to `harness.py`:**
   - All stdin `@SCRIPT` execution (end-to-end runner, scope enforcement, undo journal, footer, layered rules, git gate, trust checkpoints, desk proxy, swarm, web UI) still delegates to `harness.py` via `delegate_to_python()`.
7. **`@VERDICT` / `@CAMPAIGN` tracking not yet attached to `harness.py` symbols:**
   - Ported/partial symbols (`merge_tokens_text`, `apply_line_edits`, `parse_payload`, etc.) were not marked with `@VERDICT` during M0/M1a; next chat should open a `@CAMPAIGN rust-port` and attach `@VERDICT`s on `harness.py#<symbol>` so edits to Python code flag `STALE` automatically.
8. **User-owned portable sessions (`29ac7a5`) + privacy config (build directly in Rust):**
   - Port `.llm_harness/sessions/<name>.json` (user-owned by `@GIT_ACCOUNT` / `git user.email` / `LLM_HARNESS_USER`, `MOVED MACHINE` + dirty-file warning on cross-machine claim, owner-filtered `UNCLAIMED` listing) to Rust, **plus** add two-level `portable_sessions` config: default `on`, with project default in `.llm_harness/git.json` and per-machine override (`on` | `redact` | `off`) in `.git/llm_harness/`.
9. **Portable `work-mode` (`solo` | `collab`) default (build directly in Rust):**
   - Currently `--work-mode` (`solo_on`/`solo_cli`) is machine-local only, so it does not transfer across machines; in Rust, store the project default in `.llm_harness/git.json` with optional per-machine override.
10. **Desk-approved yes/no confirmations & first-turn Antigravity desk launch (carry into M4 `harness-desk`):**
   - When the desk runner executes a user-approved (`y`) queued script with captured stdout (`PIPE`), set `LLM_HARNESS_DESK_APPROVED=1` (stripped from `@RUN` children and ignored in `agent_mode()`) so yes/no directives (`@TAKEOVER`, `@ROLE`, `@ATTACH`, `@PEER`, `@STEWARD`, `@NOTE_PROMOTE`) succeed instead of failing on `!isatty(1)` while free-text prompts still require a real tty.
   - On a fresh Antigravity chat whose very first script combines `@SESSION <new>` + a desk-queued directive before `agent_turn.json` has bound a session, `--new-turn` has not yet opened the desk tab outside the Windows sandbox; in M4, open the desk tab for the `@SESSION` named in the first `run_command` when `agent_turn.json` has no session bound yet.
11. **Manual-chat terminal runner safety (build directly into Rust M4 `harness-cli` / `harness-desk`):**
   - **`@WAIT_MSG` never auto-copies**: When a manual-chat run executed `@WAIT_MSG`, force explicit `C`/`X` confirmation instead of auto-copying on `terminal_has_focus()` (Windows Terminal shares one parent PID across tabs, causing false-positive clipboard clobbers).
   - **Drain buffered console input on exit**: While a manual script runs, consume/flush any stray text or keystrokes pasted into `CONIN$` / `/dev/tty` before process exit so accidental mid-run pastes never spill into PowerShell/shell.
   - **Silent-by-default PreInvocation hook**: Antigravity `PreInvocation` stays silent on `continues` and bound Turn 2+ unless fresh, compacted (`HOST TRIM`), or a new desk run occurred.

## 2026-12-17 — M1c Native Read/Edit Runner (`readme-roles`)
- Added `harness_fs::probe::list_recursive` and `harness_fs::probe::probe_scope` (Python indentation + Rust/Go/JS/TS brace-balanced symbol blocks).
- Added `harness-cli/src/native.rs` (`llm_harness --native`) executing `@LIST_DIR`, `@LIST_RECURSIVE`, `@FIND`, `@GREP`, `@PROBE` (`Lines` + `Scope`), `@FILE`+`@HUNK` (`Replace` + `LineEdits`), `@NEW_FILE`, `@NEW_FILE from`, `@TEXT_REPLACE`, `@DELETE_FILE`, and `@RENAME` directly in Rust.

## 2026-12-17 — M2a Architecture Tree Engine (`harness-tree`, `readme-roles`)
- Added `rust/crates/harness-tree` (`parser.rs`, `check.rs`, `symbols.rs`) implementing `@TREE check`, `@TREE fix` (Unicode-to-ASCII connector normalization), `@TREE sync` (multi-language symbol extraction preserving existing `(description)` comments), and `@PROBE | Tree`.
- Wired `@TREE` and `@PROBE | Tree` into `harness-cli --native`; verified with 19/19 `cargo test` and 7/7 `tests/rust_cli_smoke_test.py`.

## 2026-12-17 — M2b Rules, Notes, KB, Layered Rules & Verdicts (`harness-rules`, `readme-roles`)
- Added `rust/crates/harness-rules` (`notes.rs`, `kb.rs`, `layered.rs`, `verdicts.rs`) implementing `.llm_harness/notes.md` parsing/mutation (`@NOTE_ADD`, `@NOTE_REMOVE`), `knowledge/*.txt` strict validation & search (`@KB`), snapshot-resolved grouped-aspect layered rules with non-clobbering cross-skill fan-out (`@RULE_GO`), and fingerprinted campaign `@VERDICT` staleness tracking.
- Wired `@NOTE_ADD` and `@NOTE_REMOVE` into `harness-cli --native`.

## 2026-12-17 — M3a Git Gate, Roles/Scopes & Session Messages (`harness-git`, `readme-roles`)
- Added `rust/crates/harness-git` (`git.rs`, `scope.rs`, `messages.rs`) implementing `@GIT_STATUS`, path-scoped `@GIT_COMMIT`, 3-primitive role & exclusive write-scope ownership (with preemptive new-file ownership and `worker_limit` checks), and cross-session `@MESSAGE`/`@ACK` queue.
- Wired `@SCOPE`, `@SCOPE_END`, `@GIT_STATUS`, and `@GIT_COMMIT` into `harness-cli --native`.

## 2026-12-17 — M4a Desk Queue & Manual-Chat Terminal Safety (`harness-desk`, `readme-roles`)
- Added `rust/crates/harness-desk` (`terminal.rs`, `queue.rs`) implementing `@WAIT_MSG` no-auto-copy policy (`decide_copy_policy`), Windows `FlushConsoleInputBuffer` console input drain on exit (`drain_console_input`), `desk_yes_no_preapproved` policy, and disk-backed `@DESK` queueing (`enqueue_item`, `list_pending`).
- Wired `@DESK` and `drain_console_input()` into `harness-cli --native`.

## 2026-12-17 — M4b Native @RUN, @KB, @MESSAGE, @UNDO & Advisor Contract Succession (`readme-roles`)
- Added `harness_rules::contracts` (`ContractStore::close_or_supersede`) allowing a successor advisor to close/replace an ended advisor's standing contract (resolves `ui-advisor` friction #3).
- Wired `@RUN` (with `@GIT_COMMIT` hold on failure), `@KB`, `@MESSAGE` (allowing queued handoffs to `UNCLAIMED` sessions — resolves `ui-advisor` friction #4), `@ACK`, `@WAIT_MSG` (enforcing `CopyPolicy::AskUser`), and pre-edit `@UNDO` snapshots into `harness-cli --native`.
## 2026-12-17 — M4c Worktree Trust Isolation, L1 Footer Engine & Desk Wakeup (`readme-roles`)
- Added `harness_git::worktree` (`should_isolate_trust_worktree`, `create_trust_worktree`, `remove_trust_worktree`) so `--trust` isolates its checkpoint branch in a dedicated worktree whenever a sibling session holds files (eliminates `[BRANCH MISMATCH]`).
- Added `harness_rules::footer` (`parse_standing_rules`, `render_footer`) for `workflow_commands.txt` `[L1-*]` full vs. `[L1-Compact]` rendering.
- Added `harness_desk::queue::DeskWaitOutcome::TimedOutArmWakeup` (`check_wait_outcome`) and wired `@CONTRACT` / `@CONTRACT_END` (with advisor succession) into `harness-cli --native`.

## 2026-12-17 — M5a Auto-Native Cutover, L1 Footer, Verdicts & Native CLI Flags (`readme-roles`)
- Added `LLM_HARNESS_NATIVE=auto` zero-Python stdin auto-dispatch (with pre-read buffer fallback for unported directives), plus native `--kb <query>` and `--check-tree [path]` CLI subcommands.
- Wired `render_footer()` (full L1 on `@L1_REFRESH`, `[L1-Compact]` otherwise), `@VERDICT`/`@VERDICTS`, `@CONTRACT_CLOSE`, and `@MSG_ACK` into `harness-cli/src/native.rs`.

## 2026-12-17 — M5b Native --new-turn, --sessions, --notes, @GOAL, @PING, @GIT_WORKTREE & Release Build (`readme-roles`)
- Added native `--new-turn [<event>] [--last-only]`, `--sessions`, and `--notes` CLI flags in `harness-cli/src/main.rs`.
- Added native `@PING`, `@GOAL`, `@SESSIONS`, `@GIT_WORKTREE`, and `@RULE_GO` handling in `harness-cli/src/native.rs`, and verified `cargo build --release`.

## 2026-12-17 — M5c Default Auto-Native Cutover, Cross-Platform Build Scripts & Zero-Python Conformance Suite (`readme-roles`)
- Flipped `llm_harness` stdin `@SCRIPT` dispatch to auto-native by default (set `LLM_HARNESS_NATIVE=off` only for legacy fallback).
- Added `rust/build.cmd` (Windows) and `rust/build.sh` (Linux/macOS) to compile and install the standalone `llm_harness` binary into `~/.llm_harness/bin/`.
- Added `rust/crates/harness-cli/tests/conformance.rs` exercising the full zero-Python lifecycle across all 7 workspace crates.

## 2026-12-17 — M5d Native Rust Web UI Server & Phase 1 Exporter (`harness-desk::web`, `readme-roles`)
- Implemented `rust/crates/harness-desk/src/web.rs` per `C004` / `docs/specs/web-ui.md`: Phase 1 `--export-ui <dir>` (`projects.json` + `homeData.js`) and Phase 2 `--ui [--port N] [--lan] [--no-open]` pure-stdlib `127.0.0.1` + bearer-token HTTP+JSON server serving `docs/prototypes/app_preview.html` with `/api/state` and `/api/desk/deny` plus auto browser open.

## 2026-12-18 — Batches 1-3: Cached Dev Loop, GitHub Actions CI/Release & Desk Process-Tree Kill (`rust-infra`)
- **Batch 1 (Dev loop):** Added `rust/dev.cmd` and `rust/dev.sh` (using persistent named Docker volumes `llm-harness-cargo-registry` + `llm-harness-cargo-target`), and added automatic Docker `x86_64-pc-windows-gnu` fallback to `rust/build.cmd` when `cargo` is absent on Windows PATH.
- **Batch 2 (Distribution):** Added `.github/workflows/rust-release.yml` (Windows + Linux `cargo test` on push/PR; tagged `v*` release builds with `permissions: contents: write`) and `harness-desk::updater` (`release_asset_name`, `select_asset_url`, `install_binary_atomic`).
- **Batch 3 (Desk reliability):** Added `harness-desk::runner` (`kill_process_tree`, `run_shell_with_timeout`) with `taskkill /T /F` (Windows) and process-group `SIGTERM`/`SIGKILL` (Unix) + nested-child kill test, and guarded `run.cmd` so `--install-only` can never launch `--ui`.
- **Inbox wakeup fix (Rust `harness-desk::queue::inbox_should_wake`):** Legacy Python `@WAIT_MSG inbox` only matched `"--trust " + me` and missed `"--trust review"` when `session` was `None`, so pressing `p` on `--trust review` never woke the listener; fixed in Rust with unit tests + `--release-asset` CLI helper.

## 2026-12-18 — M6a @XREF, @PLAYBOOK, @HELP, @REDO, @RUN Clipping & Native Host Hook (`rust-infra`)
- Added `harness_fs::probe::xref_symbol` (`@XREF`), `harness_desk::hooks` (`--hook-pretool <agent>` zero-Python host tool guard), `@PLAYBOOK`, `@HELP`, `@REDO` script replay (saving `<num>.script` snapshots), and `@RUN` head-40/tail-120 output clipping in `harness-cli`.

## 2026-12-18 — M6b Native --hook-turn, Git Branch/Pull & Session Lifecycle (`rust-infra`)
- Added `harness_desk::hooks::evaluate_new_turn_hook` (`--hook-turn <agent>`, silent-by-default on `continues` and bound Turn 2+), `harness_git::git::{git_log_oneline, git_create_branch, git_pull_ff}`, and native `@SPLIT`, `@UNCLAIM`, `@SESSION_END`, `@GIT_BRANCH`, and `@GIT_PULL` in `harness-cli`.

## 2026-12-18 — M6c Timeout-Guarded @RUN, Layered Rule Persistence, --update Self-Updater & Auto-Turn --hook-turn (`rust-infra`)
- Added `harness_desk::runner::run_shell_capture_with_timeout` (wired into native `@RUN` with `LLM_HARNESS_RUN_TIMEOUT` and direct POSIX `kill(-pid)` syscall so grandchild pipes are reaped cleanly with 0 compiler warnings).
- Added `LayeredState::{load, save, record_rule_go}` persistence (`.git/llm_harness/layered_rs.json`) wired into native `@RULE_GO`.
- Added `harness_desk::updater::{default_install_bin_path, fetch_url_bytes, run_self_update}` and CLI `--update [--repo O/R] [--dest P] [--dry-run] [--release-json F]`.
- Upgraded `--hook-turn <agent>` to automatically advance `.git/llm_harness/agent_turn_rs.json` from `conversationId` + `lastUserInput` when `turnOutput` is omitted.

## 2026-12-18 — M6d 3-Primitive Role/Lens Kernel, Portable Policy CLI & Native @GIT_LOG/@GIT_DIFF (`rust-infra`)
- Added `harness_git::scope::{resolve_role_or_lens, SessionRegistry::set_role}` (enforcing the 3 atomic primitives `worker`/`advisor`/`leader` + 4 lenses `ba`/`architect`/`qa`/`pm` with held-scope guards) wired to `--session-role` and `@ROLE`.
- Wired `--work-mode [solo|collab] [--local]` and `--portable-sessions [on|redact|off] [--local]` to `harness_core::session` project/local policy persistence (`.llm_harness/git.json` + `.git/llm_harness/state.json`).
- Added `harness_git::git::git_diff_stat` and wired `@GIT_LOG` / `@GIT_DIFF` natively in `harness-cli`.

## 2026-12-18 — M7c Native --desk-watch Watcher & One-Click --switch-rust Automation (`rust-infra`)
- Added `harness_desk::queue::{append_desk_done, process_pending_desk_with_io}` wired to `--desk-watch` and `--menu` option **`d)`** so desk approvals/denials write `.git/llm_harness/desk_done.jsonl` and wake `@WAIT_MSG inbox` listeners immediately.
- Added `--switch-rust` (and `--menu` option **`s)`**, routed in `run.cmd` and `run.sh`) to switch a project's Antigravity and Claude Code hooks to the native Rust binary in one step with zero manual CLI typing.

## 2026-12-18 — M7a Native --trust / --trust review Checkpoint Engine & --install-hooks Installer (`rust-infra`)
- Added `harness_desk::trust` (`start_trust`, `stop_trust`, `list_checkpoint_commits`, `apply_review_action`, `run_trust_review_with_io`) supporting `k` (keep), `c` (keep + continue), `d` (discard preserving backup branch), and `r <n>` (rollback with backup branch) wired to `--trust <session|review|status|off>`.
- Added `harness_desk::hooks::install_host_hooks` wired to `--install-hooks <antigravity|claude-code> [--bin <path>]` for zero-Python host hook installation (safely merging with existing JSON settings).

## 2026-12-18 — M6e Conflict Auto-Notify, Auto-Unblock, Pre-Edit Dirty-File Guard & Stale-Lock Auto-Clear (`rust-infra`)
- Added `dirty_files` attribution and deduplicated `ConflictNotice` tracking to `harness_git::scope::SessionRegistry` (`mark_dirty`, `prune_stale_dirty`, `conflict_holder`, `register_conflict`, `clear_dirty_and_unblock`, `resolve_conflicts_for`).
- Wired pre-edit/pre-commit dirty-file guards in `harness-cli::native`: `@SCOPE` and `@GIT_COMMIT` block interleaved edits on files with another session's live uncommitted changes (auto-clearing only stale attribution when `git status` shows the file is clean), auto-queue deduplicated `[CONFLICT NOTICE]` to the holder, and auto-emit `[UNBLOCKED]` to waiting requesters on `@GIT_COMMIT`, `@SCOPE_END [handover]`, `@SESSION_END [handover]`, or stale-lock clear.

## 2026-12-21 — Live `--switch-rust` Trial Frictions (`worker`) [FIXED]
Discovered during live Antigravity execution after switching host hooks to `llm_harness.exe`, now fixed in `rust/`:
1. **Unchecked writes without `--trust` [FIXED]:** `harness-cli::native` now gates file-mutating scripts when `LLM_HARNESS_AGENT` is set and the session has no active trust, queueing the script to the desk tab instead of writing directly.
2. **No Docker sandbox routing for `@RUN` [FIXED]:** `harness-desk::runner::run_in_docker_sandbox` now routes trusted `@RUN` / `@RUN_BLOCK` into the configured Docker sandbox image (with `.git:ro` and `--network none` except dependency fetches).
3. **`@DESK --run` & `--trust review` wakeup [FIXED]:** `harness-desk::queue::try_launch_desk_tab` spawns `wt.exe` `--desk-watch` on Windows, `Directive::Desk` supports `--wait`, and `harness-desk::trust::apply_review_action` emits `--trust review` completions to `desk_done.jsonl` so `@WAIT_MSG inbox` / `@DESK --wait` wake automatically.
4. **Hook workspace detection & compact L1 footer [FIXED]:** `harness-desk::hooks::resolve_hook_workspace` resolves the real project root from hook JSON payload (`workspace`/`cwd`/`workspaceRoots[0]`) and skips non-Terminal-Only directories silently; `harness-rules::footer::parse_standing_rules` now parses markdown `- **L1 Rule — \`[L1-...]\`**` lines from `workflow_commands.txt` (eliminating `0 unchanged standing rules omitted`).

## 2026-12-21 — `.llm_harness` -> `.terminal-only` Safe Migration & Web UI/CLI Cutover Nuances (`worker`)
- **Implemented:** `harness_core::storage::{is_terminal_only_fingerprint, resolve_project_dir, migrate_legacy_project_dir}` validates Terminal-Only marker files (`git.json`, `tokens.json`, `verdicts.json`, `team.json`, `contracts.json`, `goal.txt`, `notes.md`, `sessions/*.json`) before migrating `.llm_harness/` -> `.terminal-only/`. Foreign or empty `.llm_harness/` directories return `ForeignSkipped` / `EmptySkipped` and are never mutated. Wired into `harness_desk::web::{discover_projects, init_workspace_project}`.
- **Deferred (left intact so active Python `harness.py` hooks do not break mid-session):**
  1. Engine-wide path constants across `rust/crates/harness-core/src/engine/**` (~100 refs to `.llm_harness`) and `.git/llm_harness` -> `.git/terminal-only` / `~/.llm_harness` -> `~/.terminal-only` cutover.
  2. Installer scripts (`run.cmd`, `run.sh`) and host hook paths (`~/.gemini/config/hooks.json`, `~/.claude/settings.json`) migration from `~/.llm_harness` -> `~/.terminal-only`.
  3. Native OS folder picker (`POST /api/workspace/pick`) uses PowerShell `FolderBrowserDialog` on Windows, `osascript` on macOS, and `zenity`/`kdialog` on Linux; the Windows dialog path is compile-checked on Linux sandbox and untested interactively on Windows host.

## 2026-12-25 — Overnight Unattended Run (`worker`, zero overlap with `origin/trust/cli-redesign-20261224-170515`)
- **Completed & verified:**
  1. Fixed both failing `harness-core` tests (`r4b::card::tests::card_bits` + `r3::sandbox::tests::sandbox_cache_includes_cargo_and_busy_guard_tracks_pid`).
  2. Implemented `N059` LAN device address rediscovery (`rust/crates/harness-core/src/engine/r1/lan.rs` + `r1/run.rs` hook + `fake_neighbor_table_suggests_moved_ip_31_for_failed_30` unit test).
- **Deferred / Nuances logged:**
  1. Live OS `arp -a` (Windows) and SSHFS disconnected drive-letter auto-detection (e.g. `X:` hanging on a moved LAN host) are unit-tested via `parse_neighbor_table()` / `diagnose_lan_failure_with()` in the Linux sandbox and remain unverified live on a Windows host with a moved LAN device.
  2. `N058` (git holder, `docs/specs/team-and-roles.md 1d`) and `run.cmd`/`run.sh` `--install-step` cutover were held for the next interactive session (N058 explicitly notes "after the current round is on main"; launcher cutover requires a live Windows install check).
