# Trial A of the worker server: the steps

For `hala:pla-worker-developer`, trial A of `docs/specs/mcp-worker.md` section 5: a run that revises a single-file page (`base.html` and a screenshot are given), the brain uses `probe`, `view` and `scoped_edit`, and their own worker tests the result.

Only commands that `mcptrial-qa` ran itself stand under "Run here". What another chat reported stands under its name, and what has not run stands under "Not run yet" and is not a tried recipe.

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

`tests/trial.rs` against the server itself (2026-12-30, Linux sandbox): built with `cargo build --offline -p harness-cli` in a copy holding `rust/` and `docs/assets/`, then `HARNESS_MCP_BIN=<target>/debug/llm_harness cargo test --offline -p harness-mcp --test trial -- --test-threads=1`: 3 passed, 2 ignored (the open LEVEL finding). Not yet run against the installed Windows program.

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

## 3. Trial A: passed (2026-12-30, reported by hala:pla-worker-developer, not run here)

A real Claude Code 2.1.339 connected to the installed server (afb0fd8) on Windows, on the same machine; all 12 tools answered, one `scoped_edit` changed `base.html`, and their own browser check of the page passed. What they found:

1. Headless `claude -p --tools ""` declines the server's tools until `--allowedTools "mcp__hala_worker__*"` is added (`hala_worker` is the server's name in their MCP config file). So the call is: `claude -p --tools "" --allowedTools "mcp__hala_worker__*" --mcp-config <file> --strict-mcp-config` with the adjustment prompt.
2. `--mcp-run create` gives the run's workspace as `root` (section 2, step 2), not as `workspace`.
3. `scoped_edit` said "scope segment 'LEVEL' not found" for `var LEVEL = {...}` inside a script tag and fell back to the exact line. Proven here: `DATA_DEF` in `rust/crates/scoped-edit/src/scope.rs` takes a `var`, `let` or `const` as a scope only when its line ends at the opening bracket. `var LEVEL = {` with the entries on the next lines is found; a one-line `var LEVEL = {"rows": 5};`, or `var LEVEL = { rows: 5,` with more lines after, is not. Tests in `tests/trial.rs`: `data_constant_scope_found_when_its_line_ends_at_the_bracket` passes; `data_constant_scope_found_on_one_line` and `data_constant_scope_found_when_first_entry_shares_the_line` fail with `Some("scope segment 'LEVEL' not found")` and are `#[ignore]`d until the fix (`cargo test -p harness-mcp --test trial -- --ignored`). Not by design: the code's own comment says data constants are scopes. The edit still landed, by the exact line.

## 4. A brain on another machine: the TLS front

Asked by hala:pla-worker-developer, point 3: "Remote brain TLS / production readiness: Finish the TLS front / remote deployment piece for running a brain on another host (our prod worker targets Windows server or Mac Hatchet)."

Marks: [code] read in `rust/crates/harness-mcp/src/http.rs` on 2026-12-30; [not checked] a fact about an outside program, not looked up or tried here (nothing could be installed or reached on a network).

What the server does today [code]:

- It listens on `127.0.0.1:7337` by default, and refuses any address that is not loopback unless `--allow-non-loopback` is given (`validate_bind`). It has no TLS of its own.
- Every request first passes a `Host` check: without `--allow-host`, only `127.0.0.1`, `localhost` and `::1` (any port) pass; with `--allow-host <name>`, that name passes too. Anything else gets 403.
- A request that carries an `Origin` header gets 403 unless that origin is listed with `--allow-origin`; with none listed, every `Origin` is refused. A request with no `Origin` passes this check. Trial A passed with no `--allow-origin`, so that Claude Code sent none (from their report).
- Then `Authorization: Bearer <64 hex characters>`, looked up by its hash; a missing, malformed, withdrawn, ended or expired token gets 401, and only `POST /mcp` is served (other methods 405).
- Making and ending a run is the command line (`--mcp-run`), never a route.

So a front on the same machine can forward to `127.0.0.1:7337` and the server needs no `--allow-non-loopback`; it needs `--allow-host <the name the Mac dials>` whenever the front passes the caller's `Host` on unchanged.

Recommendation: a private network with its own HTTPS, Tailscale with `tailscale serve`, on the worker machine.

1. Install Tailscale on the worker machine (the Windows server or the Mac running Hatchet) and on the brain's Mac, both in the company's tailnet. [not checked: it runs on Windows and macOS as a service]
2. Turn on HTTPS certificates for the tailnet in its admin page, so the worker gets a name like `worker.<tailnet>.ts.net` with a certificate the Mac trusts without any step of ours. [not checked]
3. Start the server as today, still on loopback: `llm_harness --mcp-http --profile worker --listen 127.0.0.1:7337 --state <runs folder> --allow-host worker.<tailnet>.ts.net`.
4. Put the front before it: `tailscale serve` from HTTPS port 443 to `http://127.0.0.1:7337`, kept running in the background. [not checked: the exact options, that it forwards `Host` unchanged, passes `Authorization` through, and keeps a streamed answer open for the five minutes spec 6.2 allows]
5. On the Mac, the MCP config's URL becomes `https://worker.<tailnet>.ts.net/mcp`; the token still comes from the environment through `headersHelper` (spec 4.7), and the call is the one of section 3, point 1.
6. Prove it with the same checks as trial A, plus from the Mac: no token gets 401, a wrong token 401, and the worker's port 7337 does not answer from the Mac directly.

Why this one: nothing is open to the internet, the certificate is managed for us, and the same two steps work on Windows and on a Mac. [not checked]

Alternative: Caddy on the worker machine as a reverse proxy, with a certificate of the company's own (or Caddy's internal one, whose root the Mac must then trust), listening only on an address of a private network or VPN the company already has, forwarding to `127.0.0.1:7337`, with `--allow-host` set to the name the Mac dials. More to run and to renew, and the port must be fenced off by a firewall. [not checked: Caddy's options, that it passes `Host` and `Authorization` unchanged by default]

Never reachable from outside the worker machine: port 7337 itself (never `--allow-non-loopback` on an address the internet reaches), the `--mcp-run` command line and whoever calls it (Hatchet), the runs folder with its token hashes and journals, the Docker socket, the owner's desk page (`--ui`), and the private network's admin page.

Questions to look up (every [not checked] above, in one paste; Windows server or Mac worker, MCP Streamable HTTP server on `127.0.0.1:7337`):

```
1. Tailscale `tailscale serve`: what exact command serves HTTPS on port 443 of the machine's ts.net name and forwards to http://127.0.0.1:7337, and keeps it running in the background after a reboot, on Windows and on macOS?
2. Does `tailscale serve` pass the caller's Host header on unchanged, or rewrite it to 127.0.0.1:7337? Does it pass the Authorization header (Bearer token) through unchanged?
3. Does `tailscale serve` keep a long streamed answer (Server-Sent Events, up to 5 minutes) open without buffering or a timeout?
4. Tailscale HTTPS certificates: how are they turned on for a tailnet, and does a Mac trust a <name>.<tailnet>.ts.net certificate with no extra step? Does it work the same when the serving machine is Windows and when it is a Mac?
5. Does Tailscale run on Windows Server and on macOS as a service that starts without a user logged in?
6. What does the free Tailscale plan allow for a company (users, machines, commercial use), and what does the next plan cost?
7. Caddy as a reverse proxy to http://127.0.0.1:7337: does it pass Host and Authorization unchanged by default, keep a 5-minute Server-Sent Events answer open, and what is the shortest Caddyfile for that with a company's own certificate?
```

Only the owner can decide: whether the company uses Tailscale (an outside service and its account and plan) or the alternative with its own certificates; the host name; which machines join; and how Hatchet hands a fresh token to the brain's environment for each run.

## 5. Not run yet

- A real Docker job through `job_start`: the tests use a stand-in for Docker.
- Any front of section 4, and a brain on another machine.
- `tests/trial.rs` against the real binary: its argument shapes were written before the server (it says `file` where the server takes `path`, for example) and must be lined up with section 2 first.
