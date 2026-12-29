# Trial A of the worker server: the steps

For `hala:pla-worker-developer`, trial A of `docs/specs/mcp-worker.md` section 5: a run that revises a single-file page (`base.html` and a screenshot are given), the brain uses `probe`, `view` and `scoped_edit`, and their own worker tests the result.

Only commands that `mcptrial-qa` ran itself stand under "Run here". What has not run yet stands under "Waits on http.rs" and is not a tried recipe.

## 1. Run here (2026-12-29)

In the `llm-harness-rust-dev` Linux sandbox, from a clean copy of a commit in a fresh, empty folder per commit, so a worker's uncommitted files never count:

    mkdir -p /tmp/qa-<commit>
    git archive <commit> rust | tar -m -x -C /tmp/qa-<commit>
    cd /tmp/qa-<commit>/rust
    export CARGO_TARGET_DIR=/tmp/qa-target
    cargo test --offline -p harness-mcp
    cargo check --offline -p harness-mcp --all-targets --target x86_64-pc-windows-gnu

`tar -m` matters: without it every file keeps its commit time, which is older than a shared target folder's last build, so cargo reuses the old library and reports errors (or passes) that belong to another commit. It happened here once, on 78cd69d.

Later commits, checked this way (Linux tests run; Windows checked, not run), all passed with Windows clean: 4c2bf72 layers, 17 lib and 10 layer tests; ac2b67a with e6d0576 reads, 10 lib and 8 tool tests; 5dc15ea edits, 18 lib, 11 edit and 6 guard tests.

Results at d0d28d3 (the job part, the edit history, rmcp):

- `cargo test`: 10 passed, 0 failed (run, journal and jobs unit tests).
- Windows check: no error. `rmcp` was really compiled for Windows (a `librmcp-*.rmeta` under `/tmp/qa-target/x86_64-pc-windows-gnu/debug/build/rmcp/`), which answers the spec's open check "that it builds for Windows with our cross-compiler".
- Warnings only: `axum`, `globset`, `layered-content`, `rmcp` and `walkdir` are declared but not used yet; `reads.rs`, `edits.rs` and `layers.rs` are still empty, and there is no `http.rs`.

The whole run over HTTP is `rust/crates/harness-mcp/tests/trial.rs`. Until a binary serves `--mcp-http` its two tests print `SKIPPED` and pass (run here, with the test file on top of d0d28d3: 12 passed, Windows check clean). With such a binary:

    HARNESS_MCP_BIN=<path to llm_harness> cargo test --offline -p harness-mcp --test trial -- --nocapture

The second test, from mcpsafety-qa's review (PM-654), checks that the same request sent twice at the same moment changes the file once, that two different edits at the same moment are both kept and each undoes on its own, and that `NUL.txt`, `a.html:x` and `name.` are refused and never created.

It checks, in order: two runs made with `--mcp-run create`; no token gets 401 with no run id in the answer; a wrong `Origin` gets 403; GET gets 405; `tools/list` holds `probe`, `grep`, `view`, `scoped_edit` and `undo`; `probe` gives the text and a hash; `view` gives a picture; `scoped_edit` with `request_id` and `expect` changes the page; the same request again gives the same answer and changes nothing; the same id with other content, and a stale `expect`, are refused; `undo` restores the page; run A cannot read run B's file by name, by `..` or by `grep`, nor B run A's; a withdrawn token and an ended run's token get 401.

## 2. Waits on http.rs

Written from the spec, not run. Each becomes a step of section 1 once it has run here.

1. On the Hatchet worker's machine (Linux with Docker first, spec 7.1): `llm_harness --mcp-http --profile worker`, listening on 127.0.0.1 only.
2. Make the run with `llm_harness --mcp-run create`: the parent's page copied to `workspace/base.html` and checked by SHA-256 (spec 3.6), the screenshot beside it. It gives the run's token once.
3. A TLS front (a private network or a private HTTPS front, spec 7.2) forwards to that port.
4. On the Mac, an MCP config file whose `headersHelper` reads the token from the environment, never written into the file (spec 4.7); then `claude -p --tools "" --mcp-config <file> --strict-mcp-config` with the adjustment prompt.
5. The brain calls `probe` on `base.html`, `view` on the screenshot and `scoped_edit`; the requester's own worker tests the page.
6. `llm_harness --mcp-run end <run>`: the token is refused from then on.

Open: the exact options of `--mcp-run` and the route, from mcpserver-developer's `admin.rs` and `http.rs`. They live only in `Server` of `tests/trial.rs`.
