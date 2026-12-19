# Porting harness.py to Rust: the engine

Owner decision (2026-12-19): the Python harness goes away once Rust does everything it does. The test suites in `tests/` are the spec: a suite passes against Rust only when Rust prints the same text, writes the same files and exits with the same codes as harness.py. Earlier Rust work (`harness-cli/src/native.rs` and the crates around it) was a fresh rewrite with its own output, so it cannot reach that; the engine is a faithful, function-by-function translation instead.

## Layout

- `rust/crates/harness-core/src/engine/`: the port. `mod.rs` re-exports every range, so any ported function is `crate::engine::<python name>`.
- `engine/common.rs` (leader): the Python standard library pieces whose behaviour shows in output or files: `dumps` (json.dumps / dump, ensure_ascii, indent, sort_keys), `load_json`, `save_json`, `sha1_hex`, `sha256_hex`, `pack` / `unpack` (base64 + zlib), `now`, `localtime` / `strftime`, `which`, `fnmatch` / `fnmatchcase`, `normcase`.
- `engine/r1` .. `engine/r4`: one range of harness.py each, one worker each.
- `src/bin/llm_harness_engine.rs`: the program; it calls `engine::r4::main()` (harness.py `main()`).

| range | harness.py lines | from | to |
|---|---|---|---|
| r1 | 1-6633 | constants, `apply_line_edits` | just before `hold_max_s` |
| r2 | 6634-13263 | `hold_max_s` | just before `swarm_launch` |
| r3 | 13264-19907 | `swarm_launch` | just before `claude_plugin_ids` |
| r4 | 19908-26514 | `claude_plugin_ids` | `main` and the `__main__` block |

## Rules for a range worker

1. Translate every top-level `def`, `class`, constant and module global of your range, in file order, into files under your `rN/` folder (one file per Python section, e.g. `rN/io.rs`), declared in `rN/mod.rs` with `pub mod x; pub use x::*;`. Keep the Python names (snake_case functions, UPPER_CASE constants).
2. Same behaviour, not a redesign: every printed line, file written and exit code as harness.py has them, byte for byte. Keep each `# Comment (...)` line above the same code as `// Comment (...)`.
3. Types: idiomatic Rust where the shape is clear (String, Vec, Option, tuples for Python tuples); state read from JSON files stays `serde_json::Value`. Python default arguments become explicit parameters (`Option<T>` where Python passes None).
4. Module globals that Python reassigns at run time (CURRENT_SESSION, WORKSPACE_NOTES_DIR, ...) become `pub static NAME: std::sync::Mutex<..>` (or `LazyLock`) in the range where Python first assigns them; list them at the top of `rN/mod.rs`.
5. A call to a function outside your range: call it by its Python name; if it is not ported yet, add it to `rN/stubs.rs` as `pub fn name(<your best-guess signature>) -> <type> { unimplemented!("PORT-STUB rK name") }`. Never implement another range's function. The leader removes stubs and reconciles signatures when ranges merge.
6. The standard library: `engine::common` and `std`. Missing something whose behaviour matters (a format, an encoding): message the leader. Add no crate (rust/Cargo.lock belongs to another chat).
7. Regular expressions: the `regex` crate. About 27 patterns in harness.py use lookaround or backreferences, which it does not support: write that logic by hand, with a `// Comment (workaround): regex crate has no lookaround; was r"..."`.
8. Tests: `cargo test --manifest-path rust/Cargo.toml -p harness-core --offline -j 2 engine::rN` (run `cargo fetch --manifest-path rust/Cargo.toml` alone first when the sandbox says its cache is empty). Port the cheap logic checks of the `tests/*_test.py` suites that import harness.py for your functions as `#[test]`s.
9. Commit after each section with `feat(engine): port <section> (harness.py Lx-Ly)`, only files under your `rN/`; keep `rN/PROGRESS.md` listing the line ranges done and anything skipped or uncertain.
10. When the range is done (or blocked), message the leader with what is done, the stubs you left, and anything skipped.

## Acceptance

When all ranges are merged and stubs gone: `python3 tests/run_all.py tools/rust_harness_shim.py` with `LLM_RUST_BIN` set to the built `llm_harness_engine` (the Python fallback cut off). Baseline of the earlier Rust binary: 54 of 374 suites. Then the install and the host hooks switch to the Rust program, and harness.py is removed.
