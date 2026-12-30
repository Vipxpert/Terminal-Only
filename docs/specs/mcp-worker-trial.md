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

## 2. The server by hand (run 2026-12-29, Linux sandbox, with curl as the client)

1. Start it; it says `listening on http://127.0.0.1:8931/mcp`:

       llm_harness --mcp-http --profile worker --listen 127.0.0.1:8931 --state <runs folder>

2. Make a run. `--state` is the same folder as the server's. The answer holds `run_id`, `root` (the run's workspace) and `token`, which is given only this once:

       llm_harness --mcp-run create --state <runs folder> --ttl 3600 --goal "Revise level 3" --from-page <page.html> --page-sha256 <its hash> --layers <pla project> --stack phaser --json

   The page becomes `base.html` in the workspace. Copy a screenshot into `root` beside it. `--layers` takes the pla project, its `src/`, or one folder that holds the rule files; `layer_triggers` names a folder that holds none.
3. Each request is a POST to `/mcp` with `Authorization: Bearer <token>`, `Content-Type: application/json` and `Accept: application/json, text/event-stream`. Answered so: `initialize`, `tools/list` (`probe`, `grep`, `view`, `scoped_edit`, `undo`, `layer_triggers`, `layer_open`, `layer_close`, `brief`, `job_start`, `job_status`, `job_stop`), `layer_triggers` and this edit, whose `old` and `new` are whole lines:

       {"request_id": "e1", "edits": [{"path": "base.html", "expect": "<hash from probe>", "old": "<title>Level 3</title>", "new": "<title>Level 3, easier</title>"}]}

   An edit that was refused comes back with `isError: true` and says which line did not match.
4. End the run: `llm_harness --mcp-run end <run_id> --state <runs folder>`. Its token gets 401 from then on and its jobs are stopped.

One run may have 8 calls under way; one more is refused with "too many calls at once".

## 3. Not run yet

- A real chat as the client: an MCP config file whose `headersHelper` reads the token from the environment, never written into the file (spec 4.7), then `claude -p --tools "" --mcp-config <file> --strict-mcp-config` with the adjustment prompt.
- A real Docker job through `job_start`: the tests use a stand-in for Docker.
- The server on Windows: it compiles there, its tests ran on Linux only.
- A TLS front (a private network or a private HTTPS front, spec 7.2) that forwards to the port, for a brain on another machine.
