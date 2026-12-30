# The worker server: Terminal-Only for a remote AI

State: BEING BUILT since 2026-12-29 by the team `remote-server`, which the owner approved, first in the queue: "Kicks its priority on pla-worker-developer's request. I need it for my practical business in my company."

Owner, 2026-12-29, asked "Do you want me to write that spec: yes or no?": "Yes". That is a yes to this text only.

Asked for by `hala:pla-worker-developer` (PM-540, repeated in PM-544), which says its seven requirements are confirmed by the user. They are quoted below as that chat wrote them. Its deadline of Dec 30 does not rest on this server: it goes on with the crates it copied.

[looked up] was looked up by ChatGPT for the owner on 2026-12-29, with links to the official pages, and not tried here. [hala] is the answer of `hala:pla-worker-developer`, with whom the owner had the open decisions settled ("Work with pla-worker-developer about that. Not me."; PM-600).

Marks: [validated] was checked in this repository on 2026-12-29. [optimal] is a recommendation or something recalled and not checked. [CHECK] is a fact about an outside program that must be looked up in its current documentation before code rests on it.

## 1. What it is for

A Claude Code run on another machine (first: a Mac that has nothing of ours installed) is the brain. The files, the code index, the builds and the tests stay on our server. The brain reads and changes them through a few tools, inside one run's folder and nowhere else.

It is not for several people editing one project, not a replacement for the desk, and not a way to reach a project of the owner's from outside.

## 2. The parts

    Claude Code on the Mac
        |  HTTPS, one token per run
    TLS front (Caddy, nginx or a tunnel)
        |  127.0.0.1
    llm_harness --mcp-http --profile worker        new crate harness-mcp
        |-- scoped-edit, layered-content           called as libraries
        |-- the engine (tree, xref, graph)         a separate process per call
        '-- builds and tests                       a container per run

**The engine is not called inside the server.** It keeps the project folder, the paths of its state and the current session in process-wide values, and changes the process's own folder [validated: `engine/r1/consts.rs`, `engine/r1/pick.rs`]. That is right for a program that runs once per script, and wrong for a server: two runs at the same time would read each other's folder. So what needs the engine runs as a child process with the run's folder as its own.

**The two libraries are ready.** `scoped-edit` and `layered-content` hold no session, git or project state and depend only on `regex` and `serde_json` [validated: their `lib.rs` and `Cargo.toml`]. The server is a thin layer over them.

**The new crate takes the run as a value.** Every function gets a `Run` (its folder, limits, layers and journal). A global "current run" is not allowed in this crate, and a test runs two runs side by side to prove it.

**It is not the web page's server.** `harness-desk` serves the owner's page with a token of the owner's. The worker server shares no token, port or route with it, so a worker's token can never answer a desk prompt.

**One program.** It ships in the same binary, so there is no second version to keep in step. A flag that is not given costs nothing.

## 3. The seven requirements

### 3.1 Reading

> "Targeted unclipped reads (`probe` by symbol/line range, `grep`, `xref`, `tree`) with NO arbitrary output token caps -- only keep multi-MB binary/HTML blobs out-of-band as file paths"

| Tool | Takes | Gives |
|---|---|---|
| `probe` | path, and a symbol, a line range or `all` | the text with line numbers, and the file's hash |
| `grep` | pattern, globs | matches with file and line |
| `xref` | symbol, `callers`, `callees` or `impact` | places in the code |
| `tree` | node, depth | that part of the architecture tree |
| `view` | path of an image or a page screenshot | the picture itself |

- The server never shortens a result in silence. Claude Code takes at most 25,000 tokens of one tool result (`MAX_MCP_OUTPUT_TOKENS` raises it) and saves a text above 50,000 characters to a file [looked up]. With its own file tools switched off (section 4, point 7) the brain could not open that file, so a result past 40,000 characters [optimal] comes in parts: the first part, the total, and a `cursor` for the next. Nothing is lost, and nothing is cut by surprise.
- A path on our server is of no use to a brain on a Mac that has to look at the picture. So a blob is named by its path, and `view` hands over the ones it must see. This is an addition to what was asked.

### 3.2 Editing

> "`scoped_edit` + `undo` with clear scorecards, idempotency key / content-hash guard for HTTP retries, and automatic server-side rollback on syntax/check failure"

`scoped_edit` takes a list of edits (file, scope, old text, new text; or a new file) with two guards:

- `request_id`, required. The same id with the same content returns the saved answer and changes nothing. The same id with other content is refused.
- `expect`, the hash the caller last read, per file. If the file is different now, that edit is refused, and the answer carries the present text of that scope.

All edits of a call succeed together or none is kept: checks run after the edits, and when one fails every file goes back to what it was. The answer is a scorecard with one line per edit (applied, not found, refused, rolled back), the check's own message, and the new hashes. `undo <edit id>` takes back one call, and is refused when a later call changed the same place.

Checks are set per file type when the server starts. A run can not choose the command.

### 3.3 Index and tree

> "Silent server-side CBM re-indexing and tree-drift tracking run inside `scoped_edit` (quiet when clean, report only drift/errors)"

- After an edit that was kept, the run's index is refreshed behind the answer, one refresh at a time, and edits that arrive meanwhile are taken together.
- `xref` waits for a refresh that is under way, or says that its answer is older than the last edit. It never gives an old answer as if it were new.
- Drift is reported on the next answer, only when there is some.
- An index that is not installed or fails never fails an edit.

### 3.4 Layered content

> "On-demand `layered-content` (`layer_triggers`, `layer_open`, `layer_close`) reading external rule stores via `--layers <dir>` (e.g., `HALA_PLA_SKILL.md`, `store/stacks/*.json`, `store/knowledge/*.json`)"

- `layer_triggers` lists only the conditions; `layer_open <id> <why>` gives the text; `layer_close <id>` puts it back. What is open is kept with the run.
- The folder is read-only for the server and stays the property of its project. It is read again at every `run create`, since stacks and knowledge are approved while the server runs [hala]; a run keeps what it started with. All items are checked then with `check_rule`, and a broken one is named and left out.
- The samples came with PM-558 (2026-12-29). None of the three kinds is written as a layered item, so the server turns each into one when it starts and never changes the file:

| File | What it holds | Condition shown | Text given on `layer_open` |
|---|---|---|---|
| `HALA_PLA_SKILL.md`, 38 lines of Markdown | four sections: the 6-method contract, the offline and runtime rules, assets and brand, the output format | set in the server's layer list, since the sample shows no description line | the whole file |
| `store/knowledge/<stack>.json`, `stack-knowledge/1` | `stackId`, `updatedAt`, `pitfalls[]`, `guidanceRules[]`, `appliedRevisionIds[]` | the run uses that `stackId` | `pitfalls` and `guidanceRules` |
| a stack pack, same shape as in `builtin_catalog.json` | `id`, `label`, `description`, `status`, `qaProfile`, `pitfalls`, `guidanceNoRepo`, `guidanceWithRepo` | the run uses that `id`; `label` and `description` | `pitfalls`, and the one guidance text that fits a run with or without a repository |

- The built-in packs are in `builtin_catalog.json`, and `store/stacks/` is still empty, so the server reads both places. A pack and a knowledge file of the same stack open together. [optimal]
- The first two sections of the skill hold for every run, so the skill is open from the start and `brief` gives it back. [optimal]

### 3.5 After a compaction

> "Native Claude Code HTTP hook (`SessionStart` on `compact`) hitting the server to re-inject active layers, run goal, and latest QA status without any local hook binary on the Mac"

- A `SessionStart` hook can not call a URL itself: that event takes only a command or a tool of a connected MCP server (`mcp_tool`), and the tool kind works after a compaction, not at the first start [looked up]. So the hook with the matcher `compact` calls our tool `brief`, which gives the goal, the open layers in full and the last test result. It needs no program of ours on the Mac and no second way to send the token, and the route `/hook/session-start` is dropped. [CHECK: with a real run, that what the tool returns reaches the context]
- At the first start the run's prompt says to call `brief` first.
- **The hook must not be the only way.** On 2026-12-29 this project's own chat was compacted twice with no mark left by its hook, and it worked eleven scripts each time without its rules [validated: PM-548, runs S-10883 and S-10925]. So there is also a tool `brief`, which gives the same text at any time, and every answer carries a short line with the names of the open layers and says to call `brief` when their text is no longer there.

### 3.6 Runs, tokens and long work

> "Headless worker ergonomics: per-run Bearer token sandboxing chrooted to `runs/<run_id>/workspace/`, non-blocking async start/poll for long builds/Playwright QA (>60s proxy safety), plus `propose_sop` and `pause_for_human` escalation hooks"

- A run that revises an earlier one starts from its result: `run create` copies the parent's page to `workspace/base.html` and checks its SHA-256 before the new token exists. The new run never gets the parent's token or folder [hala].
- Such a run carries `edit_scope` (`level_data_only` or `full_html`) and `adjustment_prompt`; `run create` takes both and `brief` gives them back [hala, PM-623].
- **The token picks the folder.** No tool takes a run id or an absolute path, so a caller can not name another run. A path is resolved with its links, and what leads outside is refused.
- **Files are held in by path checks, commands by a container.** `chroot` alone does not hold a build script, and does not exist on Windows. A build or test runs in a container that sees only this run's folder, with no network unless the job is listed as needing it, and with limits on memory, processor and time.
- `job_start <name>` starts a job from a list set on the server and returns an id at once. `job_status <id>` gives its state and the output since a cursor. `job_stop <id>` ends it. The same `request_id` never starts a second one. No tool takes a free command line.
- The first list of jobs, as PM-558 names them (times are that chat's, not measured here; a limit it did not give is marked as proposed):

| Job | What it does, how long | Takes | Limit | Network |
|---|---|---|---|---|
| `fingerprint` | the fingerprint of a reference page, 2-5 s | a reference page | 20 s | none |
| `analyze_reference` | screenshots of a reference page in headless Chromium, 3-15 s | a reference page, a folder for the pictures | 60 s | none |
| `repo_build` | `npm run build` in the game's repository, 5-45 s, up to 3 minutes cold | nothing | 5 minutes (proposed) | none |
| `repo_install` | `npm ci`, only when packages are missing | nothing | 10 minutes (proposed) | yes, the only one |
| `qa_browser` | the page's test in headless Chromium, 8-30 s; a request to the outside fails it | the finished page | 60 s (proposed) | none |
| `package_networks` | the package-networks script, 1-3 s | nothing | 30 s (proposed) | none |

- Installing is a job of its own here, though PM-558 has it inside `repo_build`: so the build itself never has the network.
- What a job takes is a path inside the run's folder, checked like any other path, never a piece of a command.
- The scripts behind these jobs belong to the `halagames-tools` project and not to a run. The container gets them read-only, and its image holds Node, Python and Chromium.
- `qaProfile` has other frame-rate limits with a graphics card than without. `qa_browser` finds out by itself which it has and has limits for both, so a container without a card works, as long as its JSON answer is handed on whole [hala].
- `worker_self_test` is left out: it builds and tests the worker program itself, not a run. [hala, PM-576]
- `propose_sop` saves a proposal in a folder set at the start, in the shape `stack-revision-proposal/1` (`stackId`, `kind`: `add_pitfall`, `add_guidance` or `create_stack`, then `text` or `stackDef`, and `reason`), so it shows in the project's own page for approval [hala]. It changes no rule: a person takes it over or not.
- `pause_for_human <question>` marks the run as waiting and calls the address set at the start, which is Hatchet's part. The brain ends its turn; the answer is in `brief` when it goes on. [optimal]

### 3.7 What is off

> "Interactive ceremonies (`@SCRIPT`, `@CONFIRM`, `.terminal-only/` git memory commits, multi-chat `@SCOPE` locks) turned OFF in worker profile"

They are not switched off, they are not there: the server offers the tools above and no script line. It writes nothing to `.terminal-only/` and makes no commit. What happened is kept in a journal beside the run, outside the folder the worker can write. Taking a run's result into a repository is the job of whoever owns that repository.

## 4. Safety

Someone who holds a token can change files and start builds on our machine, so:

1. The server listens on 127.0.0.1 only and refuses another address unless a flag says so. TLS is the front's part.
2. A token is random (32 bytes), belongs to one run, ends with it or after a set time, and can be withdrawn at once. Only its hash is stored. It never stands in a URL, a log or an answer.
3. `Origin` and `Host` are checked: the transport asks for the `Origin` check on every connection and for 403 when it is wrong [looked up]. A request without a valid token gets 401 and no hint of what exists. Only POST is taken: GET and DELETE get 405, since there is no stream or session to open or close.
4. Size, rate and running jobs are limited per token, and disk per run.
5. Making and ending a run (`run create`, `run end`) is done on the server's own command line or by Hatchet on the same machine, never by a worker's token.
6. A worker reads pages and files that others wrote. What they say can mislead it, so nothing here gives it more than its own folder: no secrets in the container, no network by default.
7. The brain's own tools for files and commands are switched off on the Mac, or it would write there by mistake: `claude -p --tools "" --mcp-config <file> --strict-mcp-config`, which leaves the MCP tools on [looked up]. The token comes from the environment through `headersHelper` in that file, never written into it. Claude Code gives that helper 10 seconds and asks it once more after a 401 or 403 [looked up], so a withdrawn token must stay refused on the second try.

## 5. The first version

The requester wants to drop its copies of the two crates. A server that can only read and edit does not allow that, since layers are in the second crate. The copies go when slice 3 is in use, not before.

The order in which `hala:pla-worker-developer` needs them (PM-623): 1, 3, 2, 4, 5. Slice 1 alone is of use at once: trial A is a run that revises a single-file page (`base.html` and a screenshot are given, the brain uses `probe`, `view` and `scoped_edit`, and their own worker tests the result). Trial B needs 1, 3 and 2: a mounted game repository with `repo_build`, `qa_browser`, `view` and `package_networks`.

1. Runs and tokens, `probe`, `grep`, `view`, `scoped_edit`, `undo`, with checks and rollback. Done when: two runs edit at the same time and neither sees the other; a repeated request changes nothing twice; a failed check leaves every file as it was; a link out of the folder is refused.
2. `job_start`, `job_status`, `job_stop` in containers. Done when: a job of five minutes ends well through a proxy that cuts at 60 seconds.
3. `layer_*`, `brief` and the hook. Done when: a real Claude Code run on another machine is compacted and goes on with its layers, once with the hook and once without it.
4. `tree`, `xref` and the quiet index. Done when: an edit is not slower than before, and `xref` never gives an old answer unmarked.
5. `propose_sop`, `pause_for_human`.

Slices 2 to 4 touch different files and can go to different workers. Slice 1 comes first and alone.

HTTP and MCP come from the official Rust crate `rmcp` (3.17.1, stable, Apache-2.0, needs Rust 1.88) [looked up], recommended over writing them ourselves: the protocol changed much in its last revision, and the crate carries that. The price is tokio and its family, only in the crate `harness-mcp`. It builds for Linux and passes the check for Windows with our cross-compiler [validated: S-11658, 2026-12-29]. The server uses its `StreamableHttpService` with `NeverSessionManager`, not the default that keeps sessions, so every call stands alone and only the token says which run it is.

## 6. What was looked up, and what is still open

1. The transport is MCP Streamable HTTP, revision 2026-07-28 [looked up]: one address, each message its own POST, JSON or a stream as the answer, 202 for a notification. It has no sessions, no handshake and no resuming any more, and a closed stream means the request is cancelled. That fits this design: the token names the run, and the state is the run's, not the connection's. A closed stream never undoes an edit that was kept; the same `request_id` gives its answer again.
2. Time limits of Claude Code [looked up]: a server has 60 seconds to begin its answer and 5 minutes without a sign of life, so long work stays with `job_start` and `job_status`.
3. [CHECK] Which revision Claude Code itself speaks today. The look-up tells what the protocol asks for, not what that program sends. If it still speaks 2025-11-25, the server must answer that one too.

## 7. Decided with hala:pla-worker-developer (PM-600)

1. **Where the server runs:** on the machine of the Hatchet worker, so the runs' files never move. Linux with Docker comes first, and the program must also build for macOS: whether staging runs the worker on Linux or on a Mac is not decided yet on that project's side.
2. **How the Mac reaches it:** the server stays on 127.0.0.1, and what stands in front brings TLS: a private network or a private HTTPS front. That project has no private network set up today, so which of the two it is gets chosen when the server is put in place. Never a port open to the internet without that front.
3. **Network in builds:** none, except `repo_install`, which needs only the public npm registry. A private registry later belongs to that job alone, with its settings file handed in read-only.
