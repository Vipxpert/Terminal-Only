# Plan: Rust Migration of llm_harness

A living decision record (from `@PLAYBOOK plan-project`). It holds the vision, codebase audit, architecture options, milestones, and open decisions for migrating `llm_harness` from Python to Rust.

## Vision

Replace the 26k-line single-file Python `harness.py` with a fast, single-binary Rust implementation (`llm_harness`) that eliminates Python startup overhead (`harness_launcher.py` bytecode caching), eliminates Windows Python / Store App Execution Alias friction (`python_check.py`), and gives compile-time safety across the state, git, rule, and tree engines — while staying 100% compatible with existing `.llm_harness/` state files, `workflow_commands.txt`, adapters, and CLI behavior throughout the migration.

Non-goals:
- A big-bang rewrite that freezes feature work or diverges from `main` for months;
- Changing on-disk `.llm_harness/` JSON/markdown formats or breaking existing chat scripts;
- Dropping `harness.py` before the CLI conformance suite passes against the Rust binary.

## Codebase Audit (2026-12-17)

- **`harness.py`**: 26,121 lines, 1,161 top-level functions/classes, **zero third-party dependencies** (16 Python stdlib modules only: `atexit, base64, contextlib, fnmatch, functools, glob, hashlib, json, os, re, shutil, subprocess, sys, time, warnings, zlib`).
- **`harness_launcher.py`**: 68 lines (exists purely to cache compiled Python bytecode for startup speed).
- **CLI surface**: 54 `--*` flags in `main()` plus the stdin `@SCRIPT` directive engine.
- **Test suite (`tests/`)**: **364 suites total**:
  - **222 pure CLI/subprocess suites** that invoke `[HARNESS]` as a black-box process — these can validate the Rust binary directly once `tests/run_all.py` accepts a native binary path.
  - **142 Python-import suites** that `import harness` directly for internal unit checks — these map to Rust unit tests (`cargo test`) as each module is ported.
- **Docker sandbox**: `harness.py:19010` already maps `Cargo.toml` -> `rust:1`. Running both `cargo test` and `tests/run_all.py` in one sandbox requires both `cargo` and `python3` in the container.

## Architecture Options

### Option A (Recommended): Strangler Fig — Rust CLI Front-End with Transparent Python Fallback
- **Shape**: A Cargo workspace under `rust/` (`crates/harness-cli`, `crates/harness-core`, `crates/harness-fs`, `crates/harness-rules`, `crates/harness-git`, `crates/harness-tree`, `crates/harness-desk`). The compiled `llm_harness` binary handles ported flags/directives natively and transparently forwards any unported flag/directive to `harness.py` (preserving stdin/stdout/exit code).
- **When it fits**: Active repo with 26k lines and 364 tests where shipping incrementally without freezing features is essential.
- **Cost**: Small temporary bridge layer during M0-M3; dual maintenance only for boundaries being actively migrated.
- **Biggest risk**: Subtle stdout/formatting drift between Rust and Python on shared JSON state (`sessions.json`, `scopes.json`, `notes.md`). Mitigated by running the 222 black-box CLI suites against the Rust binary on every milestone.

### Option B: PyO3 Native Extension (`_harness_rs`) Inside `harness.py`
- **Shape**: Keep `harness.py` as the CLI and move hot loops (KB scan, tree check, script parser) into a PyO3 extension.
- **When it fits**: If startup/runtime speed were the only goal.
- **Cost & risk**: Keeps the Python dependency and Windows Store-alias friction intact; adds wheel/ABI build complexity per Python version.

### Option C: Clean-Room Full Rewrite Before Cutover
- **Shape**: Port all 26k lines before switching any user or test over.
- **Cost & risk**: Highest risk — ongoing `harness.py` features and bug fixes cause continuous drift before any value ships.

## Proposed Decisions (Pending Owner Approval)

1. **Adopt Option A (Strangler Fig)** in `rust/` inside this repository, keeping `harness.py` working until M4 cutover.
2. **Use the 222 pure CLI suites in `tests/` as the primary behavioral spec** (zero behavior drift on stdout/exit codes/state files), and port the 142 internal-import tests to `cargo test` module-by-module.
3. **Keep crate dependencies minimal and pure-Rust** (`serde`/`serde_json`, `regex`, `globset`, `sha2`, `flate2`, `fs2`) so static builds work cleanly across Windows, Linux, and macOS without native C toolchains.
4. **Use Docker for Rust builds/tests** (`rust:1` or a minimal `rust+python3` dev Dockerfile) so local host Rust setup is optional.

## Milestones (Riskiest Unknown First)

### M0 — Docker Toolchain, Dual-Runner Harness & Crate Skeleton
- **Risk retired**: Can we build/test Rust cleanly in Docker AND run `tests/run_all.py` against a compiled binary with transparent fallback to `harness.py`?
- **Done when**:
  - `rust/Cargo.toml` workspace compiles in Docker (`cargo test` passes);
  - `tests/run_all.py` accepts a native binary and passes a smoke subset via the Rust binary;
  - `--version` and `--help` execute natively in Rust (<15ms startup) and unported commands delegate transparently to `harness.py`.

### M1 — Script Parser, File Engine & Read-Only Directives
- **Done when**:
  - `@SCRIPT` parser, `@LIST_DIR`, `@LIST_RECURSIVE`, `@FIND`, `@GREP`, `@PROBE` (`Lines`, `Scope`, `Tree`), and file edit/undo directives (`@FILE`/`@HUNK`/`@NEW_FILE`/`@TEXT_REPLACE`/`@DELETE_FILE`/`@RENAME`/`@UNDO`) run natively in Rust;
  - All corresponding CLI suites in `tests/` pass natively without Python fallback.

### M2 — Layered Rules, Notes, Verdicts, KB & Tree Engine
- **Done when**:
  - `workflow_commands.txt` parser, layered rule engine (`@RULE_GO`, `@RULE_EXPAND`, `@RULE_DISCARD`, `--context-export`/`--context-import`), `@NOTE_*`, `@VERDICT*`, `@KB`, `@TREE` (`check`/`sync`/`fix`), and footer rendering run natively in Rust;
  - All rules/layered/tree/KB/verdict CLI suites pass natively.

### M3 — Git Gate, Sessions, Coordination & Trust/Sandbox
- **Done when**:
  - `@GIT_*`, `@SESSION`/`@SCOPE`/`@SPLIT`/`@DELEGATE`/`@BORROW`/`@MESSAGE`, `--trust` checkpoints, `--update-guard`, and Docker sandbox execution run natively in Rust;
  - All git, session, coordination, and trust CLI suites pass natively.

### M4 — Desk, Swarm, Web UI, Distribution & Python Retirement
- **Done when**:
  - `--desk`, `--menu`, `--swarm-*`, HTML session tree/home generation, and `run.cmd`/`run.sh` binary install/update work end-to-end;
  - All 222 CLI suites pass purely in Rust (fallback removed) and remaining unit coverage from the 142 import suites is ported to `cargo test`;
  - Prebuilt release binaries (Windows/Linux/macOS) or local build path are documented and verified.

## Proposed Tree Nodes (`docs/trees/tree_master.txt`, upon approval)

```text
  |-- rust/
  |   |-- Cargo.toml (Workspace manifest for the Rust harness crates)
  |   |-- crates/
  |   |   |-- harness-cli/ (Binary entry point, arg dispatch, and M0-M3 Python fallback bridge)
  |   |   |-- harness-core/ (Script parser, JSON state & lock helpers, session/scope/note models)
  |   |   |-- harness-fs/ (File probes, grep/find, hunk/text edits, atomic undo journal)
  |   |   |-- harness-rules/ (workflow_commands.txt parser, layered rule engine, KB, verdicts, footer)
  |   |   |-- harness-tree/ (Architecture tree parser, check, sync, deterministic fix)
  |   |   |-- harness-git/ (Git gate, merge/pull/commit/pick guards, trust checkpoints, update guard)
  |   |   |-- harness-desk/ (Desk queue/proxy, TUI menu, swarm runner, HTML UI generator)
```

## Progress

- **2026-12-17 (M0 + M1a scaffolded, compile/test pending in Rust Docker):** created `rust/Cargo.toml` workspace (`harness-core`, `harness-fs`, `harness-cli`), `rust/Dockerfile.dev` (`rust:1-bookworm` + `python3` + `git`), initial ports of `@SCRIPT` parser, `hunk` / `LINE EDITS` engine, `merge_tokens_text()`, read-only FS probes, and Strangler Fig CLI fallback to `harness.py`. All skipped conversions, nuances, and verification gaps are logged in `docs/rust-migration-log.md`.

## Open Questions for Owner

1. **Architecture**: Approve Option A (Strangler Fig in `rust/` with transparent `harness.py` fallback during M0-M3)?
2. **Distribution**: For end users (`run.cmd`/`run.sh`), should updates download prebuilt GitHub Release binaries (zero toolchain required) with local `cargo build` only for contributors?
3. **Session split**: Start M0 in a dedicated `@SPLIT rust-m0` session with a `rust+python3` Docker sandbox image once you approve this plan?
