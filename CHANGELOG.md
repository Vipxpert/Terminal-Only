# Changelog

Notable changes to llm_harness, newest first. Each `feat`, `fix` or `perf` commit adds a line under **Unreleased**; a version bump moves those lines under the new version's heading.

## Unreleased

- feat(wake): when a chat's background `@WAIT_MSG inbox` ends, the listener's own output carries what woke it: new local and peer messages, ended workers, desk key results and team answers, each once, up to about 6000 characters cut at a line end; the background run no longer marks them delivered in its hidden footer. The next prompt's hook is meant to carry the same and to follow a renamed session by its old name (checked against the engine by tests/wake_content_test.py), but in the first live try, in a renamed Claude Code chat, the next prompt did not carry it yet: its hook named the session by its old name and showed no wake-up content.
- fix(run): a `@RUN` stopped at its time limit now fails: the script exits with 124 and the run's last line is a `[CUT OFF]` line saying after how many seconds, with its earlier output above it; in a trusted sandbox the container's own timeout counts the same, and the ready `--agent-allow` command of auto-shell names the installed program.
- fix(sessions): a renamed chat that still sends its old name has its own empty record under that name removed (never one with a scope or uncommitted files); the rename's desk item shows the chat's recommended key; `@RELEASE` in a manual chat finds a session recorded in another folder of the project and asks for it there, changing nothing when two folders hold the name.
- fix(names): an approved rename applies at once, also while the session has uncommitted files, and carries its scope, journal, loans, host mapping and the shared git duty when it held it; NAME CHECK accepts roles joined with `-` or `+` and proposes names without `+`.
- fix(web): a cut-off line on the web page that scrolls by itself no longer widens its row, stops when its box grows to fit, and holds still while you type, select or drag. Checked by running the page's own script on a stand-in page under Node; not tested in a real browser.
- fix(team): `@TEAM propose` and its approval pass over the claim of a swarm worker whose worktree folder is gone and whose branch holds nothing unmerged, naming it in one line; a refusal names the folder that records the holder and the line that releases it; `--release <session>` (and `@DESK --release`) finds a session recorded in the project's other folders and releases it there, changing nothing when two folders hold the name.
- fix(desk): the desk tab no longer opens an empty or a second review: a checkpoint with no commit opens none, a review answered in the same script is not opened again, an empty waiting review leaves the tab, a refused commit queues none, and a commit made while the owner answers, even in the second between the key and its run, gets a review of its own; `@DESK --recommend y|n` now reaches `@DESK --trust <session>`, `@SESSION_NAME` and `@GIT_HOLDER take`, or the chat hears in one line that it fit none.

- feat(sessions): the session tree puts every chat you talk to directly under you and a background worker under the chat that opened it; a background worker can no longer propose a team; one session can hold several roles (`@ROLE leader+developer`); a renamed chat goes on under its new name.
- fix(sessions): a session set up in another worktree of the project is no longer opened as a blank one in the wrong folder: the claim is refused and names the folder that holds it; the first script `@SPLIT` prints calls the installed program.
- fix(sessions): a session with a `+` in its name can commit and merge on its own checkpoint branch, whose name spells it `-`.
- fix(workspace): a project folder the app may not enter is refused in plain words instead of stopping the harness with an OSError.
- fix(messages): an Antigravity chat that ends its turn with `@WAIT_MSG inbox` in the background is woken by a message; the harness asks you to type there only when the chat is not listening.
- fix(scope): an aim change after the host woke the chat with a notice (a background command ended) is no longer held: the switch guard and its team check read the user's own messages from the transcript, as `@SAID` does.
- feat(team): when the work moves to another aim after a new message of the user, the team check runs by itself once on that message, counts a new crate beside two small fixes as separate parts, and asks once what the work will need from the user.
- fix(desk): requests that only send messages, read or approve a team no longer wait behind the folder's other requests; they can be answered side by side and `s` switches between them.
- feat(scope): switching to another aim after a new message of the user is held, with one line saying what is missing, until a Todo note of the session written since names the old work's last result and next step; the same aim, a first `@SCOPE` and a manual chat are never held.
- fix(messages): a message to a session no chat reads now no longer holds its sender in a wait; it stays in that session's mailbox, and the output lists the sessions in every folder of that project.
- fix(compaction): after a compaction the host hook did not record, the next run still gives the full rules and the to-do notes back, read from the chat's own transcript; `--compacted` holds the shared lock while it marks the other checkouts.
- fix(messages): typing `BREAK` (or `BREAK <id>`) and Enter while a message wait shows `WAITING NOW` now ends that wait.
- fix(rules): the rule behind "I'm back" and "bring the work back" shows its steps only while they are being done, and goes back to its condition by itself after the pull; a case line can name what closes it (`closes on:`), and the new case `layered-writing` says what "brief" means whenever a chat writes or changes a rule, note or skill.
- fix(git): a pull or merge is no longer refused because of a chat that is idle, and the refusal names what each active chat holds; the edit that settles a merge conflict is no longer refused for a third branch that changed the same file; `--allow-parked` works in a worktree.
- fix(desk): a git command the harness would refuse is refused before the user is asked, with the directive to use; `@GIT_PUSH <branch>` from the wrong folder names the right one, and the help says it pushes the checkpoint's base branch; each request of a script shows its own recommendation; a chat keeps its role in the project's other worktrees.
- fix(desk): the desk tab's bottom bar is cut between words, and its last row shows at once: the copy of the output held it back until the next frame.
- fix(antigravity): setup gives every project whose state folder had an Allow rule under its old name the rule for `.git/terminal-only`; a chat the rule is added for is told that only a new chat is needed; a refused `fetch.json` no longer ends the run in a panic.

- `feat(context)`: see what a chat's context is expected to hold since its last compaction: code read and written, test and command output, searches and rules, each piece with its size and whether its file changed since; the Context button in a session's drawer, "What a chat remembers" in the menu, `--context-view`, and `@CONTEXT held` for the chat itself. The newest 200 runs of a project folder are kept instead of 50.

- `feat(sessions)`: fallback prefetch: a session taken up with no reads prepared for it (its chat ended, another chat runs its name, a take-over) gets the reads of its open work from its own record, changed files first, and what its last runs were for; the cut-off is the last run that left nothing uncommitted and no scope held.

- `feat(git)`: a `@GIT_COMMIT` block takes `Release-Note: <text>` (and `Docs-Impact:`, `Serves:`) lines beside its paths and writes them as trailers of the commit; in a project with a `CHANGELOG.md`, a `feat`, `fix` or `perf` commit by a session without the git duty is refused until it carries one, with the line to add.

- `feat(run)`: an auto-shell build or install is refused while a drive has 0.8 GB or less left, naming the largest build folders that can be cleared; at the user's own terminal it is only said.

- `fix(output)`: small results of a run are always shown whole, however long the footer after them is.

- `fix(storage)`: every part finds the git state folder under its new name, the guard hooks of Claude Code, OpenCode and Antigravity know a project by the new and the old name, and a folder that still holds worktrees keeps its old name.

- `fix(engine)`: a verdict on a file of an attached folder no longer counts as deleted (`@VERDICTS prune-deleted` would have removed it); a first script may carry `@ROLE`, `@SCOPE`, edits and `@SCOPE_END | if ok` together; `@REDO` applies its corrections when header lines stand after it; the rules card names `@SAID` and `@SESSION_NAME`.

- `refactor(storage)`: migrate local git runtime state folder from `.git/llm_harness/` to `.git/terminal-only/` via `storage::git_state_subdir()` with automatic one-time rename and locked-file fallback.

- `feat(maintenance)`: add `--backup [project|harness|all]`, `--restore <dir>`, `--reset-project [runtime|all]`, `--reset-harness`, and `--uninstall [hooks|all]` (explicitly clarifying project states are untouched) plus Menu 7 `Backup, reset & uninstall`, and align `docs/features.txt` and `README.md`.

- `docs(onboarding)`: add a 3-step Quick Start near the top of `README.md`, update `Install` prerequisites to include Rust (`cargo`) and remove the archived `harness.py` fallback claim, and update `playbooks/intro.txt` to cover both auto-shell (Desk tab, Web UI, trusted checkpoints) and manual chat.

- `fix(install)`: fix fresh-machine installs in `run.cmd` and `run.sh` so `ensure-git` / `setup-extras` run once the native Rust engine is built, `Installed version now` reads from `bin/llm_harness --version`, and missing Rust/Cargo fails cleanly with install guidance instead of claiming success and crashing on missing `harness.py`.

- `feat(probe)`: add pure-Rust `.zip` archive listing (`@PROBE /file.zip`) and stored-entry inspection (`@PROBE /file.zip | Entry | <name>`).

- `feat(verdicts)`: scope `@VERDICTS stale` to the current session by default (adding `@VERDICTS stale all` for repo-wide), cap stale output at 25 rows with a summary count, collapse verdicts on deleted paths, add `@VERDICTS prune-deleted`, and update `playbooks/review.txt`.

- `fix(guard)`: prompt `[y/N]` inline at the terminal in manual chat when an edit overlaps a parked branch or `main`-drift file (saving `--allow-parked <ref>` immediately on `y` instead of forcing a separate standalone CLI command).

- `docs(rules)`: fold upfront "need the user first" preparation (front-loading trust, pulls, conflicting merges, setup, and blocking preferences before starting multi-slice work) directly into the default `[L1-Pace]` (`pace-autonomous`) rule.

- `fix(cli,web)`: walk up to the enclosing project root (`storage::find_project_root`) when the terminal menu or Web UI is opened inside a repository subfolder, skipping `~/.llm_harness` install directories.

- `fix(team,probe)`: refuse `@TEAM propose` upfront when another session already holds proposed member files (matching approval's outdated check), and warn on direct `@PROBE` reads when another worktree's holder is ahead on that file.

- `fix(engine)`: expand `@REDO` before `@DESK --recommend` / `role_hold` so redoing a commit script keeps its recommendation, and skip replay when a prior identical script was refused with no applied changes.

- fix(adapter,test): invoke non-`.py` Rust engine binaries directly in `adapters/claude-code/host_payload.py` (fixing `tests/adapter_hook_test.py` on `llm_harness_engine`), and add permanent `@MORE` spool-draining unit test in `r2/output.rs`.

- feat(pace): turn `[L1-Pace]` into a 3-level rule (`pace-autonomous` default, `pace-milestone`, `pace-step`) with both a global machine default (`~/.llm_harness/pace.json`, `--pace <level> --global`) and per-project override (`<state>/pace.json`, `--pace <level|default>`), wired into menu 7 (Advanced switches), Web UI settings, and backward-compatible `--step on|off`.

- fix(pace,desk): label `--trust review` as `REVIEW READY (non-blocking, keep going)` in `r2/deskchannel.rs::desk_state_line()` so `DESK TAB NOW` stops telling trusted chats to pause and ask for a key after each commit, and make continuous unattended pace + trust-checkpoint reversible restructures the default in `[L1-Pace]` (`workflow_commands.txt`).

- feat(archive): move legacy Python `harness.py` and `harness_launcher.py` into `archive/` (kept in-repo for reference) and update legacy launcher/install tests to resolve them from `archive/`.

- fix(desk): clarify in `r2/deskopen.rs` that a queued `--trust review` is non-blocking so trusted chats continue to the next slice in the same turn instead of pausing after every commit.

- test(archive-prep): port the remaining 4 Python-only desk monkeypatch suites (`antigravity_desk_launch`, `antigravity_desk_proxy`, `antigravity_trust_and_handoff`, `desk_review_fresh_and_backslash`) to `suite_ports_desk::antigravity_desk_and_review_fresh_suite` in Rust and remove the legacy `import harness` files so zero suites load the repository's `harness.py`.

- feat(archive-prep): recognize engine-only install folders (`bin/llm_harness_engine` / `bin/llm_harness`) in `adapters/claude-code/{auto_shell_hook.cmd,auto_shell_hook.ps1,harness_project.py}`, decouple `tests/contract_test.py` and `tests/rules_list_expanded_test.py` from importing `harness.py`, and switch `.github/workflows/tests.yml` to build and test `llm_harness_engine` directly.

- fix(engine): resolve all 7 `unused Result` warnings in `harness-core` (`r3/mergeclip.rs`, `r4/layer_print.rs`, `r4/notes_store.rs`, `r4/knowledge.rs`, `r4/kb_ops.rs`, `r4/library.rs`), surfacing `write_workspace_notes` errors in `mergeclip.rs` and acknowledging best-effort tracking results.

- feat(install): emit `NOTE: installing from unmerged branch <branch> (<N> commit(s) not on <base>).` from `r4b/install.rs::install_record()` (`--install-step record`) when installing from a non-`main`/`master` branch with unmerged commits.

- feat(launcher): route `run.sh` and `run.cmd` install/update steps (`--launch`, `--update-guard`, `--install-step refusal|changes|merge-tokens|ensure-git|setup-extras`) through `llm_harness_engine` when present, allowing engine-only installs without `harness.py` or Python while keeping Python fallback when no engine binary is built yet; verified with new engine-only checks in `tests/install_launch_test.py`.

- fix(guard): extend `parked_file_owners()` (`r1/footer_more.rs`) with `local_unmerged_branch_files()` so edits touching files modified on local unmerged feature/swarm branches are refused even after the other session wrapped up and released its `@SCOPE` (overridable via `--allow-parked <branch>`)

- feat(probe,perf): emit a non-blocking yellow `[TIP]` in `@PROBE` (`r1/probe.rs`) when probing a non-tree file outside the current session's claimed `@SCOPE` (allowing read-only referencing while flagging scope boundaries); fast-return `_foot_parked()` (`r1/footer_more.rs`) when no parked branches exist to skip unnecessary per-turn `parked_file_owners()` git scans

- perf(sandbox): set `CARGO_TARGET_DIR=/tmp/cargo-target` in `SANDBOX_CACHE_ENV` (`r3/sandbox.rs`) so Cargo inside Docker sandboxes builds on the container's native Linux filesystem instead of across the slow Windows bind mount (`/work/rust/target`), preventing 300s `cargo test` timeouts and keeping host `rust/target` clean

- feat(ui): extend shared `paint_line()` (`r2/desk.rs`, used by manual chat, desk tabs, and swarm watch) to color `@PROBE` dividers (`--- [...]`), TOC lines (`L12:`), `@GREP`/`@XREF` hits (`/path:line:`), tree branches (`|--`/`--`), `[VERDICT]`/`[SENT]`/`[ATTACH]`/`[FRAGMENTED]`, and timing lines (`(0.1s)`)

- feat(peers): allow `@MESSAGE <alias>:<session>` to fall back to `@ATTACH`ed folders (`folders.json`, both `inspect` and `normal` modes) so attached sibling repos need no separate `@PEER` registration; surface registered peers/attached aliases in the `OTHER SESSIONS:` footer line when non-empty and add concise cross-repo syntax to `[L1-Sessions]`

- fix(copy,rules): unify `@NEW_FILE ... from` / `=== NEW FROM ===` source-project lookup onto real `@ATTACH` (`folders.json`, both `inspect` and `normal` modes), `@PEER` (`peers.json`), and `projects.json` with a diagnostic list of known sources on miss; run `@ATTACH` before `expand_copy_from_ops` so attach+copy works in one script; hide `@REDO` from `[L1-Script]` so it prints only on failure; add a non-blocking `[WARN]` on >250-line manual-chat scripts with same-script `@GIT_COMMIT`

- feat(anti-drift): switch `gemini.google.com` in `knowledge/compactor.txt` from `anchor` to `proof` mode so Terminal-Only's existing `[L1-Proof]` challenge-response automatically catches Gemini web compaction; add parent-traversal cross-workspace `@RUN` reader `[TIP]` pointing to `@ATTACH` in `r3/opsexpand.rs`; add `[VERDICT TIP]` on `@SPLIT` when the parent session has not stamped any `@VERDICT` yet in `r3/split.rs`

- feat(copy,layered): warn when cross-repo `@NEW_FILE ... from <project>:/...` or `=== NEW FROM ===` copies from a sibling git repo that is not on `main`/`master` or has uncommitted changes; rebrand `rust/crates/layered-rules` -> `rust/crates/layered-content`, `[L1-Layered]`, `workflow_commands.txt`, and `N021` to the **layered content** family name (keeping rules as layered rules)

- feat(edit): extract standalone, stateless `scoped-edit` crate (`rust/crates/scoped-edit`, zero harness dependencies -- only `regex` + `serde_json`, with `--stream` JSON stdio bridge for Python/Go/TS/C# snap-in) covering multi-language scope resolution, exact/fuzzy/whitespace-blind/elided hunk matching, `=== LINE EDITS ===`, `@TEXT_REPLACE`, `copy_range`, CPython-compatible `difflib` opcodes, and atomic writes; wire `harness-core` (`hunk.rs`, `r1/scope.rs`, `r1/matching.rs`, `r1/difflib.rs`) onto `scoped-edit` as single source of truth

- feat(ui): color manual-chat terminal output automatically using the desk tab's shared `paint_line()` in `OutputTee` (cyan headers, green successes, red refusals/failures, yellow tips/warnings/next steps, dim metadata) when stdout is an interactive TTY (respecting `NO_COLOR` / `LLM_HARNESS_COLOR=0`), while keeping clipboard copies, replays, and piped/agent output 100% plain text

- feat(run): auto-translate simple shell file-read (`cat`, `Get-Content`, `type`) and directory-list (`ls`, `dir`, `Get-ChildItem`) `@RUN` commands into native `@PROBE` / `@LIST_DIR` / `@LIST_RECURSIVE` with a `[TIP]` (and emit a non-blocking `[TIP]` on complex shell reads) so the AI's turn is never wasted

- fix(rules,docs): ban using `@RUN`/`@RUN_BLOCK` as a file browser/reader in `[L1-Script]` (pointing sibling-repo reads to `@ATTACH` `name::/<path>` / `case/coordination`), hide the manual-chat `@CONFIRM` guide from auto-shell by moving it to `[L1-Harness] (chat)`, and record the audience-hiding principle ("hide instead of forbid") in `docs/specs/layered-writing.md`

- feat(copy): extend existing `@NEW_FILE /<dst> from <project>:/<src> [| replace] [| <first> | <stop>]` for zero-token verbatim file and recursive folder transfer across registered/`@ATTACH`/`@PEER` projects (or same workspace), and add `=== NEW FROM ===` inside `@HUNK` to snap-and-replace a symbol `#scope` verbatim without adding any new `@`-directive

- fix(trust,desk): switch back to `base` and delete empty, clean checkpoint branches on `--trust off`, and print a `[DESK HINT]` in `desk_waits_unseen` listing any already-open live desk tabs in the workspace when a chat queues under a different `@SESSION` name

- feat(scope): add anchor-relative line offsets (`Anchor +N`, `Anchor -N`, `Anchor +N..+M`, `Anchor +N..<+M`) and cross-layer anchor-to-anchor ranges (`AnchorA .. AnchorB` inclusive, `AnchorA ..< AnchorB` exclusive, with optional endpoint offsets) in `r1/scope.rs::resolve_code_scope()`, automatically shared by `@SCOPE`, `@HUNK`, and `@PROBE | Scope`; update `README.md` with recent `main` features and the 7-crate workspace layout.

- feat(guard): extend `r2/guard.rs` and `r1/footer_more.rs::main_drift_file_owners()` to block edits on non-`main` branches to files modified by newer commits on `main`/`origin/main` (or `master`/`origin/master`), safely skipping active merge/rebase/cherry-pick states, shared merge-driver files, `.llm_harness/`/`.terminal-only/` memory, and branch-only files, with explicit override via `--allow-parked <ref>`.

- feat(lan,tests): implement `N059` LAN device address rediscovery (`r1/lan.rs`, wired into `r1/run.rs`) — diagnoses failed private-IPv4 SSH/network `@RUN` commands with optional disconnected project-drive hint, remembers device MACs machine-locally from the OS neighbour table on successful runs (never committed), suggests a moved DHCP address from the local neighbour table without scanning or auto-switching, and names the router DHCP reservation fix once; fix `r4b::card::tests::card_bits` (+200 chars from `@XREF`/`@REDO` card updates) and serialize `r3::sandbox::tests::sandbox_cache_includes_cargo_and_busy_guard_tracks_pid` (full `harness-core` suite 424/424 green).

- feat(guard): add parked-branch file-overlap safeguard in `harness-core` (`r1/footer_more.rs`, `r2/guard.rs`, `r4b/mainrun.rs`) — refuses edits touching files modified on an unmerged parked remote branch (ignoring `.llm_harness/` and `.terminal-only/` memory files and leaving unrelated files editable), surfaces `INSIDE YOUR SCOPE:` in the `PARKED:` footer, and supports explicit user override via `--allow-parked <branch>` (`@DESK --allow-parked <branch>` in auto-shell).

- fix(rules,kb): add triple-backtick fence safety (BT3 sentinel / 4-space indented Markdown) to `[L1-Script]` so it survives compaction without needing a manual `@KB` pull, and update `chatui-triple-backticks` in `knowledge/chat-interfaces.txt`

- fix(rules): update `[L1-Script]` missing-output rule to report unconfirmed effects without falsely claiming `[validated]` that the user did not run the script, exempt zero-directive/idle scripts, and allow cheap read-only `@GIT_STATUS`/`@PROBE` verification when ambiguous

- feat(layered): extract standalone, stateless, zero-harness-dependency `layered-rules` crate (`rust/crates/layered-rules`, with JSON stdio binary for Go/Python/TS snap-in) and wire `harness-core` (`when.rs` and `layered.rs`) directly onto it

- fix(desk,hooks): open the bound session's desk tab automatically from Antigravity's outside-sandbox `--hook-turn` hook (matching `--new-turn`), and queue `@DESK` scripts and commands as `unseen` in `desk_send` / `desk_send_cmd` instead of refusing when no tab is open yet

- feat(redo): infer `@WORKSPACE` from CWD when `@REDO <n>` matches a saved run there, add `@DROP @FILE /<path>` and `@DROP @RUN <prefix>` shorthand inside `@REDO`, and document `@WORKSPACE` / `@DROP` in `[L1-Script]`, `@HELP REDO`, and refusal hints

- feat(hooks): wire native `Stop` end-of-turn hook (`--hook-stop <agent>`) for Antigravity and Claude Code so desk tabs flip immediately to `CHAT DONE: your turn` instead of waiting for `DESK_TURN_QUIET_S`

- feat(cli): make **Connect AI apps** (`hooks`) and **Upgrade dependencies** (`upgrade-deps`) interactive arrow-key submenus showing per-platform hook status (Antigravity / Claude Code) and live dependency versions (CBM with GitHub latest pre-check before prompting, Rust, Docker, Git, Python)

- feat(graph): add `[DIRECT]` / `[INFERRED]` / `[AMBIGUOUS]` / `[RUNTIME]` / `[TEXT-FALLBACK]` evidence provenance, index freshness/coverage metadata, `@XREF <sym> | tests`, `@XREF status`, and a zero-Python Rust reader for optional local Graphify `graph.json` (`@XREF <topic> | related`)

- feat(footer): a refresh (@L1_REFRESH, and the first run after a host compaction once that signal lands) prints whole what the footer otherwise shortens: this chat's scope paths, its hand-outs, the contracts with their text and the text of unanswered messages

- feat(names): after a rename, messages and events still queued for the old name follow the session, its own chat sending the old name goes on under the new one, and any other chat is refused the old name

- feat(names): a rename carries the session's trust, contracts, swarm record, inbox listener and desk tab too, and the owner's question names what keeps the old name (a worker's branch, folder and run log)

- feat(footer): the THIS SESSION line says the role first, `role: <job> (<state>)`, or `NO ROLE: pick one with @ROLE ...`, then the privileges as `may: ...`; the name check prints right under it on every run until the owner answers

- fix(names): the name check reads the job as sessions record it today, as text, so it speaks for them too

- feat(names): the name check speaks for sessions that recorded no area too (the area is taken from the name), shows on every run with the exact `@SESSION_NAME <new> | <why>` that asks the owner, and the owner's y renames the session, keeping the old name as an alias that still receives messages and is never given to another session; while it has unmerged work a y waits for the merge

- feat(names): a session's name is checked against its recorded roles and area, and a footer line asks the chat to propose `<area>-<role>` to the owner; a privilege (worker, advisor) is never read as a role, an unknown role or area is kept as written, and the owner's n quiets it until the roles or the area change

- feat(names): one function cleans and checks a session name, and a `+` joins its parts (`ui+backend-developer`) instead of turning into `-`; a name with nothing usable or over 64 characters is refused with the reason

- refactor(engine): an install, an update, a push after a keep and the menu work from a harness folder or an install without `harness.py`; one that has it goes on as before

- fix(run): a run in a repository with no commit yet is no longer told that its checkout moved, and every run asks git for the branch once less

- fix(output): with the experimental context mode on, a run's small results are shown whole ahead of a long footer, whose last rules come with the next run; a new chat's first run used to show none of its own results

- feat(desk): a request from a chat that cannot open a desk tab (inside Antigravity's sandbox, or when the window does not start) waits in the desk queue, marked unseen, instead of being dropped; the chat is told that nobody has seen it yet and why, and the tab that later shows it warns of its age

- feat(team): `@TEAM propose` asks for each member's first reads (or a reason for none), so no worker starts with nothing read; a closed worker of another leader is no longer offered as one that can be reopened

- fix(antigravity): a project on a mapped network drive (SSHFS) is found when the host runs the chat under the drive's network path, and the app's sandbox gets an Allow rule for the state folder under that path too

- fix(harness): Docker Desktop is started through the user's own desktop shell, since a start from a chat's run crashed it; a pull that renames the memory folder no longer aborts over changed token counts; the install shows its steps instead of compiler warnings

- docs(readme): the web page, teams, roles as privilege and role, and the desk tab's several waiting requests; the project folder is `.terminal-only`, and commands name `llm_harness`

- feat(team): an answer on the page, in the desk tab or the leader's new `@TEAM withdraw <id>` closes a proposal everywhere and cancels its other waiting desk approvals

- feat(team): an open team proposal is marked outdated, with the reason, when a reused chat is gone or busy or its files are held by another session; it takes no approval until its leader proposes it again

- feat(page): every open team proposal can be reached, newest first, with "N open: next", and an answer names the proposal it answers

- feat(engine): `@HANDSHAKE <session>` prints an unclaimed session's first script again, with the reads kept for it; for a claimed session it names the chat that holds it

- feat(engine): a `@PREFETCH` also takes `@SESSIONS`, `@HISTORY`, `@NOTE_LIST`, `@CONTRACTS`, `@VERDICTS`, `@GIT_COMPARE` and `@HELP`; a line that is not read-only is left out alone and named, instead of dropping the whole block

- fix(swarm): `@RETURN <leader> | <result>` from a worker frees its files and sends the result to its leader, once its changes are committed

- fix(page): saves from the page work in a project on an SSHFS drive

- fix(engine): the note about a run that takes long says which step it waits in, or that a question waits for the user; the timing line never shows a negative phase

- docs(roles): the git holder, one session of a git project that merges, pushes, tags and writes the changelog (docs/specs/team-and-roles.md 1d, not built yet)

- fix(engine): a project on an SSHFS or other network drive no longer holds every prompt back with "Access is denied (making the folder .git\llm_harness)": a folder that is already there counts as made, whatever the drive answers

- feat(page): each session card shows its desk channels as rows, with the answers right there and a confirmation for Stop and every choice other than the default; one console per card, which a prompt borrows and gives back; a "waiting for you: show next" button

- feat(page): the Projects page no longer lists approvals; its count leads to the session card that asks

- feat(page): a team proposal leaves the page once it is answered, withdrawn or empty; the member form opens with the member's own role, reused chat and prefetch, and saves only read-only prefetch lines

- fix(page): the Consoles button keeps each console on or off across reloads

- feat(engine): `@MORE <message id>` prints a message whole again, and a message that a cut kept from the chat stays undelivered and prints in full on the next run

- fix(engine): `@MORE` gives a run's own cut results first; an older prompt's unread ones are named with the run that prints them again

- feat(swarm): a leader reads its own open workers' worktrees as `<worker>::/path`, read-only, without attaching them; two running workers of one leader can message each other; the leader's DELEGATED follows each worker's real scope

- fix(swarm): a worker hands its files back to its own leader with `@RETURN` in auto-shell

- fix(engine): a refused `@RUN` names the git command it matched and ends the script as failed, so a commit after it does not land

- docs(rules): the git gate names `@GIT_COMPARE` and `@GIT_CONFLICTS`, the pace rule says when to send `@DUTY`, and the page advisor's prototype shows look and motion while its flows go in docs/specs/

- fix(engine): a save Windows refuses for a moment is tried again for up to a second, then written straight to its file, instead of holding the prompt back at once; one that still fails names the file or folder

- fix(desk): a waiting prompt's title names what its script does (merges a branch, hands files over, sends a message, or the directive itself) and says "reads only" only when nothing else is in it

- docs(rules): a leader runs the whole approved team at full pace and never pauses a worker to save usage; the knowledge library also takes a cause that fell steeply even once

- feat(storage): a project's memory folder `.llm_harness` becomes `.terminal-only` on its first run with this version, once: `.gitignore`, `.gitattributes` and `info/exclude` gain a line for the new name beside each old one, and a tracked folder is moved in one commit of its own. A folder the harness did not make is never touched. A move git refused, or that a killed run left half committed, is finished by a later run; a rename Windows refuses changes nothing and is tried again. An old folder that comes back holding only run state is merged into the new one and kept as a backup in the harness home; one with anything else in it is refused with a message

- perf(trust): keeping a review with c or p goes on with the running sandbox (its `/tmp` and builds stay) when it still fits the same chat, image and mounts; a keep of only docs, notes or Markdown rebuilds nothing, and each keep prints the seconds of its steps

- fix(trust): a trusted `@RUN` never runs in, or restarts, a sandbox whose read-only folders no longer fit, such as one started before the memory folder's move: a fresh sandbox takes its place

- fix(desk): a commit of only docs or project memory opens no review of its own; it is part of the next one, or `@DESK --recommend` opens it

- feat(page): a single line that is cut off scrolls by itself after a short pause instead of on hover; it stays still under reduced motion, while the tab is hidden, or while its text is selected

- fix(notes): a malformed line in `notes.md` is reported by name instead of stopping every run

- fix(output): a run that outlives the hold time cuts its rules footer to the host's limit; the rules left out lead the next run

- feat(sessions): `@UNCLAIM` hands a whole team to another computer through git: each session's file also carries its role and what it owes, skills, tags, files, first reads and leader; a leader's hand-over takes its stopped workers and its approved team along. Files are held again only once a chat claims the session there, and the team arrives as a proposal the user approves once; its leader can open the workers again under their own names. A worker may now `@UNCLAIM` itself in auto-shell

- feat(desk): requests that touch different things can be answered and run side by side, up to three at once: a reinstall no longer holds back a merge or a trust request. The harness decides it from what each one touches (folder, branch, installer); a script that can touch anything still runs alone. `e` stops the only run, or the only one on screen

- feat(desk): every run tells the chat what its desk tab holds: what runs and since when it is silent, what waits for the user, and what is queued behind what

- feat(desk): the prompt stays at the bottom of the desk tab while you scroll what is above it; `s` shows the next waiting prompt and goes round, so a skipped one always comes back; a prompt that arrives meanwhile only changes the count. The mouse scrollback moved from `s` to `b`

- fix(messages): a message to a swarm worker or another folder no longer holds the sender's later scripts in auto-shell; an answer settles it, '@WAIT_MSG drop <id>' stops waiting without taking the message back, and the footer names whom it waits on

- fix(sessions): the commits named since a handoff leave out the harness's own memory commits, and such a commit names the folder it adds instead of "()"

- fix(kb): an entry added with '@KB add' is found at once

- fix(menu): on Windows the arrow keys move the pointer again instead of jumping to the option that starts with H or P; the desk tab reads its keys the same way now, so Down can no longer arrive there as `p`

- fix(menu): "Start a new chat" prints its text again instead of stopping with `KeyError: GOAL`

- fix(cli): options only the engine knows (`--merge`, `--context-export`, `--context-import`, `--swarm-watch` and others) work again without `--engine` in front

- fix(desk): a review whose files the chat is editing again shows as queued, with the file named, until the chat commits, instead of taking a `p` that is then refused

- feat(desk): a swarm worker's window and the all-workers window use the desk tab's own screen: coloured code and diffs, pinned lines with scrolling that stays in place, views, outputs on or off, selection and copy; they stay read-only

- fix(desk): a merge whose branch still waits for its `--trust review` is queued behind that review and takes no `y` until it is answered, in the desk tab and on the page

- refactor(rust): the code only the native runner used is gone, the `harness-fs` crate among it, and with it an unused sandbox runner that gave the network to any command that merely began with a dependency install; the sandbox chats use gives it only to an install that is the whole command

- feat(desk): a request queued behind a running one already shows, greyed out, the keys it will ask for and what each does, in the desk tab and on the page

- refactor(cli): one runner: a script piped into `llm_harness` without `--engine` and the menu's "Paste a script" run on the engine that chats use; the separate native runner, `--native` and `--parse-check` are gone

- feat(scopes): a chat whose uncommitted changes block another chat's edit or commit is told, and the blocked chat hears when the file is free

- fix(page): the web page and the menu show and save a git worktree's own messages, contracts and settings, and a project without git keeps its state in its memory folder; one pair of functions in harness-core names both state folders

- fix(git): `@GIT_MERGE` says when there was nothing to merge, and names the review that still holds the branch's work; it waits while the user's c or p on that branch runs

- fix(rules): one action is confirmed once, in one place: a chat sends what the user already agreed to without `@CONFIRM`, and does not ask in words what a prompt will ask anyway; a script whose `@CONFIRM` has nothing before it to judge says so

- fix(trust): c and p in `--trust review` give trust back right after the merge and the push; the install then runs on its own, from a copy of exactly the kept commit, so nothing edited meanwhile gets in, and two installs never run at once; a worker's script waits while its leader's work is being reviewed instead of reporting itself blocked

- fix(install): keeping work that changed only Rust code or the web page installs it; before, nothing was installed and nothing said so

- feat(groups): `@GROUP` lets chats that share a topic, also in other worktrees, form a group: `tell` all, `ask` one question and get one answer (from the member that holds the files named, else the representative; the others get a copy that wakes nobody), or `poll` everyone; only the user pins the representative, adds or removes another chat, or deletes a group, in the desk tab or on the web page

- fix(desk): a chat's script sent while `--trust review` keeps its work waits for the review to end, however long, instead of asking the user; one that only reads does not wait; a request behind a running command says QUEUED and notifies only once the user can answer it

- fix(install): an install no longer stops running harness commands, other chats' scripts, waits and worker watchers included; the running program is moved aside instead

- feat(edit): `@TEXT_REPLACE` takes exact text of several lines, whose first and last may be part of a line

- fix(help): `@HELP TEAM` and `@HELP DESK` print their syntax instead of "no directive named"

- fix(swarm): a worker opens only when the user approved it by name, with no files beyond the approved ones (before, only the number of members was checked, and nothing without an approved team); a leader grows or changes an approved team with a review of just the added or changed members, and the approved team stays valid meanwhile

- feat(sessions): `@PREFETCH <session> | <why>` passes read-only lines to a session that already runs, with a `@MESSAGE` or `@DELEGATE` or alone; they run once, when it acknowledges or answers that message, say who holds each file and whether the holder has newer changes, leave out lines it still has unchanged, and move no claim

- feat(roles): `--session-role <session> "<your own words>"` and Set role on a card accept a role the harness does not define; it changes the role's name only, never the privileges

- feat(desk): a card's state shows the result and acceptance its chat reported, marked as not confirmed by the owner; Set role suggests the roles the engine defines instead of the roles other cards already hold

- fix(sessions): a session that holds files is told when another session releases files next to or inside its own; the release notice named no files, so it was always filtered out

- feat(roles): a role says what it delivers and when it ends, apart from the worker, advisor and leader privileges; `@DUTY` reports it as waiting, delivered, handed over or ended, a result the user must accept needs their words, and a role that was handed over takes no new files until the user gives the session a role again; new roles ui-advisor, po and developer

- feat(context): `@MORE runs` lists a chat's finished runs and `@MORE S-<n>` prints what one printed, in parts when it is long, so a run the host moved to the background is read instead of run again

- fix(desk): session tree: card positions set by hand are kept per project across closing the page, restarts and a new port; My layout and Earlier bring them back after a preset; the clicked card stays in front

- feat(desk): session tree: team preview cards take normal tree slots, show NEW or REUSE and draw a labelled reuse arrow; session cards show app, auto-shell or manual, machine, knowledge tags, job and skills

- feat(desk): the page's right sidebar can be resized by dragging its left edge; the width is kept, and a double-click resets it

- fix(desk): saving an edited team proposal on the page keeps the engine's member and proposal fields

- feat(storage): a project whose memory folder is named .terminal-only is recognised by the menu, the hooks and guards, the OpenCode plugin and the setup scripts; .llm_harness keeps working

- fix(desk): the Rust hooks no longer take every folder under your home folder for one Terminal-Only project because of the harness's own ~/.llm_harness

- fix(setup): setup chooses the folder for tokens.json again after it pulls, so a pull that brings the memory folder's new name never writes it back under the old one

- fix(team): approving or rejecting a team wakes the chat that proposed it wherever the user answers, also when that chat works in a worktree, and its next run says which proposal was answered, once; the line that says why a background `@WAIT_MSG inbox` ended is printed at last

- feat(team): a worker opened for an approved member gets the reads the user approved in its first script, also when the leader writes no `@PREFETCH` block; reads the leader adds are named in the output, and the member's role and skills stay on the session's record (`job`, `skills`)

- feat(team): before a proposal the harness evaluates the sessions of every checkout and the closed workers, one line per chat (app, auto-shell or manual, machine, wakeable, free, last aim), and refuses a `new` member whose files a free chat already worked on unless its line gives `| why: <reason>`; a member line may also carry `| skills:` and `| prefetch:`

- fix(core): the folder move (still off) changes nothing when a git file cannot be read or written, never touches the installed harness in the home folder, and follows ignore lines with a BOM, `**/` or `*`

- feat(rules): a request that arrives while a chat is working joins its `Todo:` note and is taken in order afterwards, instead of pulling the chat off its current step; only stop, a correction, "now" or "first", a danger to data or a question answerable at once act immediately

- feat(swarm): `@SPLIT <name> | <aim> | <paths> | <brief> | reopen` brings a closed worker back in the chat and folder it had, moved up to the leader's commit; it refuses, and never opens an empty new chat, when that chat's history is gone or its branch or folder still holds work

- fix(msg): messages follow a chat into its worktree also after its host continued it under a new id, once the old one has been quiet for half an hour

- refactor(core): one function names a project's memory folder and tells ours from another tool's by files only the harness writes; the move to `.terminal-only` is written and tested but switched off until every part asks it

- fix(desk): a desk tab that restarts while an install is still swapping the program keeps trying for a minute instead of dying after a second, and its log names the reason a start failed

- fix(web): the page shown is the one built into the installed program, not the project folder's own `ui.html`, so a page opened on an older checkout no longer shows old labels; `LLM_HARNESS_LIVE_UI=1` reads the project's file while working on the page

- feat(web): the aim of a team member and of a new session is edited in a box of several lines that scrolls

- docs(team): a leader evaluates existing sessions for reuse by default (app, machine, wakeable, free, relevant); requirements in docs/specs/team-and-roles.md

- fix(desk): a review shows the chat's recommendation from its first showing: the harness's own commit of the changelog, trees or backlog no longer hides it, a trusted `@GIT_MERGE` must carry one as a commit does, a waiting review is drawn again when the recommendation changes, and one without any says so

- fix(team): `@TEAM propose` takes one line per member (name, role, host, aim, files) and saves them where the web page reads them, also from a worktree, so the user can read, edit and approve a chat's team there; `@TEAM approve` shows the members in the desk tab and refuses when they changed after they were shown; the proposing chat then opens its workers itself

- perf(footer): contracts, the sandbox's limits, a campaign's legend, handed-out files, unfinished work and waiting messages print in full once per prompt, and again when they change or after a compaction, else as one short line; only the newest full text counts as shown, and nothing a waiting run printed does

- fix(search): `@GREP text | /file` searches that file, instead of the whole project for the text with the bar in it

- fix(desk): a trusted chat's `@GIT_MERGE` opens the `--trust review` by itself, as its commits do, and `@DESK --recommend` opens one when none waits instead of only saying the review shows it

- feat(messages): messages follow a chat into its git worktree: the same host chat under the same session name in another checkout gets that checkout's messages (queued ones move along once, and coming back ends it), replies go back to the sender's folder and end its wait, `@MSG_REDIRECT <folder | off>` sets and clears it by hand in auto-shell and manual chat alike, and a redirect to a folder that is gone says so and keeps the message

- feat(hooks): once `bin/llm_harness(.exe)` is installed and the engine switch says rust, chats are told to pipe scripts into `& '<path>' --engine` instead of `python harness.py`; the python call stays accepted, and the guards take exactly these two forms

- fix(engine): `llm_harness --engine` starts the engine exactly as `llm_harness_engine` does; it crashed with `KeyError: THIS SESSION`

- fix(privacy): chats obey the "Carry sessions" setting: `redact` leaves the brief, link and computer name out of the committed `.llm_harness/sessions` files and `off` writes none; before, only the unused native runner read it and chats always wrote everything

- fix(web): a team proposal made by a chat with `@TEAM` shows on the page, and saving one there keeps the others, since both now use one record

- fix(web): a project created on the page keeps its goal in `.llm_harness/goal.md`, where chats read it, instead of `.terminal-only/goal.txt`

- feat(prefetch): a worker that takes files opens only when the leader's script carries its `@PREFETCH` block (an empty one says there is nothing to read), and a split or unclaimed session with files and no block says so

- fix(git): a leader can merge a worker's branch while its workers run, since they change files only in their own worktrees; a chat holding files in the same folder still stops a merge

- fix(web): the page of any checkout shows the sessions of the main folder and every worktree in one tree, so a leader's workers stand under it, and ends, scopes or changes the role of each where it lives

- fix(prefetch): `@PREFETCH` works in the engine chats use (it was only in the separate native runner, so a split ignored it): the reads run in the first script of the chat that claims the session, a worker's own worktree included

- feat(web): a chat's console on the page is its desk tab: the script that waits with its preview, `y`/`n` or a review's choices, the run's output as it comes, stop, and a line that takes the same keys or tells the chat something; a chat that asks opens its console by itself, and a worktree's page shows its chats and requests

- fix(web): a message shows how far it got (sent, delivered, acked, accepted, replied) instead of `unread` until someone handled it

- fix(desk): a merge or pull that can only be refused is said to the chat instead of asking the user; a chat that released its files no longer blocks a merge; an approved script with a refused step exits 1; a desk run is waited for as long as its answer may take

- fix(install): an install notes the commit it was built from and warns when it goes back, naming the commits it loses; `run.cmd` and `run.sh` rebuild when the installed programs came from another folder or branch

- fix(output): the unread-results notice is said once per amount that waits, and git's line-ending warnings are counted instead of printed

- fix(roles): a session that holds files can take `leader+worker` and keep them; the check applied the pure leader's `no files` to every set with a leader in it

- fix(desk,install): after an update a chat's desk tab renews itself, so nobody has to close it; an install from a branch other than main asks nothing, and one the harness starts no longer opens the menu instead; requests answered in the menu, `--desk-watch` or the web page run on the engine like those of the desk tab, and a queued harness command is listed there instead of being reported as run

- feat(steps): `@SCOPE_END`, `@SESSION_END` and `@MESSAGE` take a condition, `| if ok`, `failed`, `committed` or `pushed`, so a script can commit, push and close its scope in one turn; a step whose condition was not reached is skipped and says why

- feat(rules): an exit of a layered rule can combine signals and what the chat reports with all, any, none, xor and not; a report waits, says what is missing (`[RULE STAY]`), and the harness moves the rule once the rest holds

- feat(swarm): a leader picks a worker's model with `| run <host>:<model>` and moves a running, paused or limit-stopped worker to another with `@BRAKE <worker> | model <model>`; a team member's host takes the same form

- feat(web): the page now lists unfinished work, checks the architecture tree, searches the knowledge library, and shows and changes the programs chats may run and the advanced switches, as the terminal menu does

- fix(desk): a desk tab opened by Windows Terminal knows its install, so it is no longer called older than the chat and refused; a script's review waits until all of its commits are made, so a keep is not refused over its shared files; on a checkpoint that holds commits, a shared file the upstream also changed stays editable, and an edit that would conflict is kept back

- feat(menu): one arrow-key menu replaces the two lettered ones. Up/Down moves the pointer and the description below follows it, Enter opens, Esc goes back, q quits; over a pipe the same options come as a numbered list. It now also adds, edits and removes notes and contracts, prepares and ends sessions, changes held files, the goal and the settings, switches project and starts trust, as the web page does. Menu and page draw on one action list (`harness-desk/src/actions.rs`), and tests fail when either side lacks an action without a stated reason. `docs/features.txt` logs every feature that exists in several variants (by host, kind of layered text, interface or chat type) with yes, gap or unknown for each; a missing variant fails a test.

- fix(trust): trust switched on from the web page now names the chat's own id, so the harness applies it; before, it applied to no chat.

- fix(trust): approving a queued `--trust review` in the terminal menu, `--desk-watch` or the web page no longer keeps (merges) the work by itself; the review lists its commits and waits for keep, continue, discard or rollback, and an answer given anywhere clears it from the queue.

- docs(rules): clarify `[handover]` `@PREFETCH` guidance in `workflow_commands.txt` and `README.md` so chats keep prefetch quick (only already-known context + obvious next-turn probes to save 1-2 warm-up turns, never spending extra turns exploring or planning probes before splitting).

- fix(hooks): allow Claude Code's `PowerShell` (`PowerShell`/`powershell`/`pwsh`) tool in `harness-desk::hooks::evaluate_pretool()` when the command is strictly a harness script call, keep Antigravity's `.system_generated/steps` refusal hint Antigravity-only, resolve hook workspaces via `resolve_hook_workspace()` in `harness-cli --hook-pretool`, and deduplicate old Python/Rust/`auto_shell_hook.cmd` (`cmd` + `args`) `llm_harness` entries across all hook events in `install_host_hooks()` (`merge_dedup_claude_hooks()`).

- fix(worktree,wrapup): allow `@GIT_WORKTREE remove` in `r1/repo_ops.rs` (`worktree_dirty_non_tokens()`) to remove a worktree with `--force` when `.llm_harness/tokens.json` (or `<notes_dir>/tokens.json`) is the only dirty file, and emit `[UNPUSHED COMMITS]` / `[UNPUSHED BRANCH]` warnings on `@SESSION_END` in `r2/scopechange.rs` (`unpushed_commits_warning()`) when ending a session with local-only commits.

- fix(trust): check `git worktree list --porcelain` before `trust_off()` in `r3/keep.rs::checkpoint_act()` (via `worktree_holding_branch()`) so `keep` and `discard` refuse cleanly with trust kept ON when the base branch is checked out in another worktree.

- fix(messages): allow explicit `| wait reply|ack|both` on `re M-###` replies in `r3/waits.rs::_queue_auto_wait()` (while keeping plain replies no-wait by default so chats cannot deadlock in reply chains), and update `README.md` with the new `@TEAM`, messaging, shared-file, sandbox, and reliability updates.

- fix(rust-runner): fix all 4 live `--switch-rust` frictions and `--trust review` wakeup — gate untrusted auto-shell writes to the desk tab in `harness-cli::native`, route trusted `@RUN`/`@RUN_BLOCK` into Docker (`run_in_docker_sandbox`), launch Windows Terminal desk tab on `@DESK` (`try_launch_desk_tab`) with `@DESK --wait` + `desk_done.jsonl` emission from `apply_review_action()`, resolve real hook workspaces in `resolve_hook_workspace()`, parse markdown `- **L1 Rule**` lines in `parse_standing_rules()`, and update `README.md` with v3.21 features.

- feat(ui,storage,rules): add `[unattended]` (`"I'm going off"` / `"I'm going to sleep"`) layered case in `workflow_commands.txt`; add safe fingerprinted `.llm_harness` -> `.terminal-only` migration & resolution (`harness_core::storage`) that skips foreign/empty `.llm_harness` folders untouched; update Web UI/HTML CLI (`harness-desk::web`, `ui.html`) with single-line right-fade horizontal scroll (replacing `...`), collapsible Session Tree header bar, **Initialize project** modal with native OS folder picker (`/api/workspace/pick`, `/api/workspace/init`), and **Copy `@HANDSHAKE`** inside the `"You"` root node sidebar.

- feat(prefetch): allow bare `@PREFETCH ... @END_PREFETCH` (defaulting to the current session) so `@UNCLAIM` inherits the exact same read-only prefetch warm-up as `@SPLIT`, and updated `[handover]` in `workflow_commands.txt` to encourage generous relevant prefetch blocks on both `@SPLIT` and `@UNCLAIM`.

- feat(team-prefetch): wire leader inbox wakeup (`[TEAM APPROVED]` / `[TEAM REJECTED]`) and optional `{ "launch": true }` on `POST /api/team/approve` in `harness-desk::web`; add strictly read-only `@PREFETCH <session> ... @END_PREFETCH` in `harness-core::script` and `harness-cli::native` (refusing any mutating directive, suppressing raw probe output in the splitting chat, and auto-executing once when the new chat claims the session via `@SESSION <name>`, working in both auto-shell and manual chat per `N031`).

- feat(team): complete Team Preview & Approve across script, terminal CLI, and Web UI (`N031`) — added `@TEAM show|propose ... @END_TEAM|approve|launch|reject` in `harness-core::script` and `harness-cli::native` (refusing auto-shell self-approval), added `--team [show|review|approve|launch|reject]` in `harness-cli::main` and menu `m` in `harness-cli::menu` with plain-text preview (`format_team_preview`) + `reusable_sessions`, and added `approve_team_proposal_with_launch()` in `harness-desk::web` to create isolated `swarm/<leader>/<member>` worktrees, inherit the main checkout's `work_mode`, and launch headless host CLIs.

- fix(rust-backlog): execute `@RUN_BLOCK` and long/multi-line `@RUN` commands from a RAII-cleaned temporary script file (`run_block_capture_with_timeout` in `harness-desk::runner`, wired into `harness-cli::native`) to avoid Windows `WinError 206` command-line limits; add `harness-rules::footer::render_role_rule()` stripping contradictory leader/advisor no-write clauses when `worker` is also held; fix drifted `tree_hashes.json` tuple check in `tests/tree_hashes_memory_test.py`.

- fix(tree): scope `TREE SYNC PENDING` symbol and anchor checks strictly to the edited file's own branch(es) and strip parenthesized descriptions from def heads in `r1/fileops.rs` (clearing prose/sibling false positives such as `-Reset` and `-Loop`), and route bare `@TREE sync` `auto_tree` lookups in `r4b/mainrun.rs` via `r1/tree.rs::tree_find_sync_target()` (exact match first, then deepest matching parent folder across split trees, handling unstripped root prefixes).

- feat(messages): tag every incoming message in `=== MESSAGES FOR THIS SESSION ===` (`r2/events.rs::format_incoming_message_req()`) with its sender's wait requirement (`[BLOCKING -- reply with @MESSAGE ... | re M-xxx <answer>]`, `[REPLY REQUESTED ...]`, `[ACK REQUIRED ...]`, `[ACK REQUESTED ...]`, or `[FYI -- @MSG_ACK only]`) so receivers know on the first turn whether to reply or ack.

- feat(team): wire `@TEAM [list | show | eval | propose | drop | swap | approve]` in `r1/payload.rs`, `r2/team.rs`, and `r4b/mainrun.rs` (routing `approve` through the desk tab in auto-shell and `[y/N]` in manual terminal, N031) and add upfront solo-vs-team evaluation guidance to `[leader]` in `workflow_commands.txt`.

- feat(team): add `r2/team.rs` with upfront solo-vs-team requirement evaluation (`evaluate_requirement()`), reusable idle-chat discovery (`find_reusable_chats()`), single `team.json` proposal record (`drop_team_member()`, `swap_team_member_mode()`, `approve_team_proposal()`), and text preview (`format_team_preview()`); drop the hardcoded `SWARM_CAP = 2` in `r2/swarm.rs::swarm_gate()` in favor of `team_approved_limit()` (docs/plan.md decision 3).

- feat(scopes): auto-commit cleanly edited shared project-wide files (`git.json` `shared_files`, defaulting to `CHANGELOG.md`, `docs/backlog.md`, `docs/trees/tree_*.txt`, `rust/Cargo.lock`) and release their bare scope claims right after in `r2/scopes.rs::auto_commit_shared()`.

- fix(engine): record the checkout branch after `review_wait()` and emit `[CHECKPOINT UPDATED]` in `r4b/mainrun.rs` when a concurrent `--trust review` moves the branch during a run.

- fix(checks): prefer `python` over `python3` on Windows, skip Microsoft Store `WindowsApps` alias stubs (`is_win_store_python_stub()`, `find_syntax_python()`), treat exit `9009` as `UNCHECKED`, and fall back to `stderr` in `r1/checks.rs::check_files()` so valid `.py` edits are not falsely rolled back with `SYNTAX ERROR -> restored ()`.

- fix(verdicts): format confirmed verdict dates in local time (`engine::common::localtime` + `strftime`) instead of UTC in `r1/verdicts.rs::verdict_provenance()`.

- fix(sandbox): add `("CARGO_HOME", "/cache/cargo")` to `SANDBOX_CACHE_ENV` (`r3/sandbox.rs`) so Cargo downloads persist across container restarts in the shared `llm-harness-cache` volume, and wait for active sandbox `@RUN` commands (`SandboxBusyGuard` in `r1/run.rs`, `wait_for_sandbox_idle()` in `r3/keep.rs`) before `sandbox_stop()` so `--trust review` does not kill an in-flight command with exit 137.

- fix(engine): expand `@REDO` before `WORK MODE`, `@TREE sync | prune`, `desk_send`, and untrusted-edit guards in `r4b/mainrun.rs::script_body()` so a `@REDO` targeting an edit, `tree_sync`, or `desk_ops` script cannot bypass permission gates.

- fix(run): execute multiline or long (`> 4000` chars) PowerShell `@RUN` / `@RUN_BLOCK` commands from a temporary UTF-8-BOM `.ps1` file (`r1/run.rs`: `should_use_ps_script_file()`, `build_ps_script_bytes()`) instead of `-Command`, avoiding Windows `WinError 206` command-line limits, and clean up the temp file afterward.

- fix(desk): use `desk_tab_alive()` instead of `pid_alive()` during `desk_open()` restart/open waits (`r2/deskopen.rs`) so Antigravity's Windows sandbox recognizes restarted host tabs via their heartbeat, and report whether a still-stale tab is busy with a running item or stuck on a specific stamp mismatch (`desk_running_label()`, `stale_desk_message()`).

- feat(git): support `@GIT_PUSH <branch>` for this project's active trust checkpoint `base_branch` (such as a swarm integration branch checked out nowhere) in `r1/repo_ops.rs` (`parse_push_target()`, `is_checkpoint_base_push()`) and route it from trusted auto-shell to the desk tab in `r4b/mainrun.rs` for user confirmation; never forced, never protected.

- feat(coord): allow auto-shell `@MESSAGE <sibling> | <text> | wait none` non-blocking check-ins to claimed sibling sessions in `r3/msgsend.rs` (with `autoshell_message_allowed()` unit tests) and add a proactive pre-edit sibling check-in rule in `workflow_commands.txt` (`[L1-Sessions]` / `[L1-Harness]`).

- fix(engine): enforce `@TREE sync | prune` confirmation after `@REDO` expands and resolves `auto_tree` in `r4b/mainrun.rs` (extracting `collect_tree_prune_hits_with` and `confirm_tree_prune`) so `@REDO` cannot bypass prune confirmation.

- fix(engine): re-run `auto_tree` target-file resolution after `@REDO` re-parses the saved script in `r4b/mainrun.rs` (and fall back on empty lookup results) so bare `@TREE sync /<file>` inside `@REDO` resolves to its tree file or `docs/trees/tree_master.txt` instead of failing as `/`.

- fix(run): support top-level `&&` and `||` command chains in Windows PowerShell `@RUN` and `@DESK --run` (`r1/run.rs`), preferring `pwsh` when available and rewriting unquoted chains into PowerShell 5.1 exit-status checks when running on `powershell.exe`.

- fix(tree): sort `TREE SYNC PENDING` items alphabetically by path in `r1/fileops.rs::format_tree_pending_line()` so `serde_json`'s `preserve_order` (`IndexMap`) matches `harness.py`'s `sorted(kept.items())`.

- fix(engine): silence `git add -A` and `git write-tree` stderr in `r3/enforce.rs::content_fingerprint()` so Windows CRLF warnings do not leak ahead of the harness header in host output.

- fix(engine): include `bin/llm_harness_engine(.exe)` in `desk_code_stamp()` (unless `LLM_HARNESS_ENGINE_ARGS=0`) so running Rust desk tabs auto-restart after engine-only rebuilds, and copy uncommitted `work_mode` into newly created swarm worker worktrees in `swarm_launch()`.

- fix(engine): drop contradictory `"orchestration-only role (no file reads or writes)"` prefix when `leader` is combined with `worker` or `advisor` in `[L1-Role]`, and restore the trailing `'s'` unit in `r4b/attached.rs::timed()` (`(0.1s)` matching `harness.py`).

- fix(engine): align Windows `GetForegroundWindow`, `GetWindowThreadProcessId`, and `GetConsoleWindow` extern signatures in `r3/focus.rs` from `*mut c_void` to `isize` (clearing `clashing_extern_declarations` warnings).

- fix(tree): match `added`/`removed` `TREE SYNC PENDING` items against exact normalized tree node paths (`tree_node_paths()`, stripping unstripped depth-0 roots in renamed clones or Docker mounts when not a real top-level dir) instead of bare basenames, and omit `before @SCOPE_END` when the session holds no write scope.

- fix(install): rebuild stale Rust binaries (`bin/llm_harness` and `bin/llm_harness_engine`, including embedded `.txt`/`.html` assets and `Cargo.lock`) in `run.sh --install-only` even when Python files are unchanged.

- fix(install): rebuild stale Rust binaries (`llm_harness.exe` and `llm_harness_engine.exe`, including embedded `.txt`/`.html` assets and `Cargo.lock`) in `run.cmd --install-only` even when Python files are unchanged.

- fix(cli): route `--merge-tokens` through `engine::r4b::merges::merge_tokens_text` so `account`, `machine`, `last_tok`, `last_chars`, and `last_session` fields are preserved (matching `harness.py`), and align `card_bits` / `git_cache_and_constants` tests with the Rust-only `work_mode` and `@GIT_COMPARE` additions.

- feat(git): add read-only `@GIT_COMPARE [<refA> [<refB>]]` (merge base, ahead/behind counts, overlapping files, `--stat` diff, and `merge-tree` conflict preview) and `@GIT_CONFLICTS` (full unmerged conflict hunks with context), and add a section-aware `docs/backlog.md` merge driver (`llm-harness-backlog`).

- fix(git): allow read-only `git merge-base` and `git merge-tree` in `@RUN`, order `@GIT_PULL` / `@GIT_MERGE` after preceding edits and deferred commits (before `@GIT_PUSH`), and add a `CHANGELOG.md` `## Unreleased` merge driver (`llm-harness-changelog`).

- fix(policy): keep `work_mode` as single state in git-tracked `.llm_harness/git.json` (`!.llm_harness/git.json`, preserving `"version": 1` and extra policy keys across CLI, Web UI, and engine writes), drop `solo.json`/`LocalOverrides` dual state for `work_mode`, and keep only ephemeral `seen_commits` in local `solo.json`.

- feat(rust-ui): cut `harness-cli`, `harness-desk`, `run.cmd`, and `run.sh` over to native Rust execution (removing `harness.py` subprocess delegation, legacy Python menu fallback, and Python desk script execution); unify `web.rs` and `native.rs` on canonical lock-safe `.git/llm_harness/sessions.json` (`shared_state::with_state_lock`), support native `@HANDSHAKE`, `@NOTE_EDIT`, `@NOTE_LIST`, and `@CONTRACTS` in `llm_harness`, pipe Web UI `Copy @HANDSHAKE` and desk `@SCRIPT` approvals through `llm_harness`, add one-click `POST /api/hooks/switch-rust` in Settings, add inline Session Tree Team Proposal / Team Review preview nodes (`team.json`, `reusable_sessions`, `/api/team/save|approve|reject`), and share live `.git/llm_harness` + `~/.llm_harness` stores, Rust view-model layout/contract matching, and Modern-CLI session/contract/note/settings controls end-to-end.

- fix(engine): the Rust engine's tokens.json merge (git's merge driver) keeps account, machine, last_tok, last_chars and last_session and writes harness.py's layout; it had dropped those fields.

- feat(engine): 'llm_harness_engine --install-step refusal|changes|merge-tokens|setup-extras|ensure-git' does what run.cmd and run.sh load harness.py for, so an install can run on the engine alone.

- feat(engine): with the Rust engine switched on, the launcher sends runs with arguments (the desk, the menu, hooks, --trust and the other terminal commands) to it as well; LLM_HARNESS_ENGINE_ARGS=0 keeps them on harness.py while that copy is still installed.

- fix(header): a git worktree writes the main checkout's name into line-1 headers, not its own folder name, so branches from different worktrees no longer conflict on line 1 of shared files.

- feat(trust): a trusted chat runs '@GIT_MERGE <branch>' itself when the branch merges with no conflict (the merged commits show in the next --trust review); a conflicting merge still waits for the user.

- fix(context): a sub-case that opens on signals (coordination-advisor) is reachable in --context-export, which reported the shipped rules as broken.

- fix(scope): a full tree path such as '/llm_harness > /tests' now picks the nearest of several nodes with the same name, instead of calling it ambiguous and asking for the very path given.

- fix(messages): an auto-shell chat can answer any session that messaged it ('@MESSAGE <sender> | re M-### ...'), so a chat off its session tree is no longer left waiting on a reply the harness refused to send.

- fix(build): rust\build.cmd's Docker build uses a build folder per checkout, so a placeholder engine built from another checkout is never installed, and tools\engine_install.cmd switches to Rust only after the installed engine passes tools\engine_smoke.cmd.

- feat(launcher): 'python harness.py --engine rust' runs scripts on the Rust engine (bin/llm_harness_engine, built by rust\build.cmd --engine-only and put in by tools\engine_install.cmd), '--engine python' switches back; runs with arguments (desk, menu, hooks) stay on harness.py for now.

- fix(engine): on Windows the engine builds (ask_key's console drain), compares the install with harness_core.py rather than the launcher, and stamps desk code as harness.py does, so its desk requests are no longer refused as from an older harness.

- fix(engine): every save of the session registry in the Rust engine now runs the save hook, so a delivery contract closes when the session that opened its work ends and the session tree page stays current. Before, most of the engine saved past the hook.

- fix(repo): .gitattributes keeps shell scripts LF on Windows checkouts, so run.sh and tools/*.sh run in Linux and Git Bash.

- fix(engine): @PART 1/2 in the Rust engine holds the standing rules back for the last part, as harness.py does, instead of printing them with every part.

- fix(engine): the Rust engine keeps one record of the running script, so [REVISIT], [STALE READ] and the whole-read and verdict hints fire again on repeated reads.

- fix(engine): @L1_REFRESH in the Rust engine prints the chat's reason and certainty in its COMPACTION DETECTED line, as harness.py does, instead of 'no reason/certainty specified'.

- fix(engine): the Rust engine reads the compactor knowledge from the harness's own folder, so a claude.ai chat gets proof mode as with harness.py instead of anchor mode.

- fix(engine): the Rust engine's CI wait asks GitHub's API through curl when gh is missing, instead of stopping with an unported request; the sign-in goes to curl on stdin, never on its command line.

- fix(engine): a trusted chat's '@DESK --recommend' is saved before its commit queues the --trust review, so the review opens in the desk tab with the recommendation already under its keys instead of filling it in later.

- fix(engine): the Rust engine keeps the replay guard for manual chat only: in auto-shell a script sent again runs again, instead of answering with the saved output of the first run.

- fix(engine): a script with no @SESSION line no longer registers a session named None in the Rust engine, which made the next chat's @GIT_PULL, @GIT_MERGE and branch work refuse with 'other chats are active (None)'.

- feat(engine): the four ported ranges of harness.py build as one Rust engine: every range's stand-ins are re-exports of the owning range's real function (thin adapters where a range was written against Python's shapes), one copy each of the case index and the tokens merge, and the output tee (r1 OutputTee) is wired to the shared print layer, so a run's output is copied, held and paged as in Python; all 143 engine unit tests pass.

- fix(engine): the session tree page is built with LF line ends on a Windows checkout too, as Python's template is; a development build of the Rust engine finds workflow_commands.txt and the knowledge library in the repository root, so it prints the standing rules.

- fix(install): the install a keep in `--trust review` runs is judged by the installed files, not the installer's exit code, so a keep that leaves the old harness in place says NOT INSTALLED and names the console command instead of INSTALLED; the install rule and the INSTALL STALE footer name `@DESK --run` for trusted and auto-shell chats, whose `@RUN` runs in the sandbox where `cmd.exe` is not.

- fix(messages): `@UNSEND` of a message its reader already read ends the sender's own wait on it at once, so the chat is no longer held until BREAK; in a manual chat the terminal asks the user right there whether to take the message back too, instead of printing a command to type.

- fix(tree): when a name has several nodes in the tree, `@TREE sync` matches the one with a written description, so `| prune` removes the bare line-range copies instead of the description, also for a `# Stage` line whose name holds parentheses.

- fix(tree): `@TREE sync` no longer grows a branch on every run: same-named nested helpers (emit, walk, load) each match their own existing node, preferring the one under the same parent, and a `# Stage` comment node with parentheses in its name matches again.

- fix(git): a `@GIT_COMMIT` of code verified in earlier scripts, placed after this script's changelog or doc edit, runs after it instead of being refused as "placed after code edits ()".

- test: suites that write `@RUN python ...` get a `python` link where only `python3` exists, and the rule-tag suite checks the `[L1-Compaction]` rule that replaced the old clause.

- fix(run): on Windows, a `@RUN` with an inline `python -c` / `node -e` program holding an escaped double quote is refused before PowerShell cuts it, and names the file route; [L1-Script] says a program longer than a few lines goes in a project file run by `@RUN`, never an inline `-c` body.

- fix(script): the refusals that offer `@REDO`, and the [L1-Script] rule, name all three correction markers including `=== [END TEXT] ===`; a guessed bracketed closer such as `=== [END REDO] ===` is taken, while a hunk's own bare markers inside the quoted text stay text.

- fix(rules): conditions the harness decides itself are no longer handed to the AI as words to report: the coordination cases stop naming footer states their signals already open them on (a brake now opens coordination through a new `braked` signal), a case opened only by signals is listed nowhere, and the paste-mode and Docker-restart advice moved from expandable rules into the paste screen and the sandbox failure message.

- fix(rules): the campaign and verdict rule and the plan playbook name an in-place sweep across many files (localization, theming, an auth migration, a type or lint sweep) beside ports, so such work is tracked with verdicts too.

- fix(run): a `@RUN` or `@RUN_BLOCK` that writes source files itself (a redirect, an inline `open(..., 'w')` or `write_text`, `Set-Content`, `Out-File`, `sed -i`, `tee`) is refused and names `@FILE`/`@NEW_FILE`, its own `@WORKSPACE` or a normal `@ATTACH` instead; temp-folder output still runs.

- fix(attach): registering a folder says what its mode allows, and `@HELP ATTACH` no longer calls every attached folder read-only: a normal one takes `@FILE <name>::/path` and `@NEW_FILE <name>::/path` edits after `@SCOPE`.

- feat(script): `<<U+...>>` codes left undecoded and bytes that are not UTF-8 are named at the top of the run.

- fix(edit): an `@FILE` hunk followed by `@RENAME` of the same file in one script kept the original bytes and dropped the edit whenever the rename did not rewrite the line-1 header (Markdown, for one), and a file made by `@NEW_FILE` and renamed in the same script was not written; both now land.

- fix(run): git's network calls (the footer's automatic fetch, pull, push) stop at their time limit together with the helpers git started; on Windows the old call killed git and then waited forever on pipes its credential helper kept open, a likely cause of a terminal run that stood still after its footer's CAMPAIGN line. A terminal run still going after 60 seconds (`LLM_HARNESS_HANG_NOTE`, 0 off) now says once where it waits.

- fix(verdicts): `@CAMPAIGN <name> | <description> | <word> = <meaning>; ...` keeps the description out of the legend, and a campaign saved the old way reads its first word correctly, so its verdicts are no longer refused as outside the legend.

- feat(run): a sandbox `@RUN` that fails because the Cargo cache lacks the project's crates says to send `@RUN cargo fetch` alone first.

- fix(rust): the native runner hands sessions between machines like harness.py: `@SPLIT` and `@UNCLAIM` write `.llm_harness/sessions/<name>.json`, the first `@SESSION` naming an unclaimed one takes it over (MOVED MACHINE, the files left uncommitted there, the commits since), `@SESSIONS` lists sessions known only from another machine, and `@SESSION_END` removes the file; until now it wrote and read none, so a session handed off under Rust never reached the other machine.

- fix(git): on a trust checkpoint, which has no upstream of its own, the footer's UPSTREAM line and `@GIT_STATUS` compare it with its base branch's upstream (such as origin/main) and say that `@GIT_PULL` fast-forwards an empty checkpoint and its base together; a folder left on another chat's empty checkpoint sat 62 commits behind with nothing said. `run.cmd` passes its source folder as `"...\."` so the Rust-binary freshness check no longer fails with IndexError on every install.

- **Rust migration (Web UI server hardening, live `ui.html` SPA & API routes)**: added a standalone Rust-owned dual-mode SPA (`rust/crates/harness-desk/src/ui.html`) wired to `/api/*` and Phase 1 `window.homeData` (decoupled from `docs/prototypes/`), updated `--export-ui` to emit `index.html` and `assets/logo.png`, hardened `harness_desk::web` with DNS rebinding `Host`/`Origin` guards, `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`, an `HttpOnly; SameSite=Strict` reload cookie (keeping `/api/*` gated on `X-Harness-Token` / `?token=`), constant-time token matching, strict ID validation, `Content-Length` body limits, socket timeouts, and thread-per-connection serving; enriched `UiState` with `dirty_files`, `contracts`, `messages`, `desk_done`, `trust`, and `notes`; and added `POST /api/desk/approve`, `/api/desk/deny`, `/api/messages/*`, `/api/trust/*`, `/api/notes/*`, and `/api/sessions/*` with unit tests.

- **Rust migration (Antigravity `~/.gemini/config/hooks.json` schema + non-project passthrough)**: aligned `install_host_hooks` / `--switch-rust` with Antigravity's real user-level `~/.gemini/config/hooks.json` (`llm-harness` entry) and Claude Code's `~/.claude/settings.json` (with `.llm_harness-backup` copies), and added `is_terminal_only_project()` passthrough in `--hook-pretool` so non-Terminal-Only repos stay untouched.

- **Rust migration (automatic Rust binary install in `run.cmd` / `run.sh`)**: `run.cmd --install-only` and `run.sh --install-only` (including `--trust review` `p`) now automatically detect when `rust/` sources are newer than `~/.llm_harness/bin/llm_harness[.exe]` and run the cached `rust/build.cmd --no-pause` / `rust/build.sh` rebuild (skipping in ~50ms when unchanged).

- **Rust migration (M7c — native `--desk-watch` & one-click `--switch-rust` in `run.cmd`/`run.sh`/`--menu`)**: added `process_pending_desk_with_io` + `append_desk_done` (waking `@WAIT_MSG inbox` via `desk_done.jsonl`) and one-click `--switch-rust` / `--menu` **`d)`** & **`s)`** options routed directly in `run.cmd` and `run.sh`.

- **Rust migration (M7b — live `@WAIT_MSG inbox` polling)**: added `harness_desk::queue::wait_for_inbox` wired into native `@WAIT_MSG inbox [--timeout N]` so Rust listeners wake immediately on `--trust review` and session desk completions via `inbox_should_wake()`.

- **Rust migration (M7a — native `--trust` / `--trust review` checkpoint engine & `--install-hooks`)**: implemented `harness_desk::trust` (`k`/`c`/`d`/`r <n>` checkpoint review lifecycle) and `harness_desk::hooks::install_host_hooks` (`--install-hooks antigravity|claude-code` zero-Python hook installer) wired into `harness-cli`.

- **Security — Rust `--hook-pretool` strict grammar validation**: replaced the substring `cmd.contains("llm_harness")` check in `harness_desk::hooks::evaluate_pretool` with a fail-closed structural validator (`validate_harness_shell_command`) that only approves complete single-quoted PowerShell `@'...'@ | <harness>` or POSIX `<harness> <<'DELIM'...DELIM` invocations with zero trailing shell operators, pipes, redirections, comments, or unsafe expansions, backed by adversarial smuggling tests.

- **Rust migration (M6e — conflict auto-notify, auto-unblock, pre-edit dirty-file guard & stale-lock auto-clear)**: tracked per-session `dirty_files` attribution and deduplicated `ConflictNotice` waits in `harness-git::scope` + `harness-cli::native`; `@SCOPE` and `@GIT_COMMIT` now block sibling edits on live uncommitted files, safely auto-clear stale attribution when `git status` is clean, auto-queue `[CONFLICT NOTICE]` in the holder's next output, and auto-emit `[UNBLOCKED]` to waiting sessions on commit, release, or handover.

- **Rust migration (Web UI `/assets/*` & embedded `logo.png`)**: added `GET /assets/<name>` static asset serving in `harness-desk::web` (reading `docs/assets/` with an embedded `logo.png` fallback so the header logo renders in any project workspace).

- **Rust migration (fix interactive TTY hang in `delegate_to_python`)**: inherited `Stdio::inherit()` instead of blocking on `stdin().read_to_end()` when delegating interactive `--menu`/`--launch` commands to `harness.py`.

- **Rust migration (native `--menu` interactive CLI + `run.cmd`/`run.sh` Web UI option)**: added `harness-cli::menu` (`--menu`/`--launch`) with a direct `w) Launch Web UI` option alongside native sessions/notes/tree/KB/role/script/update actions and `l)` legacy menu fallback, and wired bare `run.cmd` / `run.sh` (keeping `--install-only` guarded) to open it.

- **Rust migration (`@REDO` + `@TREE sync` target fix)**: persisted `<num>.script` before directive execution in `harness-cli::native` so scripts that fail on a `@HUNK` mismatch can always be replayed with `@REDO`, and normalized empty/`/`/`prune` targets in `@TREE sync`/`check`/`fix` to `/docs/trees/tree_master.txt`.

- **Rust migration (M6d — 3-primitive role/lens kernel, portable policy CLI, and `@GIT_LOG`/`@GIT_DIFF`)**: added `resolve_role_or_lens` and `SessionRegistry::set_role` (enforcing `worker`/`advisor`/`leader` primitives and `ba`/`architect`/`qa`/`pm` lenses with held-scope guards) wired to `--session-role` and `@ROLE`, exposed `--work-mode` and `--portable-sessions` CLI commands, and added native `@GIT_LOG` / `@GIT_DIFF`.

- **Rust migration (M6a–M6c — native hooks, timeout-guarded `@RUN`, `@RULE_GO` persistence, and `--update` self-updater)**: wired `run_shell_capture_with_timeout` (with direct POSIX `kill(-pid)` process-tree termination) into native `@RUN`, persisted `@RULE_GO` cursors in `layered_rs.json`, added `--update` GitHub Release binary self-updater, and completed zero-Python `--hook-pretool` / `--hook-turn` host hooks alongside `@XREF`, `@PLAYBOOK`, `@HELP`, `@REDO`, `@SPLIT`, `@UNCLAIM`, `@SESSION_END`, `@GIT_BRANCH`, and `@GIT_PULL`.

- **Knowledge — `knowledge/ssh.txt`**: added `ssh-windows-quoting-nonlogin-path` covering Windows PowerShell -> `ssh.exe` -> remote non-login `bash -c` quoting corruption and missing `$PATH`/CLI pitfalls (recommending base64 + `bash -l`, stdlib `python3 -c "import sqlite3; ..."`, and SSH key auth).

- **Rules — migration `@CAMPAIGN` / `@VERDICT` trigger**: added an explicit trigger to `[L1-No-Guess]` (`workflow_commands.txt`) and Step 6 of `playbooks/plan-project.txt` directing incremental migrations, rewrites, and Strangler-Fig ports to open/use a `@CAMPAIGN` (`PORTED`, `PARTIAL`, `DEFERRED`) and `@VERDICT` ported/partial symbols in the old code (`/old#sym`) in the same script that ports them so edits to the old code auto-flag `STALE`.

- **Rust migration (M1b — elided hunks, `@TEXT_REPLACE`, `@NEW_FILE from`, `@REDO` parser, `harness-fs::edit`)**: added elided-middle `=== ... ===` hunk matching, `apply_text_replace()`, and Windows retry-with-backoff `write_atomic()` in `harness-core::hunk`; added `@TEXT_REPLACE`, `@NEW_FILE /dst from /src | start | stop`, and `@REDO` parsing in `harness-core::script`; added `harness-fs::edit` (`@DELETE_FILE` recycle bin, `@RENAME`, `@NEW_FILE from`, `@UNDO` snapshots); configured `@CAMPAIGN rust-port` legend (`ported`/`partial`/`deferred`) and attached `@VERDICT`s to ported `harness.py` symbols.

- **Rust migration (M0 complete + `harness-core::session`)**: verified the Cargo workspace (`llm-harness-rust-dev` Docker image: `rust:1-bookworm` + `python3` + `git`), added M0 black-box CLI smoke suite (`tests/rust_cli_smoke_test.py`), cleaned Cargo manifest warnings, and implemented `harness-core::session` (user-owned portable session manifests with two-level `portable_sessions` `on`/`redact`/`off` privacy config and portable `work_mode` `solo`/`collab` default + per-machine override).

- **Sessions — user-owned portable session manifests**: separated portable user-owned session identity (`.llm_harness/sessions/<name>.json`, git-tracked and keyed by user via `@GIT_ACCOUNT` / `git user.email` / `LLM_HARNESS_USER`) from machine-local runtime state (`.git/llm_harness/sessions.json` scope locks, host IDs, `layer_pos`, trust branches); `@UNCLAIM` and `@SPLIT` publish portable unclaimed manifests (recording last machine and dirty file count), `--handshake` / `--new-turn` / footers auto-offer only the current user's unclaimed sessions across machines, claiming from another machine prints `MOVED MACHINE` (plus uncommitted-file warning and handoff commits), and `@SESSION_END` deletes the portable manifest.

- **Auto-shell session ops — desk routing without explicit `@SESSION`**: session operations such as `@UNCLAIM` sent from an auto-shell chat that omits `@SESSION` (relying on `host_session_id()`) now route to the desk tab instead of refusing outright, and `desk_script()` injects `@SESSION <session>` when missing so the desk runs them under the right session.

- **Rust migration (M0/M1a scaffold & log)**: added `docs/plan-rust.md`, `docs/rust-migration-log.md`, `rust/Dockerfile.dev`, and the initial `rust/` Cargo workspace (`harness-core`, `harness-fs`, `harness-cli` with native `--version`, `--help`, `--merge-tokens`, `--parse-check`, and transparent fallback to `harness.py`); updated `[L1-Steward]` to require logging every skipped conversion/nuance during unattended runs.

- **Standing rule & launcher hardening**:
  - Updated `[L1-Git Gate]` in `workflow_commands.txt` so trusted chats hold commits and `--trust review` until the end of the work instead of interrupting mid-task.
  - Hardened `run.cmd` and `run.sh` to refuse installing while `.git/MERGE_HEAD` exists (an unfinished merge), aligned `tests/install_guard_test.py` with the gone-checkpoint behavior, and added a conflict-marker regression test (column-0 vs string-literal) in `tests/git_merge_check_test.py`.

- **Launcher & update guard — guard against pulling non-default branches**: `update_guard_cli()` (run by `run.cmd` and `run.sh` before checking `@{u}` and pulling) now detects when the harness checkout was left on a non-default branch: an empty/merged leftover branch is automatically switched back to the default branch (`main`/`origin/HEAD`), a branch with unmerged commits asks before switching, and a branch with dirty changes skips the update instead of pulling the wrong branch; both launchers now print the active branch name before `git pull --ff-only`.

- **Layered rules — built-in `case/*` rules replace `[L1-Cases]`**: migrated `workflow_commands.txt`'s `## Cases` (`advisor`, `knowledge`, `handover`, `coordination`, `plan`, `done` and their sub-cases) onto the built-in `case` layered skill (`layer_core_case_skill()`) inside `[L1-Layered]`, grouped under canonical aspects (`task-stage`, `ui-design`), so chats open, advance into sub-cases, receive named command syntax, and fold cases back with `@RULE_GO` instead of the legacy `[L1-Cases]` / `@HELP CASE` path (`@HELP CASE <name>` stays as a backwards-compatible alias).

- **Trees — `@TREE fix` deterministic format repair**: added `@TREE fix /docs/trees/<tree>.txt` (`tree_fix_file()`) to deterministically repair consistent tree format errors (wrong root, tabs/guide-bars/connectors, `[Section]` wrappers, flattened leading-`/` file paths, and `&`-combined file nodes) while preserving every description and child symbol; refuses without guessing if any flattened/combined path is missing on disk.

- **Multi-session safety & noise reduction**:
  - **Vertical tree `# tree-scope:`**: `check_tree()` now reads an optional `# tree-scope: <globs>` header in vertical `docs/trees/tree_*.txt` files so `[UNDOCUMENTED]` only flags files inside that domain's scope.
  - **Session-to-branch pinning (`[BRANCH MISMATCH]`)**: claiming `@SCOPE` records the session's expected branch; `@GIT_COMMIT` and `@GIT_PUSH` now refuse committing/pushing onto another session's `trust/*` checkpoint branch or a diverged branch.
  - **Filtered `SCOPE CHANGES FROM OTHER SESSIONS`**: `announce_scope_changes()` now shows only events intersecting or sharing a parent folder with the current session's `@SCOPE`/`WAITING ON`, collapsing unrelated firehose into a single `(+N unrelated scope change(s)...)` line.
  - **`path:<glob>` note triggers**: `@NOTE_ADD (when: path:<glob>)` is now supported in `layer_signal_known()` / `layer_signal_reason()` so domain-specific standing notes only appear when a session's scope touches those paths.
  - **Plain-prose discussion exception (`[L1-Harness]`)**: exempted pure Q&A / design / post-mortem chat turns (where all action labels are `None`) from emitting the 11-label manifest, an empty script fence, and a checklist.

- **Perf — `kb_entries()` & `write_session_tree()` caching**: cached `kb_entries()` per folder by `scandir` `(name, mtime_ns, size)` signature (eliminating ~140 redundant `knowledge/*.txt` `open()+read()` calls per script run) and cached `session_tree_logo_src()` / skipped repeated bind-mount `logo.png` stat/copy once `session_tree_logo.png` exists, slashing Docker/WSL2 test latency.

- **Trees — native `@TREE sync` branch fill & inline descriptions**: `@TREE sync /<file> [| /docs/trees/<tree>.txt] [| prune]` now gates on canonical tree format (refusing broken-format trees until fixed), auto-inserts newly added files and missing intermediate `/folder` branches, auto-formats classes (`-> Name`), functions/methods (`name()`), and layered `# Stage` comments (normalizing `->`/`()` prefixes in `_tree_norm_key`), and accepts native inline description lines (`file: <desc>`, `<Symbol>: <desc>`, `# Stage ... | <desc>`) right below `@TREE sync` so AIs never have to hand-write tree spaces, connectors, or symbol prefixes.

- **Trees — automatic session tree reporting & post-edit format check**: editing any `docs/trees/*.txt` file now immediately validates canonical tree format (`=== TREE FORMAT WARNING ===`); `TREE SYNC REMINDER` now points symbol changes directly to `@TREE sync /<file>` and records unsynced files/symbols in the session's `tree_pending` state, surfacing a compact `=== TREE SYNC PENDING (this session): ... ===` auto-report at the bottom of every footer until `@TREE sync` or a tree edit resolves it (silent for roles like `qa`/`ba`/`leader` that cannot edit `docs/trees/`).

- **Trees — `@HELP TREE` & `check_tree()` format validation**: added `@TREE` (`/file`, `sync`, `check`, and tree view) to `print_card()` so `@HELP TREE` prints the programmatic tree-sync syntax instead of reporting `no directive named @TREE`, and taught `check_tree()` to flag non-canonical tree roots, leading-`/` file paths flattened outside folder nodes, and `&`-combined multi-file nodes.

- **Desk proxy — `run_command()` return code**: the desk-tab proxy branch of `run_command()` now returns integer `rc` (and sets `RUN_FAILED` / `FAIL_KINDS` on non-zero exit) instead of `rc == 0` (`bool`), which had inverted `== 0` checks in `main()` (`True == 0` is `False`, holding passing post-`@RUN` `@GIT_COMMIT`s as `[COMMIT HELD]`, while `False == 0` is `True`).

- **Roles — `@SCOPE_END` before `@ROLE` in the same script**: when a script contains both `@SCOPE_END` and `@ROLE`, `harness.py` now runs `@SCOPE_END` first so releasing held files and switching to a narrower or zero-file role (such as `ba` or `leader`) succeeds in one script.

- **Run output — collapsed `@RUN_BLOCK` header**: `run_command()` now formats its `=== RUN: ... ===` banner via `_run_banner()` — keeping short single-line `@RUN` commands intact while collapsing multi-line `@RUN_BLOCK` scripts to their first non-empty line (max 80 chars) plus `(+N lines)`, stopping multi-line scripts from echoing their own body back into clipboard/context tokens.

- **Roles — manual-chat in-script `@ROLE` change (`N015`/`N031` parity)**: in manual chat (`not agent_mode()`), sending `@ROLE <new_role>` on a session that already picked a role now prompts interactively at the user's terminal (`ask_console`) and applies the change in-script on `y`/Enter instead of refusing with auto-shell-only `@DESK --session-role`.

- **Inbox listener — eliminate false wakeups & idle token drip**: `record_user_run()` now tags manual terminal scripts with `CURRENT_SESSION`; `wait_inbox()` ignores other sessions' scripts, generic `session=None` scripts, and clean `k`/`c`/`p` `--trust review` keeps (still waking on `--trust <me>`, messages, and discards/failures); `_sig_not_listening()` (`LISTEN`) only fires when another sibling session is actively running or this session has open waits/delegations.

- **Sessions & proxied memory — automatic manual-chat host switch and `MEMORY_FILES` completeness**: claiming an `UNCLAIMED` session from a manual chat or setting a web URL with `@CHAT_LINK` now clears stale auto-shell `host` / `host_session_id` metadata, and `agent_audience()` / `_sig_claude_code()` derive host mode from the current invocation and web-URL state so manual web chats never inherit auto-shell `[L1-Harness]` or Claude Code `[R-output-limit]`; added `.llm_harness/tokens.json`, `git.json`, and `contracts.json` to `MEMORY_FILES` so proxied memory commits succeed cleanly.

- **Desk proxy & `@GIT_COMMIT` physical order**: guarded `desk_proxy_serve_once()` with registered live-PID ownership (so a duplicate desk tab never steals `_proxy_*.req.json`) and a brief 3-attempt retry on transient empty `trust.json` reads; updated `commit_order_warning()` to dispatch `@GIT_COMMIT` by physical line order (`after_edit`) — opening commits before edits never sweep later unverified hunks, post-edit pure doc/tree/CHANGELOG commits with no `@RUN` run cleanly after edits, and post-edit code commits without a preceding `@RUN` are refused with a recovery hint.

- **Layered rules — grouped aspect exits, snapshot multi-match `@RULE_GO`, and cross-skill/core fan-out**: added closed canonical aspects (`user-intent`, `ui-design`, `code-shape`, `failure-pattern`, `task-stage`) that group `>= 2` waiting word exits in `[L1-Layered]`, start-of-script snapshot resolution for multi-match `@RULE_GO <aspect> 1, 2 | <why>`, single-hop `also` fan-out across same-skill (`<rule>#<layer>`), approved external skills (`<skill>/<rule>#<layer>`), and built-in core cases (`core/<case>#open`) with two-tier `--context-import` validation, `for`/`requires` role and state preconditions, and non-clobbering cursor preservation.

- **Roles — watch-only advisor, per-domain coexistence, narrowed doc scopes, `[L1-Compaction]` rescue, and tree-sync exemption**: decoupled watch-only `advisor` (`pm`, `qa`, `leader+advisor`) from exclusive contract-owning `advisor_scope` locks so `pm`/`qa` read code and watch `@CONTRACT`s without locking territory or downgrading default `[worker, advisor]` sessions; allowed `ba` (behavioral contracts, `only docs/prototypes/, docs/specs/`) and `architect` (structural contracts, `only docs/trees/, docs/plan.md`) to coexist on overlapping territories; promoted `qa` to an `L1 Lens` (`only tests/, docs/debug/; watch`) with an adversarial testing rule and `TREE SYNC REMINDER` exemption; extracted `[L1-Compaction]` out of `[L1-Script]` so `leader`/`pm` keep compaction recovery while `advisor`/`pm` shed `[L1-Debug]`/`[L1-Git Gate]`; updated `[advisor]`, `[advisor-start]`, and `[coordination-advisor]` cases in `workflow_commands.txt`.

- feat(roles): 3-primitive role-set (`worker`, `advisor`, `leader`) and 2-scope (`worker_scope`, `advisor_scope`) kernel: default sessions hold `[worker, advisor]` on the project (auto-aligning to pure `[worker]` when an explicit advisor covers their territory), pure `advisor` is read-only (zero file writes), pure `leader` has zero file reads/writes (`leader+advisor` / `pm` adds read-only inspection), `ba`/`architect`/`qa` expand to `advisor+worker` with narrowed `worker_scope` (`docs/` or `tests/, docs/`), and `THIS SESSION` + `[L1-Role]` print the active role set so existing sessions align on their next run

## 3.21 (2026-12-16)

- docs(readme): update README.md for 3.21 (Antigravity outside-sandbox desk launch and trusted Docker/@GIT_COMMIT proxy, foreign-dirty edit refusal and multi-commit preflight, @SCOPE_END after deferred commits, live --trust review reload, cold self-audit default in review Step 7, and @PING ended-worker status)
- fix(playbooks): Step 7 of playbooks/review.txt now defaults to a cold self-audit in the same chat and never emits an unasked manual @SPLIT review during wrap-up (automated | run <host> swarm reviews and user-requested reviews keep the blind-brief rule)
- fix(scopes,git): run @SCOPE_END and @SESSION_END after deferred @GIT_COMMIT blocks (moved after edits or placed after @RUN) so an edit + commit + release script no longer triggers [RELEASE REFUSED] before its own commit runs
- fix(git,scopes): preflight foreign-session uncommitted edits across all @GIT_COMMIT blocks before the first commit runs, and refuse same-checkout edits to files with another active session's uncommitted changes (steering parallel work to @GIT_WORKTREE)
- fix(swarm): a leader's @PING now reports a worker whose loop process has exited as ended instead of telling the leader to keep waiting
- fix(antigravity,tests): return pass/fail from the desk-tab sandbox proxy so trailing @GIT_COMMIT sees passed runs, and default attach_edit_normal_test / sandbox_worktree_git_test to the repo's harness.py in sandboxes without ~/.llm_harness
- fix(rules): @RULES now reports harness-expanded advisory rules (such as R-output-limit in Claude Code) as "expanded by the harness" instead of "not expanded"
- fix(desk): a waiting --trust review reloads automatically whenever new commits land on the checkpoint branch, and @DESK preserves Windows backslashes in command arguments
- feat(antigravity,desk): trusted Antigravity chats proxy Docker sandbox @RUN and checkpoint-branch @GIT_COMMIT / [MEMORY] commits through their live outside-sandbox desk tab, so Antigravity keeps its Windows sandbox on while still getting Docker sandboxes and git commits
- fix(trust): --trust review keep and discard now auto-commit dirty .llm_harness/ project memory before switching back to the base branch, so notes edited by a sandboxed Antigravity chat do not block checkout
- fix(antigravity,desk): trust a fresh (<20s) desk heartbeat inside Antigravity's sandbox where tasklist cannot see host PIDs, and default Antigravity --trust to --no-sandbox so Docker Desktop is not launched from inside the sandbox
- fix(inbox): @WAIT_MSG inbox now wakes on user terminal runs (--trust, --trust review, user scripts) and user terminal messages, not only desk .done.json runs
- fix(handoff): claiming an unclaimed session skips pre-claim desk runs already seen by the prior chat, SINCE THE HANDOFF prints commit subjects inline, and the turn-1 hook lists unclaimed sessions
- fix(antigravity): deny Antigravity's internal update_steps checklist and redirect to-do lists to Terminal-Only (@NOTE_ADD own | Todo:) so work stays transferable across chats
- fix(antigravity,desk): open the desk tab from the outside-sandbox PreInvocation hook (--new-turn) instead of spawning a sandbox-trapped console window that dies on script exit
- fix(antigravity): the prompt hook adds the project's .git/llm_harness state folder to the app's sandbox Allow rules, so a git project's first harness call is no longer refused
- fix(lock): a state lock the system refuses to open is reported at once as a permission problem, not after 30s as 'another harness run holds it'

- fix(install): a change to the Codex or Antigravity adapter now counts as something to install; setup said 'up to date' and skipped it

- fix(antigravity): setup also puts the harness folder's sandbox Allow rule in the app's shared permissions (~/.gemini/config/config.json), so a new Antigravity app chat no longer fails its first harness call with Errno 13

- fix(footer): the INSTALL STALE line named '.\run.cmd' in a plain string, so '\r' printed as a carriage return and chats copied '.un.cmd'; it now says 'run.cmd'
- fix(scope): a released scope of the same chat also lapses in a script the desk runs, where no host id is set

- fix(trust): --trust review clears a checkpoint whose branch git no longer has, instead of refusing every keep
- fix(git): a @GIT_PUSH after a @GIT_COMMIT that waits for the runs now pushes after that commit, not before it
- fix(scope): a scope released with @UNCLAIM by the same chat lapses at once when that chat goes on under another session

- fix(install): a trust checkpoint whose branch git no longer has stops blocking every install as 'git could not say what it holds'; files changed since are still reviewed
- fix(run): on Windows a command run through Git Bash keeps the backslashes of its paths (.\run.cmd ran as .run.cmd)

- fix(desk): y was refused as 'not the one in front' while the user typed into the tab, since the desk kept a window handle it had looked up once; a window in front whose title names the tab's chat now counts as its own

- fix(footer): the OWNER line asks for a 'Harness friction' section only at the end of a finished task, only for frictions the harness should change, and never in short replies or status updates

- fix(messages): a second '@WAIT_MSG inbox' for a chat that already has one running ends at once, so the chat is no longer woken twice for the same event

- feat(messages): when a chat's background '@WAIT_MSG inbox' ends, its next harness run says why in a WOKE footer line (a message, a met wait, a desk run, or the time ran out), since the host only says the command completed and its hooks keep the chat from reading the background output

- fix(desk): a desk run whose process died after it began (killed, crashed, the computer restarted) no longer shows as waiting for y, where a second y could run a half-done script twice; the chat hears it ran with exit "interrupted", with what it printed

- feat(desk): e in a desk tab stops the run going there (its runner and every process under it); the chat hears it ran with exit "stopped", with the output so far, and the script is not offered again for a second y

- fix(replay): a host chat's read-only script (a status check, a probe) runs fresh every time; it got the saved output of its first run, so the chat read an old git status as the current one

- feat(sessions): the session tree shows a session whose script waits for the user's y as waiting, with "waits for your y in the desk tab: chat <name>" on its card and in its panel, and redraws when a desk script is queued or answered

- feat(sessions): the session tree page follows the settled prototype: the Terminal Only logo at the top left (copied beside the installed page), the root is the white goal card alone, the tab reads "<project> - Session tree", and a session idle past a day is dimmed with a stale chip and a Stale filter under Has; @SESSIONS tree run by the user opens the installed page (a chat's run prints the link)

- feat(messages): the background inbox wait also ends when the user runs one of this chat's scripts at the desk, so pressing y wakes the chat and it reads the result

- fix(messages): the background inbox wait no longer ends with no message when a read of sessions.json fails while another chat replaces it; a session counts as ended only when a registry that loaded lacks it on two checks in a row

- fix(desk): an answer key the desk does not take (too soon after the script or the window came up, right after another key, window not in front, or a run still going) now says why on screen with its numbers, and the line goes to the key log; it was dropped in silence, so y pressed for 15 seconds did nothing and said nothing

- feat(messages): a background '@WAIT_MSG inbox' also ends, and so wakes its chat, when one of the session's own message waits is met by its own condition (an ack or done receipt, which sends no message, or a reply), not only when a new message comes; with no inbox wait running, the chat sees it at its next run, as before

- fix(messages): a @MESSAGE in an auto-shell chat's script that the user runs in the desk only expects its reply, as when the chat runs it; it set a wait with no time limit that held the desk tab until the user ended the process, and a message taken back with @UNSEND now also ends a wait already running on it

- fix(lock): the harness's state, trust and peer-bus locks are the system's lock (msvcrt.locking on Windows, flock elsewhere) on a lock file that stays; the old lock file was deleted after each use and one older than 120 seconds was taken as left behind, so a run paused that long could lose its lock while still writing; a holder that dies now frees the lock at once, waits or holds of 0.25s or more are logged to lock_times.log in the harness home, and the session tree page is written after the lock is released, not while other runs wait
- fix(messages): an auto-shell chat's script that runs in the desk no longer locks on the reply it only expects (a soft wait), which refused its edits

- feat(sessions): the session tree page is the design settled with the owner (contract C001): white, top-down, each session with a status dot (running, waiting, idle), one chip per role, its current aim and age, a docked details panel (aim, brief, files, contracts, chat) and a filter bar where each tool has an Exclude box; it is live without a reload, reading session_tree_data.js beside it every 2 seconds and keeping its scroll, filters and open panel; '@SESSIONS tree' prints the goal line and one line per session (status, roles, age, file count, aim) and '@SESSIONS tree <name>' one session in full
- fix(sessions): a file a session handed on with @DELEGATE after it had been handed it leaves that session's inherited work, so it shows in one place only

- fix(desk): a console run (ssh, sudo) shows a yellow PASSWORD? bar and puts the tab and its taskbar button in Windows Terminal's yellow state until it ends, so a password prompt is not missed after y; an ssh login the server closed ('Connection closed by', as when the password came too late) now gets the instant retry

- fix(desk): y (or n) pressed again counts as the same answer, not as typing: the owner's repeated presses were each refused as coming within 0.8s of the one before

- fix(desk): the '@WORKSPACE' line the desk adds goes second only after an @SCRIPT or @SESSION header, else first; a script that began with @GIT_COMMIT got it inside its path list, and the commit was dropped

- fix(messages): in auto-shell a message's automatic wait holds nothing up: the run does not wait, later scripts are not locked (they waited up to 600s each and asked a console no one saw for BREAK), the recipient still sees the reply is owed, and the sender's next run shows the answer; a running '@WAIT_MSG inbox' beats, so a sender is told when the recipient cannot be woken, and a LISTEN line tells a chat with no inbox wait to start one in the background, whose end on a message wakes it; a wait the chat chose with @WAIT_MSG still waits, then holds changes back at once with the ways out named

- fix(desk): the tab reads an escape sequence whole (to its final byte, or to the end of an OSC or DCS reply) and drops one it does not know, where it cut one at 6 characters and let the rest through as keys (a terminal mode report ends in $y); any console input, even one that is no key, now counts as typing before an answer; every input the tab reads goes to desk_keys.log in the harness home, and an approval record lists the input before its key and the windows in front, to find the y the owner did not press

- fix(desk): on Windows the tab takes y, n or a review key only while its window has been in front for 1.5s, and the approval record says for how long; a y the owner did not press approved a script while they saw no tab (source not yet found)

- feat(desk): a run approved in the tab is reported with how its key came ('the key came 6.5s after the script showed, 2.5s after the key before it'), so an approval the user does not remember can be checked

- fix(desk): a y, n or review key counts as an answer only when pressed on its own: one that comes within 0.8s of another typed key is taken as text meant for another window (the tab rises and takes the focus) and ignored, however long the script has shown; a script ran 'approved with y' while the owner saw nothing to confirm

- fix(messages): @WAIT_MSG inbox with no number waits until a message comes or the session ends (at most a day), instead of ten minutes, so a chat waiting in the background is woken only by a message

- feat(owner): on a machine whose harness is installed from a Terminal-Only checkout, every auto-shell chat, in any project, is told once per rules window to offer trust in its first reply and to end its report with its harness friction and whether the harness should change; the NOT TRUSTED line says edits go to the desk tab (or that a hand-off carries @WORKSPACE); a script pasted outside every project runs in the one listed project that knows its session; the hook's refusal of a host tool carries the read syntax

- feat(messages): in auto-shell @MESSAGE travels the session tree (a split session and the session that split it off, an advisor and the sessions whose files it advises), on the same protocol and receipts; '@WAIT_MSG inbox [| <sec>]' ends as soon as a message to the session is waiting, so a chat that starts it in the background is woken, and that run's footer delivers it

- feat(roles): any session splits off workers, but in a chat acting alone only a leader gives a new session another role, and a chat's own '@ROLE leader' is refused with the user's '--session-role' command; a run the user started (their terminal, or y in the desk tab) may give any role

- fix(git): the harness finds gh through PATHEXT on Windows, so a gh.cmd or gh.bat on PATH is used instead of taken for no gh

- fix(agent): in auto-shell a script with @SIDE is refused with the hint that it is not needed, also where a desk exists, instead of going to the user's desk tab for a y that changes nothing

- feat(notes): a chat's own 'Todo:' note that does not say when it is done gets a [TODO NO EXIT] line naming the 'Done when: <condition>' edit to send and the @NOTE_REMOVE for once it holds, so a to-do no longer outlives its work unnoticed

- fix(roles): a delivery contract is dropped for good when the session that opened its work leaves the registry (any way: end, merge, takeover), so a new session given the same name later does not bring it back

- fix(run): a @RUN's child no longer inherits the variables that describe only the harness run that started it (the desk's colour, the chat it ran for, its label, a review's key), so a test suite run from the desk tab behaves as at a plain terminal instead of failing on coloured output

- fix(roles): the user's '--session-role <session> <name>' takes a lens name (ba, architect, pm) and gives its role, as @ROLE and @SPLIT already did; @BORROW checks the borrower's role limits before asking the user, so a leader (no files), an advisor (docs/ only) or a qa (tests/, docs/) cannot borrow work outside them

- feat(roles): an advisor sets contracts in its territory, '@CONTRACT [standing] <globs> | <text>', that bind every session holding files under those globs without the user's y (owner, 2026-12-15), shown in its CONTRACTS footer line as set by that advisor and outranked by the user's notes; a pin outside the territory is refused (tests/<p> is allowed when src/<p> is inside); a delivery contract closes when the session that opened the work ends, not when the advisor does; a standing one is capped at 800 characters per folder and kept in .llm_harness/contracts.json, which the memory commit carries (an existing project adds '!.llm_harness/contracts.json' after '.llm_harness/*' in its .gitignore); '@CONTRACT_CLOSE <id>', '@CONTRACTS' and the user's '--contract-close <id>'

- feat(roles): an advisor may keep a territory ('@ROLE advisor on <globs>', '@SPLIT <name> as <advisor or lens> on <globs>'), apart from its docs/ write scope; the advisor is now one per territory (territories may not overlap, one with none keeps the whole project), a worker's ADVISOR footer line names the advisor whose territory covers its files, a split session's SPLIT FROM line sends its questions to the session that split it off before the user, and the session tree shows each territory

- fix(adapters): on Windows the Claude Code, Codex and Antigravity hook and the OpenCode plugin refuse a harness call whose command line would pass Windows' 32,767-character cap, saying to split it into scripts sent one after another (the host itself failed such a call with ENAMETOOLONG after the hook allowed it); the per-turn line names the limit, about 30,000 characters

- feat(roles): a role's limits may name the folders it claims ('only tests/, docs/'), enforced the same way for @SCOPE, @DELEGATE and @SPLIT; a qa role claims only tests/ and docs/; ba, architect and pm are lenses (a role worn with a workflow tag) that @ROLE and '@SPLIT <name> as <lens>' resolve to the advisor or the leader; '@SESSIONS tree' draws the sessions as a tree of who split off whom, with role, marks, aim, files and chat address, built by code from the registry, and every save of the registry rewrites session_tree.html beside it

- feat(desk): a chat whose host sends no end-of-turn sign (Codex, OpenCode, Antigravity, or a Claude Code chat before its first Stop) shows the green CHAT WORKING sign while its session ran a script in the last 3 minutes, and "chat quiet" after that, instead of "chat's turn began"

- fix(tests): the suite runner drops the caller's LLM_HARNESS_ variables (a run from the desk tab failed 240 checks on its colour codes) and sets LLM_SUITE_RUN, which keeps every desk tab, watcher window and notification shut even in tests that drop the LLM_HARNESS_ prefix (test chats had opened real desk tabs)

- feat(pipeline-adapter): `harness.py --pipeline-adapter [--chat <id>] [--approve] [--changes ask|run]` drives one turn of a manual chat for a plugin outside this repository: the plugin pipes the chat's latest reply on stdin and gets one JSON line back, `send` with the output to type back, `confirm` for a script that does more than read (file changes, git, sessions, notes, any `@RUN`; run it with `--approve`), or `stop` on a question turn, a reply with no script, or the same script again

- docs(context): the experimental context mode and session surgery are switched off (owner, 2026-12-14); README and docs/context-surgery.md record the idea (static context cached once, changing context moved to the latest message), what an app that owns its requests could do (a never-saved tail, or the reported Messages API turn-scoped system message), and why agent hosts block it (their history only grows; a live chat cannot be edited)

- feat(layers): one authoring check for every layered kind keeps the text a rule shows before anything opens it at most 160 characters; a chat's long flat note and an imported skill rule that break it are refused with the template; a pipe written after a note id in @NOTE_EDIT is dropped

- docs(knowledge): windows-terminal.txt, a full-screen tool loses its top rows after the window was resized while a child program held the console (leave and re-enter the alternate screen)
- docs(readme): the work mode (@WORK_MODE, --work-mode, SHARED PROJECT?) and finding or filtering by verdicts

- refactor(git): one work-mode command with one vocabulary: '--solo on/off' is now '--work-mode solo/collab', the terminal form of the script line @WORK_MODE, and a chat's '@DESK --work-mode' is refused in favour of @WORK_MODE; both write the same per-machine switch

- feat(git): a script line @WORK_MODE solo or collab sets a project's work mode: a script run by hand sets it at once, a chat's own script asks the user in the desk; the block on edits and git changes while no mode is set now covers chats run by hand too

- chore(desk): the window-size logging added to find the redraw fault after console runs is removed, since the owner confirmed the fix

- fix(desk): after a console run the desk leaves its full screen and enters it again, so a window resized during the run gets a full screen of its new size (the header vanished and the bottom stayed empty); waits on the owner's check

- feat(git): a project with no work mode chosen now blocks a chat's edits and git changes (reads, searches and @RUN still work) until the user sends '--solo on' or '--solo off'; LLM_HARNESS_WORK_MODE (solo or collab) stands in for a machine with no choice saved, as the test runner and CI do

- feat(verdicts): '@VERDICTS find <words>' lists every chat's verdicts whose aim, path or note hold the words, each with its tree description, so a feature's verdicts and the code they cover are found in one go
- fix(git): solo mode no longer judges by who committed (one person may use several names and emails; '--solo mine' is gone): SHARED PROJECT? shows when the upstream got commits made elsewhere while this machine held unpushed work, each time new ones arrive, and hides right after

- feat(git): every git project needs solo or collaboration chosen by the user: the run.cmd menu asks when a project opens without one, and a WORK MODE NOT SET line asks the chat to offer '@DESK --solo on' or '@DESK --solo off'; in solo mode SHARED PROJECT? now shows on each run that finds new commits by someone else and hides right after (it was once per author), and '--solo mine <name or email>' makes another identity of the user's never count

- feat(git): solo mode, '--solo on' (menu 7 settings, item 7) per project on this machine: the upstream is checked every 30 minutes instead of every minute; when the upstream has recent commits by someone other than this machine's git identity, a SHARED PROJECT? line asks the chat to offer '@DESK --solo off' once per author, then falls quiet; switching is always the user's

- feat(verdicts): each verdict keeps the session's aim it was given under, and '@VERDICTS clear [<words>]' drops this chat's verdicts (only those whose aim, path or note hold every word, when words are given) once a feature is wrapped up

- fix(trust): a trusted chat's commit needs '@DESK --recommend' in the same script and saves it right after the commit (before, one sent with the commit was saved for the old head and hidden, and one sent later often arrived after the owner answered); the harness's own memory commit no longer hides it; the PowerShell quoting refusal applies only to runs that go through PowerShell, not to Git Bash projects

- chore(desk): after each console run (ssh, sudo) the desk tab logs the window size as Python, the console buffer and Windows Terminal (CSI 18 t) each report it, and again when the size next changes, to find which one stays old after a resize during a password prompt

- fix(desk): a failed ssh or sudo run is offered the instant retry only when it failed like a missed password or a dropped connection (ssh's exit 255, a refused or timed-out connection, a rejected password), not when its remote command failed; on Windows a run with a bash-style \$ inside double quotes is refused before it starts, since PowerShell would expand it on this computer

- fix(trust): a '--trust <session>' approved in the desk trusts the chat that queued it, so after a rewind or a new chat it no longer goes to the earlier chat the session record still named, and you approve once

- fix(desk): a desk tab finds its window by its chat's whole name in the title, so chat msg-visibility no longer takes the window of chat msg-visibility-2 (where its window memory and text size keys would go)

- feat(desk): each desk window remembers its own place and size (by its Windows Terminal window name; the last one saved is the default for a new window), and each chat's tab its own text size, since Terminal zooms per pane; the new l key makes new desk tabs of a project open as split panes of the focused tab instead of tabs of their own, and back

- fix(trust): a keep, discard or rollback answered while the project is on another branch (another chat's checkpoint) now switches it to the checkpoint branch itself when no uncommitted change would come along, instead of only saying "switch back to it first"; on a network drive whose only changes are file modes (sshfs), it stops git tracking modes (core.fileMode false) first

- docs(setup): the Python install advice (README, run.cmd, the Codex python check) now says first not to click python.org's highlighted Download button, which gets "Installer (MSIX)", and to take "Windows installer (64-bit)" (.exe) or the .msi instead

- fix(desk): once you press y on a script that runs at the tab's console, its reverse-yellow WAITS FOR YOU title, kept above the live output, turns into a plain RUNNING line instead of scrolling up still lit

- perf(footer): while the footer prints, the project is walked once for the knowledge lines instead of up to 4 times; on an SSHFS drive inside agy's sandbox the four walks took 15 s (swarm_smoke_w17).

- fix(trust): a chat's `@DESK --recommend` belongs to the commit it was given for: one that arrives after the user already answered the review (its checkpoint has no commit yet) is refused instead of showing under the next review's different work, and a later commit hides an older one.

- perf(swarm): a swarm worker's footer leaves out what only its leader and the user act on (parked branches from another machine, other workers' unmerged branches, the work-tree check) and asks git status once, down from 12-13 git calls to about 5; inside agy's sandbox on an SSHFS drive each git call cost 1-4 s (swarm_smoke_w16).

- feat(swarm): a swarm worker's slow footer also names its slowest git calls, with their time and exit code, in its timing log; inside agy's sandbox 12 footer git calls still took 20-24 s (swarm_smoke_w15).

- perf(footer): while the footer prints, each git read is asked once and the swarm roster's branches are checked with one ref listing; a worker's footer on an SSHFS drive asked git 29 times at about 0.65 s each (swarm_smoke_w14), 14 of them one per worker its leader ever opened. New hand-run probe `tests/probes/git_call_probe.py` counts a run's git calls by phase.

- fix(sessions): `@SESSION_END <name>` naming another session that is not the sender's own worker is refused and ends nothing, and every `@SESSION_END` line in a script is applied; a leader's script closing `swarm_smoke_w12` and `speed_probe` kept only the last line and ended the leader's own session.

- feat(swarm): a swarm worker's footer runs under a profiler, and one that takes over 5 s writes the calls it spent its time in under its line in the worker's timing log; swarm_smoke_w13's footers took 20-55 s inside agy's sandbox and under a second from a console.

- feat(swarm): a swarm worker's harness run (or any run with LLM_HARNESS_TIMING=1) appends one line to `<shared>/swarm/<worker>.timing.log` (or `timing.log` in the harness's home) with Python's start, the time before the run, the run, the footer and what came after; agy reported 45-60 s per worker command while the run's own RUN TIME, which leaves out the footer, said 12-16 s. New hand-run probes `tests/probes/harness_speed_probe.py` (profiles one run) and `tests/probes/sandbox_timing_probe.py` (times Python, git and PowerShell from inside an agent's sandbox).

- fix(swarm): a leader's @PING lists its running workers with what each does now, how many scripts it finished, about how long each took, and how long to wait before calling it stuck; over SSHFS a worker's scripts took about 50 s each and a leader called a working worker stuck after 3 minutes.
- fix(messages): a message nearly the same (85% alike, or equal once case and punctuation are set aside) as one its receiver has not read yet, from the same sender within 30 minutes, is that message and is not queued again; an antigravity worker that sent its slow @MESSAGE again reached its leader twice.

- fix(context): in the experimental context mode a run that outlives the hold time (20 s) writes what it has and then holds the rest again, so its footer is still paged within what is left of the host's limit; before, it streamed the rest, and a 25-second @L1_REFRESH run printed a 38 KB footer of which the chat saw a 2 KB preview. `tests/l1_refresh_size_test.py` checks @L1_REFRESH runs, with and without a spill, stay under 25,000 characters.

- test(context): `tests/context_parity_test.py` runs the same chat in the classic and the experimental context mode and fails when any section, tag, note or knowledge entry the classic chat received never reaches the experimental one (in its runs or through @MORE), so a part of the output that the experimental mode drops shows up without anyone remembering to look for it.
- fix(run): a @RUN output line cut at 400 characters now says how many it lost, and the omitted middle of a long output says how to read it; before, a cut line looked whole.

- fix(swarm): an antigravity worker's `--swarm-run` loop starts hidden through explorer's desktop shell (`desktop_shell_launch`, shared with the desk tabs), outside the leader's Antigravity process tree, and writes its own log, environment and process id; started from the leader's agy command it died with its agy after the first harness script every time (w7 to w10), while the same loop started from a console ran the whole task. The direct start stays as the fallback.

- feat(swarm): an antigravity worker runs as one persistent agy process in stream-json mode (`--input-format stream-json --output-format stream-json`): the leader's prompt is its first turn, a turn that ends before the worker reported to its leader gets another turn, agy ending on its own is resumed on its conversation in a new process (3 times at most), and each command the worker ran and each turn's end are written to its log. `LLM_HARNESS_AGY_STREAM=0` goes back to the `-p` restart loop. A live probe (`tests/probes/agy_stream_probe.py`, agy 1.5.30) ran two turns with an 11-second foreground command, and a resume, on one process.

- fix(context): in the experimental context mode, cut results a chat has not read with @MORE stay saved (a later cut joins them instead of replacing them), and every finished run opens with an UNREAD line until they are read.

- fix(role): a contributor's checkout of the harness stays a contributor on a branch with no upstream (every trust checkpoint branch): their committed harness memory is looked for on any remote branch, not only the upstream, so chats there no longer lose the project's notes and tree hashes to an empty memory folder in the harness home.

- fix(role): `--role contributor|user|auto <folder>` reads the two words right after `--role`, so it also works when sent from a chat as `@DESK --role ...`, where the desk adds options of its own and the command gave only its usage line.

- fix(swarm): the `--swarm-run` loop starts agy on a hidden console of its own, since swarm_smoke_w9 (started outside any job) still vanished with its loop right after a harness script finished in the foreground; if agy ends its console's processes, the loop now survives to log it and continue the worker.

- fix(swarm): on Windows a swarm worker is started outside the job of the command that opened it (`CREATE_BREAKAWAY_FROM_JOB`, falling back to the old start when the job refuses), since swarm_smoke_w7 and w8 vanished with their loop a few seconds after their first script; the worker's log says which way it started.

- fix(swarm): the `--swarm-run` loop also continues an antigravity worker whose run ended silently after a harness script, before it reported to its leader (seen with swarm_smoke_w7, which stopped after its handshake), and every stop of the loop now writes its reason and the host exit code to the worker's log.

- feat(swarm): an antigravity worker runs under the harness's own `--swarm-run` loop. `agy -p` moves each harness command to the background and exits without showing the AI its output, so after such a run the loop resumes the worker's conversation with that script's saved output in the prompt (or asks for the same script again, answered from its saved output), until a run ends normally, the worker is paused or closed, or 60 continues.

- fix(swarm): an antigravity worker's sandbox Allow rules now cover the repository's shared git folder as well as the worktree's own. With only the worktree's, git could not read the shared config and the harness waited 30s for its shared state lock and failed, so the worker never claimed its session.

- fix(desk): a desk run whose output is too long for the prompt hook (Claude Code saves a hook's text over about 10 KB to a file the chat cannot read) shows only its heading there and stays unseen, so the chat's next harness run shows it whole in its footer.

- fix(swarm): the `--log-file` path given to an antigravity worker is absolute (it was relative to the leader's folder while agy ran in the worktree, so agy could not write it), and the conversation id to resume is also looked for in the worker's output log, where agy's log goes when that file cannot be written.

- fix(swarm): an antigravity worker writes agy's own log (`--log-file`, next to its output log). When `agy -p` backgrounds the worker's slow first harness run and exits before the worker claims its session, a message to it resumes the conversation that log names, asking it to send its first script again in the foreground. The worker prompt now asks every host to run harness commands in the foreground and never end a reply while one is running.

- fix(git): in a git worktree where `git rev-parse` fails (an antigravity swarm worker on an SSHFS drive), the harness reads the worktree's `.git` file to find its git folder instead of trying to create `.git/llm_harness` inside a file and dying with WinError 5; it says so with git's error. A git folder path with spaces is no longer split apart.

- feat(messages): `@UNSEND` on a message already read asks the user (in auto-shell, y or n in the desk tab running `--unsend <session> <id>`); on y it is taken back and its reader told to disregard it. An unread one still needs no confirmation.

- feat(messages): `@UNSEND <id> | last | all` takes back a message no one has read and ends the wait on it; it runs before the wait lock, so an auto-shell chat held by a wait (which only BREAK typed at a terminal could end) frees itself.
- fix(context): in the experimental context mode, an output whose footer alone nearly fills the budget (a chat's first run with the full rules; 86 KB seen in a rewound chat) has its results cut to nothing for @MORE and its last standing rules moved to lead the next run, instead of passing the host's limit whole.

- fix(swarm): from an Antigravity trial: a worker that died before claiming its session is reported with its log's last lines, and a message to it is refused before it is queued (its wait latched the leader until BREAK); `@HELP SWARM` gives the leader's path; the trust refusal names `@DESK --trust <session>`.

- feat(menu): menu 7 item 6 steps session surgery off, shadow, on, apart from item 5 (the experimental context mode).

- feat(context): session-surgery shadow also measures ordinary Claude Code auto-shell chats, read-only, at each prompt's hook; `--session-surgery report` counts chats apart from swarm workers; a live chat is never trimmed.

- feat(swarm): the session compactor has its own switch, `--session-surgery off|shadow|on|report`, split from the experimental context mode; shadow, the default, logs at each claude-code worker wake what a cut would save and resumes the original session, so the cut can be judged from normal swarm use without a second model watching.

- feat(context): the new context mechanism is an opt-in experimental mode, off by default: `--experimental-context on|off` (per machine, menu 7 item 5) switches on the held and paged agent-mode output with @MORE, the user's notes on each prompt's first run, and the swarm compactor; with it off the harness behaves as before.

- feat(output): no agent-mode output passes the host's limit any more: results that would are cut at a line with an OUTPUT CUT note, the footer stays whole, and the new @MORE directive pages the rest (never answered as a replay); a second handshake no longer spools the brief twice, and brief parts ride only on a script run's footer, never on a hook command's output.
- fix(notes): the user's notes print on each prompt's first run instead of hiding behind the compact L1 anchor; only standing rules that never change ride on compaction awareness, and the per-turn hook texts (Claude Code, OpenCode, --new-turn) now say what the next run really brings.

- fix(rules): every rule heading in workflow_commands.txt uses the em dash; 24 of them (L1-Script, L1-Routines, the cases, roles and expandable rules) used a plain hyphen, which a live worker noticed in its brief.

- fix(footer): script numbers are shared by every session of a project, so a footer line (NUMBERS SKIPPED) names the numbers other sessions took since this session's last script, and the compaction rule counts a jump as a sign of lost history only without that line; a live worker saw 1311 then 1314 for that reason alone.

- fix(brief): the once-per-chat workflow brief carries only the [L1-Harness] rule of the chat's own mode; a live claude-code worker got the hand-pasted chat's rule, with its fixed 11-part reply, three parts before the agent rule that replaces it.
- fix(swarm): a worker's watcher window waits up to 30 seconds for the worker to reach the roster instead of saying "No worker named ..." when @SPLIT opens it first.

- fix(output): in agent mode each harness output stays under the host's tool-output limit (Claude Code shows only a 2 KB preview past about 30,000 characters, so a new chat's 86-113 KB first output never delivered its rules): the syntax card and the workflow move to a spool and come in parts before later runs' footers; the output is held and written once at the end, and a run still going after 20 seconds spills what it has and streams the rest.
- test(desk): the desk TUI test turns off the 1.5-second answer delay (LLM_HARNESS_DESK_ARM=0), which broke eight of its scripted-key checks.

- feat(experiments): context_edit_probe.py compact runs the harness's own swarm_compact on a real Claude Code session; it passed on the owner's machine: the compacted copy resumed, kept its facts and followed only the newest rules print.

- feat(desk): the chat's recommended review answer also shows in the desk tab's bottom bar ('THE CHAT RECOMMENDS c'), next to the keys.

- feat(swarm): before a claude-code worker is woken, the harness resumes it on a copy of its session with the old standing-rule prints cut (when 20,000+ characters piled up or the cache is cold), keeping the original; the worker's trust follows the copy and its next run prints the rules in full. LLM_HARNESS_NO_COMPACT=1 turns it off.

- feat(trust): a chat can recommend the review's answer with '@DESK --recommend <k|c|p|d> | <why>'; --trust review prints it, and the desk tab shows it under the yellow key guide and marks that key; the recommendation belongs to one checkpoint, so a later one never inherits it.

- fix(git): in a user's clone of the harness, the checkout's tracked .llm_harness/tokens.json no longer blocks @GIT_BRANCH and other branch switches as an uncommitted change; the guard now counts both the clone's memory folder and .llm_harness as the harness's own memory.

- fix(desk): a key typed in the first 1.5s a script shows in the desk tab (the tab rises over what the user was typing) is not taken as y, n or a review answer; the instant retry after a failed run is offered only for programs that ask at the console (ssh, sudo and the like) and never after a harness refusal, so a refused plain command no longer reads as a missed password.

- docs(context-surgery): the strip experiment passed on the owner's machine: rule blocks string-matched out of a copy's old messages, with the current rules only on the newest prompt, left a copy that kept its facts and followed only the current rules; the cache figures show an edit reprocesses the history after it once (8,411 tokens written against 110 for the untouched original), so strips go in batches.

- fix(experiments): the strip experiment counts only blocks left in user messages, names the AI turns that still quote a rule and the bookkeeping entries outside messages that hold prompt copies.

- feat(experiments): context_edit_probe.py strip: rule blocks reprinted on every prompt are string-matched out of a copy's old messages and only the current rules ride on the newest prompt; the copy is checked to keep its facts and follow only the current rules, with cache figures for it and the untouched original.

- docs(context-surgery): both experiments passed on the owner's machine: a resumed copy of a Claude Code session with an exchange cut out knew nothing of it, and a copy with a past prompt rewritten followed the inserted rule and knew only the new word; docs/context-surgery.md records what they teach and the design of a compactor for swarm workers. The probe now takes one history snapshot before any resume.

- feat(experiments): context_edit_probe's cut passed on the owner's machine (the resumed copy knew blue and nothing of apple); a second experiment rewrites the past prompt instead, inserting a different word and a rule, to test putting rules into a chat's history rather than reprinting them.

- feat(experiments): experiments/context_edit_probe.py tests whether a separate process can truly delete part of a Claude Code chat's context: it cuts an exchange out of a copy of the session file and resumes the copy.

- fix(swarm): agy's conformance check takes the sandbox Allow rules for its throwaway projects out of agy's settings.json again, before it starts (clearing ones left earlier) and when it ends; the harness folder's rule and workers' rules stay.

- fix(swarm): agy's sandbox also gets a write_file rule for the git folder of its conformance project and of each agy worker's worktree, where the harness keeps its state and commits write; with only the harness folder allowed, agy refused .git\llm_harness\state.lock.

- fix(desk): a desk tab the user closes while a script waits for their answer opens again within a few seconds, instead of leaving the item unseen until the chat sends it again.
- fix(swarm): before agy's conformance check, setup writes the sandbox Allow rule for the harness folder into the Antigravity CLI's settings.json (making its folder when agy has not yet), since an agy installed after the hooks failed with Errno 13 opening harness.py.

- fix(swarm): swarm host setup checks the system drive's free space before an install (about 2 GB), counts a non-zero installer exit as a failed install even when it left a program behind, and treats a host program that does not answer --version as not installed, offering the install again, instead of running its check on it (the owner's three installs all ran out of disk space, and OpenCode's leftover npm shim was checked as INCONCLUSIVE)

- fix(swarm): the swarm hosts' commands follow their makers' docs (relayed 2026-12-12): Codex and agy install with their own Windows installers and agy is signed in by starting it; OpenCode installs as @opencode/cli (V2, not the V1 opencode-ai); Codex workers run with -c sandbox_mode=workspace-write and approval_policy=never, since exec starts read-only, and OpenCode workers with --auto; agy's resume gives -p the prompt (agy -p <prompt> --conversation <id>); host programs are also found in agy's, Codex's and npm's own folders before a new terminal has them on PATH; MultiEdit, which newer Claude Code no longer has, is gone from the denied tools.

- feat(setup): every update at the terminal (run.cmd, run.sh, the menu's u) shows each swarm host's verdict and offers the ones not ready, instead of asking once ever; a declined list is not offered again until it changes. The menu's new o switches between the full and minimal install after installing and runs the optional tools again. Setup asks only with both input and output at a console, so an install whose output is captured (a keep's install in the desk tab) no longer uses up its questions unseen.

- feat(swarm): every swarm host is made ready in one pass: setup (run.cmd, run.sh) offers it once, and the user's --swarm-hosts [<host> ...] [--recheck] runs it any time. For each host it installs a missing program when asked (Claude Code's own installer; codex and opencode by npm; agy is named as Antigravity's and not installed), runs the conformance check, and on NOT SIGNED IN opens the program's sign-in in place and checks again; a host that passed is skipped. The leader's refusal for an unchecked host now hands '@DESK --swarm-hosts <host>'. The leader role's text says a worker whose run ended wakes on its @MESSAGE, resumed in its own host session with its state kept. The install and sign-in commands are recalled, not yet run on this machine.

- docs(readme): roles (worker, advisor, leader, @ROLE, --session-role), how far the AI goes on its own (the default pace and --step), what a first swarm needs (trust kept with c or p, @ROLE leader, a signed-in host that passed --conformance), and the rule engine's new parts (standing rules' layer positions, cases opening on signals, footer rules including the knowledge lines)

- feat(roles): no 'guide' is left: the footer lines are ADVISOR and YOU ARE THE PROJECT'S ADVISOR, the signals is-advisor and has-advisor, the case coordination-advisor, and @GUIDE and @ADVISOR are gone (@ROLE advisor; a session record stored as guide still reads as advisor). Only a session with the leader role opens swarm workers. The leader holds no files: its @SCOPE claims nothing, picking leader while holding files is refused, no work can be @DELEGATEd to it, and its rules print leaves out [L1-Debug], [L1-Script] and [L1-Git Gate], since a role's 'without <rules>' limit now drops standing rules for that role. guide_test became advisor_test.

- feat(roles): @ROLE replaces @GUIDE and @ADVISOR (kept as old spellings of @ROLE advisor). workflow_commands.txt defines the roles in a new Roles section: worker (the default, a session with no role), advisor (one per project, docs/ only, the limits the harness enforces) and leader (runs the swarm). A chat picks its role once, in auto-shell too; the rules print then carries that role's definition as [L1-Role] for good and never another role's, and a session with none is told it is a worker and which roles it may pick. Changing a picked role is the user's --session-role <session> <role> (a chat's change is refused with that command to send). '@SPLIT <name> as <role>' gives a new session its role, and a standing rule may name a role as its condition. A stored 'guide' reads as advisor.

- refactor(rules): compact L1's tracking of the rules printed in full is each rule's layer position ('core/<tag>': its layer, brief or full, its hash, and the anchor of the rules window it was printed in), kept with the skills' and notes' positions instead of the separate l1_shown_full list; a position under an earlier anchor no longer counts, so a new window needs no reset; --rules lists them; context_inspector_test expects a note's rest via @RULE_GO, as notes are layered rules

- refactor(signals): the footer's knowledge lines, [KNOWLEDGE] and [KNOWLEDGE NEW], are footer rules on two new signals in a knowledge group of the signal table (knowledge-unseen, knowledge-new), with the same text, now indented as list lines; footer_rules_test checks that every wording takes its reason

- feat(cases): the guide clause is its own sub-case, coordination-guide, opened on is-guide and has-guide, so a worker in a guided project gets those two lines instead of the whole coordination case, which now opens only on a clash, a deadlock or handed-over work

- feat(rules): going on is the default: a new [L1-Pace] rule tells the AI, once the request is done, to go on in the same turn through the backlog, its own Todo notes and the follow-ups it found, one committed slice each, and to stop only for a decision only the user can make, a blocker, or when nothing with one sensible answer is left (a chat handed one task by another chat goes on only within that task); [L1-Scope] no longer says "Current request ONLY"; step mode, the alternative, is the user's switch per project on this machine (--step on, or menu 7 settings) and swaps in a rule that stops after each request

- feat(cases): the harness opens a case by itself: a case line may name signals of the signal table ('(top; opens on: deadlock, work-inherited, ...)'), and while one holds the footer prints '[CASE OPENED] ... since <reason>' and the case, once per rules window, as @HELP CASE would; coordination opens on an unsettled clash, a deadlock, inherited or delegated work and a guide, coordination-borrow on lent or borrowed work

- test: msg_receipts_test no longer hangs: its messages say '| wait none', since a message waits for a reply by default and the test drives its waits with @WAIT_MSG; its chat flow drops the host chat's markers too; milestone_test and borrow_test take a relative harness path; the backlog drops three finished items and the layered-engine audit keeps only what is left

- refactor(signals): UPSTREAM, PARKED, UNPUSHED, CAMPAIGN, CODEX HOOKS NOT RUNNING and UNSETTLED CLASH are footer rules on new signals (upstream-ahead, parked-work, unpushed-old, campaign-running, codex-hooks-off, clash-unsettled), printing as before, with each costly git lookup done once per rule (foot_memo); the print scan counts any conditional === line, also one after a guarded return, as a footer line, and the ratchet now allows none; advice printed with a refusal or a result stays beside it

- refactor(signals): GOAL, GIT ACCOUNT, LINK (needs review / needs change) and STILL WAITING are footer rules too, on the new signals goal-set, goal-missing, link-due (a new project group) and git-account, printing as before; no hand-written conditional footer state line is left (the scan exempts, with reasons, directive outputs, one-time events and the notes engine)

- refactor(signals): the signal table is grouped (run, debug, sessions, git, install, chat, trust), each group one block under a header, every check named _sig_<signal> and every footer line's wording a _foot_ function under @footer_rule("<TAG>"), so a footer tag or a signal name greps to its code; the new signals got names that say what they mean; tests/signal_map.py prints the whole map, with file lines, from the code

- refactor(signals): the session list's footer lines (THIS SESSION, WAITING_MSG, WAITING ON, WAITING ON YOU, DEADLOCK, INHERITED, DELEGATED, the guide lines, LENT, BORROWING, MILESTONES, OTHER SESSIONS) are footer rules on new per-session signals (has-session, waits-for-message, waits-on-files, reply-owed, deadlock, work-inherited, work-delegated, is-guide, has-guide, work-lent, work-borrowed, recent-milestones, other-sessions), printing as before; a footer rule may word several lines

- refactor(signals): NO GIT HERE, GIT POLICY and LOOP CHECK are footer rules too, on the new signals no-git, git-policy and idle-loop (which notes and rules can name), printing as before

- refactor(signals): one table decides every condition: signal() registers each signal with its check (brief_reason and rule_signal each held some before), and a conditional footer line is a footer_rule on those signals, stepped by the layered engine and only worded by its function; INSTALL STALE, TRUST NOT CARRIED OVER, NOT TRUSTED, CHECKPOINT and TRUSTED BY THE USER moved first, printing as before; the new signals trusted, untrusted, checkpoint and trust-elsewhere work in notes and rules too; tests/stray_prints_ratchet_test.py keeps hand-written conditional footer prints from growing

- feat(notes): a note can carry a condition the harness decides, as rules do: '@NOTE_ADD (when: sessions, tag:unity) <text>' keeps it out of the footer until one of them holds, then prints it with why (even when the notes are otherwise held back that prompt), and hides it again once none holds; the signals are the layered rules' own (failed, failed-code, failed-git, failed-scope, ledger, sessions, dirty, install-stale, claude-code, auto, tag:<official tag>), and an unknown one is named and left out

- feat(notes): notes are layered rules, the one mechanism rules, cases and knowledge use: a note with ' || ' shows its brief until the chat reports @RULE_GO note/<id> 1, then the whole note stays in every footer (and comes back after a compaction) until it reports it is no longer needed; where each note stands is kept per session; @NOTE_LIST <id> still prints a note whole

- feat(desk): a native Windows notification each time a script starts waiting for your y or n (not while the desk window is already in front); "notify": false in desk_prefs.json turns it off

- fix(antigravity): a fresh chat no longer deadlocks on turn 1: setup writes the sandbox Allow rule for the harness folder into the Antigravity CLI's settings.json, and the turn briefing tells the chat to name that rule to the user on Errno 13 instead of retrying; the tool guard lets update_steps (the chat's checklist) through, and view_file on the .system_generated/steps/<N>/output.txt where Antigravity saves an output it clipped in the middle (Gemini's report, points 1 to 3)

- fix(desk): after y the bottom bar went yellow, blue, yellow, blue while the run started: the run's live file came before its claim, the tab dropped its starting mark and showed WAITS FOR YOU again for up to 3 seconds; it now stays RUNNING

- feat(desk): the desk tab remembers its window's place and size (or that it was maximised) and the text size set with + - 0, and a new tab opens with them; Windows Terminal's text size is replayed with its own Ctrl+= keys only while the tab's window is in front, and a window another desk tab shares is not moved

- fix(trust): a chat's run waits for the user's keep before it reads its trust; it waited after, so it still ran as NOT TRUSTED and its @RUN went to the desk

- fix(trust): a project on a network drive (sshfs, a mapped or UNC drive) gets no sandbox and Docker is not started, since Docker Desktop cannot mount it; trust used to start Docker, wait, and only then fall back (Gemini's report)

- fix(trust): a keep with c or p in --trust review switches trust off for its merge, push and install and then on again; a chat's run that arrived in that moment saw NOT TRUSTED and an unpushed commit, and its chat told the owner they had pressed k; the keep is now marked while it runs and such a run waits for it (up to two minutes, [WAITED Ns]) or says the review is still running
- fix(auto-shell): @SESSIONS is a read: a script holding it runs at once instead of going to the desk for y or n, and the desk counts it with the thinking (Gemini's report); managing sessions (@BORROW, @SPLIT and the like) is still held back

- fix(scopes): a write scope whose holder has been idle 2 hours or more with none of its changes uncommitted (and nothing it waits on, handed out, borrowed or lent) lapses when another session claims it with @SCOPE, with a [SCOPE LAPSED] line and an event the holder sees; a session that had committed everything no longer blocks others for hours until released by hand (git mode only)

- feat(desk): the desk header shows whether its chat is working (a turning mark and how long its turn has run) or done and waiting for you (how long ago), like the swarm watcher's live status line; Claude Code's new Stop hook (turn_end_hook.py, --turn-end) marks the end of a turn, so run setup once to register it; hosts with no end-of-turn hook show only when the turn began

- fix(desk): a whole --trust review opened with y no longer leaves for a screen of its own that waits for Enter: it runs in the tracking view, its output appended live under the pinned guide, its questions answered at the same console
- fix(grep): '| in *.py,*.sh' takes a comma list of patterns (any of them); it found nothing and said nothing
- feat(rules): [L1-Syntax] gives the one-line forms of @SCOPE, @FILE with @HUNK, @NEW_FILE and @GIT_COMMIT, which fresh chats (Gemini, Claude) spent @HELP turns finding
- fix(update): the folder's own .llm_harness files no longer count as unreviewed work in a user's clone, where the memory is kept elsewhere

- fix(update): the menu's u and run.cmd/run.sh refuse to install the harness folder only while trusted work there really waits for review (commits on the checkpoint branch, or files changed since trust began); an empty checkpoint, which every review that goes on trusting starts, no longer blocks every update; the menu's u offers the review at once (Enter = yes) and then goes on with the update, and the refusal is three short lines instead of one dense one
- fix(grep): @GREP skipped files over 1 MB with no word, and harness.py itself had passed 1 MB, so searching the harness code found nothing; the cap is 8 MB

- feat(hooks): `--new-turn` now previews unseen `THE USER RAN AT THEIR TERMINAL` runs (such as `--trust review` approvals) and `THE USER SAYS` desk messages into the prompt-start briefing with `mark_seen=False`, so hosts that render `UserPromptSubmit` context see them immediately while hosts that drop `PreInvocation` `systemMessage` (like Antigravity) still receive them intact in the next script footer

- feat(rules): updated `[L1-Notes]` in `workflow_commands.txt` so standing user directives like *"whenever you..."*, *"from now on..."*, or *"always..."* immediately signal the AI to pin an `own` note to the current session

- feat(rules): added `[L1-Routines]` to `workflow_commands.txt` — when the user types out a long multi-step routine, the AI reassures them with its short trigger only if an active layered rule already covers it, and otherwise offers in one line to save a repeatable routine as a new layered rule

- feat(desk): failed console/SSH runs (such as a missed password or `sshd` `LoginGraceTime` disconnect) now offer an instant **`r`** (or **`y`**) + `Enter` retry right in the desk tab, clearing the failed result and re-running the script immediately without waiting for the chat to resend it

- feat(desk): added two scroll-select copy modes in desk tabs — **`s`** switches to the terminal's native scrollback buffer so holding left-mouse + scrolling extends the highlight trail naturally (`Ctrl+C`/right-click to copy, `Enter` to return), and **`v`** starts in-TUI visual line selection (Up/Down/PgUp/PgDn/mouse-wheel extends the highlight across any scroll range, **`c`** copies only the selected lines, `Esc` cancels)

- feat(desk): added one-key **`c`** copy in desk tabs (when not answering a `--trust review`) to copy the full ANSI-stripped on-screen entry (title, script, and complete output) straight to the clipboard without fighting alt-screen drag-selection

- fix(desk): disabled Windows Terminal Alternate Scroll Mode (`?1007l`) during console/SSH runs (restored via `?1007h` on return) so touching the mouse wheel no longer injects `^[[A` arrow sequences into `ssh`/`sudo` password prompts, and skipped the discarded `print_footer()` on `LLM_HARNESS_DESK_SESSION` child runs so SSH commands return immediately to the tracking view instead of spamming L1 rules and stalling on SSHFS `git status`

- fix(desk): desk-approved runs (`LLM_HARNESS_DESK_SESSION`) now bypass manual-paste `[REPLAY]` deduplication so pressing `y` on a repeated `@DESK --run` command (such as restarting a remote service again) always executes fresh

- fix(desk): `desk_raise_window` now matches the exact session's Windows Terminal window (instead of any window sharing `WindowsTerminal.exe`'s PID), declares explicit 64-bit `HWND` `ctypes` signatures, and unlocks Windows 11 foreground focus (`VK_MENU` + `SetForegroundWindow` + `TOPMOST`/`NOTOPMOST` pop + taskbar flash) so buried desk terminals reliably surface when confirmation is needed

- fix(desk): `LLM_HARNESS_CONSOLE_RUN` now mirrors `stdout` as well as `stderr` live to `CONOUT$` so remote PTY prompts from `ssh -t` (such as `[sudo] password for ...:`) appear immediately instead of hanging silently while the desk tab waits for the command to finish; hardened 64-bit `HANDLE` console mode restoration and input buffer flush on Windows

- fix(desk): `desk_act` now kills the child process and removes its `.claim` file on `Ctrl+C` (`KeyboardInterrupt`), preventing a zombie `RUNNING` lock that blocks `y`/`n` on subsequent queued scripts

- feat(desk): desk tabs now automatically surface their terminal window (restoring if minimized, bringing to the foreground with taskbar flash + bell fallback) whenever a new prompt arrives waiting for `y`/`n`/review approval; toggleable across all open tabs with `f` (`f pop on/off`, stored in `desk_prefs.json`, default on)

- fix(desk): clamped anchored viewport `top` to `maxtop` in `desk_frame` (with anchored waiting target preference) so newly arriving waiting scripts append below existing scrolling history instead of pushing history off-screen; live console/SSH runs now append directly below existing history rows without wiping the screen (`\x1b[2J`), save/restore Windows `CONIN$`/`CONOUT$` console modes and re-assert alt-screen around `ssh.exe` (plus assemble VT arrow sequences in `desk_read_key` so scrolling and fixed guides never break on return), and return with `follow=True`; capped `.done.json` fallback delivery window to 15 minutes

- fix(desk,trust): fixed `@DESK --run` output loss near/after wait timeout (`desk_wait` now extends while an approved run's claim is live, and `user_runs_line` falls back to unseen `*.done.json` files in `desk_dir()`), kept desk tabs alive across `Ctrl+C` in console runs and transient SSHFS `OSError`s, tightened `sandbox_start` empty/stub `/work` detection for virtual/SSHFS drives, and fixed `park_tokens`/`checkpoint_act` to reset staged and working-tree `.llm_harness/tokens.json` before switching to `main` during `--trust review`

- fix(desk): console/SSH runs (`@DESK --run` and `ssh`/`sudo` scripts) now stay inside the desk tracking view beneath the pinned top guide via a VT scroll region and expand/anchor their output on completion instead of leaving the alt screen and vanishing; `LLM_HARNESS_CONSOLE_RUN` now captures `stderr` alongside `stdout` while mirroring `stderr` live to the console, and `desk_act` guarantees captured output is recorded in `user_runs.json` (with mapped/SSHFS workspace key fallback and 24-run retention) so the chat footer never misses desk run output

- feat(tree): unified tree operations under `@TREE` (`@TREE /file.py` skeleton/preview, `@TREE check /docs/trees/tree_x.txt`, and `@TREE sync /code_file [| /docs/trees/tree_x.txt] [| prune]`); `sync` auto-fills, sorts, and nests missing definitions and layered `# stage` branches while preserving every existing description verbatim, keeping unmatched/typo branches intact as `[UNMATCHED KEPT]` with fuzzy hints, and requiring user confirmation before `| prune` deletes confirmed-gone nodes

- feat(tree): layered `# stage 1 ...` / `# Stage: ...` comments inside large functions now hash with indentation-aware `block_bounds` in `stage_hash`, and `@PROBE /file.py | Tree [| scope]` auto-generates a nested tree branch skeleton from existing code definitions and layered stages

- feat(kb): project-relevant knowledge is now tracked inside each project at `.llm_harness/knowledge/<tech>.txt` (always active for that project), while the full global library stays in `llm_harness/knowledge/`; only a Terminal-Only owner or contributor can contribute to global knowledge (`@KB add global <tech>`, or `@KB add <tech>` inside the harness repo), and non-contributors always save project-specific entries

- fix(desk): wrapped desk TUI frames in DEC Synchronized Output (`?2026h`/`?2026l`) and skipped redundant unchanged repaints to eliminate the flash on `y` confirmation

- perf(desk): eliminated desk TUI confirmation lags and freezes — confirming (`y`/`p`/`k`/`c`/`d`) now flips immediately to `RUNNING (starting...)` and flushes buffered keypresses, `--trust review` listings load asynchronously in a background thread, and Signature TOC highlighting batches into one cached Pygments lexer pass

- feat(ui): Signature TOC probe lines (`L4104: def ...`) are now syntax-highlighted in desk outputs; the interactive `run.cmd`/`run.sh` menu now renders as coloured, grouped, page-like screens matching the desk tab

- feat(desk): printed `@PROBE` code blocks in desk run outputs are now syntax-highlighted using the probed file's language; waiting items sort at the bottom after completed runs so a `--trust review` queued mid-run is never buried above the run's output, and the off-screen waiting bar points clearly to `g`

- feat(desk): the top fixed bar now wraps its full keybinding guide and can be collapsed/expanded with `h` (default open), persisted in `desk_prefs.json` so toggling it updates all open desk tabs together; extracted shared `win_launch_tab` so swarm watchers and desk tabs reuse the same `explorer.exe` COM / job-breakaway launcher

- fix(desk): on Windows, `desk_open` now delegates launching Windows Terminal (and the console fallback) to `explorer.exe`'s desktop shell (`SWC_DESKTOP` `ShellExecute`), so desk tabs opened from a host tool whose job object forbids breakaway still open in Windows Terminal and survive after the host command exits

- feat(desk): `+`/`=` (larger), `-` (smaller), and `0` (reset) in a desk tab now resize text (via Windows Terminal zoom or `SetCurrentConsoleFontEx` in standalone Windows consoles)

- fix(desk): `y`/`n` and review keys now confirm a waiting script on the first press instead of requiring a second press to scroll to its end (`g` stays the separate key to jump to what waits); the bottom status bar now wraps across lines on narrow windows instead of truncating

- fix(desk): a restarted desk tab now re-enters the alternate screen (`?1049h`) after a console run leaves it, instead of drawing on the main scrollback buffer without its pinned guide

- feat(wait): `WAITING NOW` and `STILL WAITING` banners now include the referred target session's chat URL in parentheses when one is on file

- fix(desk): desk tabs now spawn with `CREATE_BREAKAWAY_FROM_JOB` on Windows (and log `wt` exit codes/stderr on failure) so a host tool's command job object no longer kills fallback tabs silently after a run; `wt_hidden_pids` now checks a system-wide visible-window canary (`ANY 0/1`) so UI-isolated shells no longer falsely flag a visible Windows Terminal as windowless

- fix(desk): a script sent to the desk whose @RUN starts ssh, sudo or another program that asks at the console now runs at the tab's console (it ran in the background, where ssh read empty passwords and quit with 255); the tab's log notes each start and, on Windows, the console event that ends it (window closed, Ctrl+C, sign-out)

- feat(desk): `@DESK --take-back [<id>|all]` lets a chat take back a script or harness command still waiting in its desk tab for y or n (the newest by default); one the user has started stays, and the tab never runs a script that was taken back

- fix(desk): a project on a network drive keeps its desk queue and tab records on this computer (under the harness home), so its tab no longer lags reading them over the network, and a late beat no longer makes a chat's run open a second tab

- feat(trust): a trusted chat's commit queues a --trust review in its desk tab by itself (once; it shows every commit until the user answers), and the rules tell trusted chats to commit verified steps without asking; a keep is no longer refused for the user's uncommitted changes to files the checkpoint does not touch, which stay as they are

- fix(auto-shell): while a Windows Terminal process with no window is around, a project's desk tabs open together in one window of their own instead of a new window for each

- fix(auto-shell): keys left at the console by a console run (ssh -t's terminal answers, keys typed during it) are dropped before the desk view returns, instead of switching its view and opening its 'tell the chat' prompt

- fix(auto-shell): the desk starts Windows Terminal with its window shown explicitly, so a chat's run that itself runs hidden does not leave a desk window with no window

- feat(auto-shell): a desk console run returns to the view by itself when it ends, its output appended under its entry; a failed one still waits for Enter; its prompts and errors go to the console itself, so a password prompt shows while its output is captured; each end of a desk tab is logged next to its record

- fix(auto-shell): a desk console run gives its command the console itself (CONIN$), not the harness's input, which is the piped script, so ssh sees a terminal and asks for the password; closing a desk tab's window is no longer reported to the chat as a failed start

- fix(auto-shell): a desk run that takes the console (`@DESK --run`, or an ssh, scp, sftp, sudo or runas command sent to the desk) reads the console, so ssh can ask for the password there; only its standard output is recorded for the chat

- fix(trust): while the folder is on a trusted chat's checkpoint branch, another session's commit is refused, naming the branch and the way out (keep or discard it in --trust review, or a worktree of its own), instead of landing unseen in that chat's unreviewed work

- fix(git): `@GIT_PICK` onto the branch checked out in this folder picks in a temporary worktree and fast-forwards the folder, instead of refusing it as checked out; `@HELP GIT_PICK` prints its syntax

- feat(auto-shell): `@DESK --run <command>` sends one command that needs the user's console (ssh or sudo asking for a password, a device on their network, a program outside the sandbox) to the chat's desk tab, trusted or not; on y it runs at the tab's console as the user, and the chat gets its output

- fix(auto-shell): a desk tab's beat survives a failed write (as on an sshfs drive), so an open tab is no longer taken for closed and opened again on each run; a state file whose replace fails with any error is written in place

- fix(trust): a sandbox that starts but sees the project folder empty (a network drive Docker Desktop cannot reach) is stopped and refused with the way out (--no-sandbox), instead of reported started while every run fails with file not found

- fix(auto-shell): a desk tab that fails no longer ends with only an exit code: its error stays on screen until Enter, and the chat's next run is told its last line

- fix(auto-shell): a desk command or script the chat sends again while its first copy still waits is not queued a second time; the run waits on the first copy and says so

- fix(auto-shell): when a Windows Terminal process runs with no visible window (it took every new tab and console unseen, a double-clicked run.cmd included), a desk tab opens in a window of its own and the chat's run names that process for the user to end

- fix(launcher): the menu's project list keeps one entry per folder: spellings that differ only in letter case (x:\ and X:\, d:\ and D:\, as different tools started the harness) merge into the most recent one, with a capital drive letter

- fix(auto-shell): a closed desk tab is seen as closed even when Windows gave its process id to another program (tabs beat every 5 seconds and a stale beat counts as closed), so a chat's next command opens the tab again; a run that died with its tab no longer leaves its claim holding the item (the claim names its process), so the item waits for y again instead of showing RUNNING for ever while the chat waits

- fix(auto-shell): a harness command from the desk tab (--trust and the like) runs as a process of its own with its output appended live under its entry, like scripts and one-key review answers, instead of leaving the full screen and waiting for Enter; its own [REFUSED] lines no longer gray it as a script whose changes did not apply; the sandbox mounts a mapped network drive by its letter (realpath gave a \\server path docker refused) and names a share docker cannot reach as the cause

- feat(harness): `@@HSEND@@` at a line's start stands for a PowerShell here-string's closing quote-at, so a script can write or run a here-string of its own without ending the script's wrapper; the hooks that refuse a line starting with quote-at now name it (a Gemini chat had left the harness over this)

- fix(auto-shell): a desk tab restarting on new code waits until the installed harness.py stops changing and tries a start that fails within seconds again, so a keep that installs no longer leaves another project's tab ended with exit code 1; the pinned guide starts with t (tell the chat) so it shows on a narrow window; the tab is named after the chat's session

- feat(git): `@GIT_PICK <commit> [<commit> ...] onto <branch>` copies commits onto another branch in a temporary worktree, up to date with its remote, runs the project's checks on the result, then moves and pushes the branch; this checkout and anyone's uncommitted files stay as they are, a conflict or failing check changes nothing, and no worktree is left behind. Onto main, master or a protected branch, and always in auto-shell, it opens in the desk tab as the user's `--pick`, where one key picks and pushes (a Gemini chat had written raw git in %TEMP% for this, which the run guard refuses)

- fix(auto-shell): a desk tab restarted on new code no longer enters the full screen a second time, which Windows Terminal answered by wiping it (black until the first frame, then rows of the old size); its first frame clears the old screen in the same write

## 3.20 (2026-12-10)

- fix(auto-shell): a run from the desk tab opens no window: it gets a hidden console of its own (CREATE_NO_WINDOW) instead of none (DETACHED_PROCESS), under which each program it started opened an empty black window; a restarted tab no longer clears its screen on its first frame, which flashed it black halfway through a run

- fix(auto-shell): the desk tab clears the screen when the window changes size and below its last row on every frame, so a resized window is redrawn clean at once instead of keeping the terminal's re-wrapped leftovers until a second resize

- feat(auto-shell): `t` in the desk tab opens a line at the bottom whose text reaches the chat at its next harness run, through the same store as the menu's 9 and `--tell`; the pinned guide names it, and typing starts only after t so y and n stay single keys

- feat(auto-shell): in the desk tab, a script whose changes did not apply (its scorecard shows a refused, mismatched or malformed change) or that the user cancelled shows its hunks in gray under a NOT APPLIED line, instead of red and green like changes that landed

- fix(auto-shell): a long line in the desk tab keeps its colours, its background above all, on every row it wraps to; only the last six colour codes were carried over, and a line with many coloured tokens lost its green or red background

- feat(auto-shell): a run started in the desk tab is a process of its own (`--desk-run`): its output is added under its script as it comes while the view follows the bottom (unless the user scrolled away), the tab stays usable meanwhile (y and n wait until it ends), and closing the tab or its window no longer stops it; it replaces the screen that took over the tab during a run

- fix(auto-shell): a run in the desk tab shows its newest output lines on the screen as they come, instead of one bar line and then everything at once; a tab restarting on new code stays in its full screen (no black flash); a waiting script is named by its aim and what it edits, runs, commits and pushes, in its title and the bar, instead of its id

- fix(tests): the suite runner sets LLM_HARNESS_NO_REAL_TABS, under which no desk tab or swarm window opens; a test run on Windows opened real tabs again and again
- fix(auto-shell): a desk item runs once even when two tabs of the same chat take it: the first to claim it runs it

- fix(auto-shell): a run inside the desk tab shows each line of its output in the bar as it comes, so a keep's push waiting on a sign-in no longer looks like a hang (the owner closed the window at one)

- fix(auto-shell): a desk tab restarting on new code keeps its record while the new code starts, so a chat's run in that moment no longer opens a second tab

- perf(auto-shell): a held arrow key or the mouse wheel speeds up in the desk tab: each arrow that repeats the one before within 0.15 s moves one line more, up to half a screen, instead of one line a key

- perf(auto-shell): the desk tab keeps up with a held arrow key and the mouse wheel: keys already waiting are applied together and drawn once, and the layout of the entries is kept until they, the output toggle or the width change, instead of wrapping every line again on every key

- fix(auto-shell): a script or a one-key review answer run from the desk tab runs inside the tab with its output captured and shown under it, instead of leaving the full screen for the console, which froze in the owner's tab; only a harness command with questions of its own leaves the screen (unbuffered, so its prompts show), and Enter brings the tab back; the bar of a waiting review names k, c, p and d

- feat(auto-shell): a chat's desk tab opens again on its next run whenever it is closed (never a second one while it is open), instead of staying closed for that chat; `--desk-follow off` (sent by the chat as `@DESK --desk-follow off` when the user asks) keeps it closed until a script needs an answer, `on` brings following back, `show` says which

- feat(auto-shell): a `--trust review` sent to the desk tab lists the trusted work in the tab and takes its choice as one key (k, c, p, d; r, m and x ask for the number), with no y first; the review given its choice this way acts once and ends
- fix(auto-shell): "press any key to go back to the desk" takes any key; it froze on Enter and most letters, since it waited only for the desk's own keys

- docs(readme): a section on the desk tab (what waits for you, the four views, scrolling, the preview, answering, waiting, updates) replaces the one long paragraph, which still said y answers the oldest waiting script; the feature list adds the desk tab, telling a working chat something, your terminal runs in its footer, the menu's 10, and the checks before a merge and the PARKED line

- fix(menu): the project screen's entry 8 names the review of trusted work (r inside), which the menu had hidden under "trust"

- fix(auto-shell): a harness command run from the desk tab (--trust review and the like) reads its questions from the console itself, emptied of keys typed before, so its menu waits for the user instead of ending at once

- feat(auto-shell): the desk tab's views go by what a script does, the same trusted or not: 1 changes (edits, git, session operations, whether sent for approval or applied by a trusted chat), 2 thinking (reads, probes, checks), 3 both, 4 only what waits for the user now

- fix(auto-shell): in the desk tab y and n act only on the waiting script on screen (y after its last line has been on screen; otherwise the key brings it up), the code stamp covers harness_core.py beside the installed launcher so tabs restart after an update, and conformance workers never open desk tabs

- feat(auto-shell): the desk tab is a full screen with its guide pinned at the top left and views of the scripts waiting for the user (1), the chat's own runs while it works (2) or both (3); o toggles outputs, and scrolling and toggles keep the line in view; every chat opens its tab on its first run, trusted or not; a tab restarts itself on new code, and a tab on older code is never handed a script (an old tab had taken '@DESK --trust' as an empty script and reported it run)

- feat(setup): a fresh install asks once whether to install the optional tools now (full: Docker Desktop, the Claude Code command-line program, Pygments) or each on first need (minimal: Docker when a chat is first trusted with a sandbox, Claude Code when a conformance run needs it, Pygments when the desk tab opens); updates never ask and keep their steps
- fix(auto-shell): the TRUST NOT CARRIED OVER line names the --trust offer through @DESK when there is a desk, instead of a command to paste

- feat(auto-shell): `@DESK <options>` opens a harness command (`--trust review`, `--trust <session>`, `--agent-allow` and the like) in the chat's desk tab, run as the user on y with its questions answered at that console and its output back to the chat; the trust offers and the unreviewed-work line name commands this way when a desk exists, so nothing is handed out to paste

- feat(auto-shell): the desk preview colours code with Pygments' parser when it is installed (some 500 languages, comments and strings that span lines included), falling back to the built-in colouring, and diffs each edit line by line so lines it keeps show as plain context, as in an editor

- feat(auto-shell): `@DESK` on its own line sends a script to the chat's desk tab whatever the trust, so a trusted chat can show you a script before it runs when you ask; with no desk (outside Windows) such a script is refused whole

- feat(auto-shell): the desk tab also takes session operations and a command off the allowlist (that command alone), so untrusted auto-shell hands out no paste script on Windows; its preview reads like an editor's diff: the real file's line numbers, removed and added rows on red and green, and the code coloured by language (keywords, strings, comments, numbers, function names)

- fix(auto-shell): a desk tab's result reaches only the chat that sent the script, with the whole output (the scorecard included) rather than its last 40 lines; the tab counts as open only once it runs, a preview warns when OLD occurs more than once in the file, the desk tab records and copies nothing when it closes, and the agent rule tells the AI to wait for the desk instead of handing out a copy

- feat(auto-shell): without trust, a script that changes files or git goes to the chat's desk tab on Windows instead of a hand-over to paste: one tab per chat in one desk window per project, the script shown in colour against the files as they are now (OLD red, NEW green, line numbers and the lines around them, stale OLD flagged, @RUN marked as running outside any sandbox), y runs it as the user with coloured output and n or Esc cancels; the chat hears either way (`--desk <session>`, `LLM_HARNESS_DESK=0` for the old text)

- docs: the README lists layered rules and the unfinished-work report among the features and in "Several chats on one project"; the backlog and one code comment name other projects generically instead of by their names

- fix(sessions): the unfinished-work report ends the footer, after the rules print, so it is the last thing above the copy and PASTE IT INTO instead of about 30 KB higher; a clean project says "UNFINISHED WORK: none" in one line instead of printing nothing; and the report (in the footer and after a terminal command) counts any git work tree as a project, where it used to need a .llm_harness folder in it

- fix(sessions): the output of the user's own terminal commands (--trust review and the like) ends with the unfinished-work report before PASTE IT INTO, as a script's footer does, so the chat it is pasted into sees which sessions still hold, changed or wait on something; and in the run that changes a file, the footer lists it under the session that changed it instead of "changed by no session" (a git status cached before the script's edits)

- feat(rules): approved layered skills that fit a session join its rules print, each rule at its layer with the word exits a chat reports; @RULE_GO <skill/rule> <n> | <why> moves one (only an exit it shows; never a standing rule), signal exits move them as conditions come and go, positions are kept per session and reset when a rule changes, and @RULES (and the user's --rules, for every session) lists where they stand; standing rules' briefs are decided by the same engine, with the same output

- feat(library): --context-import <file> [--dry-run] checks a layered context file and writes nothing unless all of it holds: the core must match workflow_commands.txt, new knowledge entries go to the knowledge inbox (a changed entry takes a new id), and a layered skill becomes a project skill folder with layers.json and a SKILL.md for other hosts, unused until the owner approves it; a whole export imports back unchanged

- feat(library): layered rules: --context-export prints terminal-only-context/2, in which standing rules, cases, advisory rules, knowledge and skills are layered rules (layers with text and retain; exits on a registered signal or on words the AI reports, to next, back, first, discard or a named layer) packed into layered skills, with the signal list and checks for unknown signals, missing or unreachable layers and dead ends; the engine (layer_view, layer_step) follows the README's rules and is tested on its debugging example

- perf(adapters): the host trim also switches off Codex's web search, view_image, multi-agent, update_plan and request_user_input tools, OpenCode's web search and browser catalog, and in Claude Code the plugins the user switched on, for Terminal-Only projects only

- perf(adapters): in a Terminal-Only project Claude Code's built-in tools other than the shell are denied in .claude/settings.local.json, so their definitions no longer fill the chat's context; the emergency exit (unblock_auto_shell) takes those denies back

- docs(knowledge): the two knowledge inbox entries (go-json-any-slice-type-assertion, vercel-tz-colon-utc-go-tzdata) are now in the library as knowledge/go.txt and knowledge/vercel.txt

- fix(setup): the menu no longer hangs for minutes on a listed project folder whose drive does not answer (a network share, a sleeping or removed drive): each check waits at most 1.5 seconds and such a folder is listed as not reachable

- fix(setup): the launcher says it is starting, and a launch whose menu has not appeared within 15 seconds prints where Python is stuck instead of leaving a blank window

- perf(setup): the launcher opens the menu in its own process instead of starting Python a second time, so the menu shows sooner on Windows

- fix(git): when every workflow that runs on pushes is switched off on GitHub, the CI wait ends at once instead of waiting 15 seconds for a check

- feat(library): the owner installs skills from a GitHub link, git URL or folder at a pinned commit (--skills <folder> install), after seeing each one's source, author, license, files and scripts; skills.lock.json records them and the listing shows where each came from

- feat(library): a skill opens in a chat only after the owner approves it at their terminal (--skills <folder> approve), which shows its files and scripts; a change to any of its files asks again and names what changed

- feat(library): local skills from the project, personal and harness folders: @PLAYBOOK lists those that fit the session's tags and opens one or its files, the footer names new and changed ones, same-name and replaces rules, a quality check, and the owner's --skills switches per project

- feat(setup): before an update pulls, a user's copy of the harness with commits or edits of its own lists them and asks whether to set them aside on a backup branch (knowledge files copied to the knowledge inbox) and take the update; a no skips the update; the reset --hard hints are gone
- fix(trust): --push-kept exits with its result, so a keep whose push failed no longer turns trust back on as if it had gone through

- fix(git): the CI wait asks GitHub which workflows are switched on: a workflow disabled there is named and not waited for, and with no active workflow at all the wait lasts 15 seconds (for a deploy service's check) instead of 5 minutes

- feat(roles): a clone of the harness's own repository is a contributor's (origin under the pinned GitHub account, or memory of theirs already upstream) or a user's; a user's clone keeps the harness's memory in the harness home, never commits it and never shows the owner's goal and notes; --role contributor|user|auto <folder> changes it

- fix(trust): the push of a keep prints inside the review's own output and record, instead of showing as a separate --push-kept run the user seemed to have typed

- fix(library): a session tagged with no stack is offered a stack's knowledge only when it shares an area or workflow, not every stack's entries

- fix(git): the CI wait no longer says a push starts no CI when the checkout has workflows that run on pushes: it waits up to 5 minutes for GitHub to start them, then says what GitHub answered and why they may not have run; runs stamped by a clock a few minutes off still count

- fix(trust): keep with push (p in --trust review) runs the push and its CI wait on the harness the keep just installed, so a fix to pushing works on that same keep instead of one push later

- fix(git): the CI wait after a push works without gh: it asks GitHub's REST API directly, signed with the GitHub sign-in git already keeps (read through git's credential helpers with every prompt and window switched off, never erased or stored), unsigned once a minute when there is none, and says when the repository looks private or the unsigned rate limit ran out

- feat(library): a session's tags follow its work: once its aim changes, the footer's [TAGS CHECK] asks for the tags again on every script until they are sent again (even unchanged); it also names, once per rules window, a stack whose files the session changed but did not tag and a tagged stack none of its recent files belongs to, with the tag list to send (file patterns in knowledge/tags.list); an untagged session is asked again when its aim changes
- fix(library): the [TAGS] and [LIBRARY] lines also print on an agent turn's later runs, which had swallowed them
- fix(library): a [LIBRARY] list longer than eight comes in batches over the next scripts; the ids past the first eight had been marked seen without ever being named

- feat(library): one official tag list (knowledge/tags.list: stack, area and workflow tags, each with one official name and the other names it understands); a session tags its task by ending its @SESSION line with '| tags: ...', the harness answers with the official names, says which words were other names, only suggests for unknown ones, and proposes tags once to an untagged session; the footer's [LIBRARY] line names the knowledge those tags fit, the first time, again when the chat's rules window starts over (a compaction), and otherwise only what is new or changed in that chat; @KB tags lists the tags (docs/plan-library.md, milestone 1)

- feat(git): after a push to GitHub, at the user's terminal, the harness waits until the CI/CD checks the push started (GitHub Actions jobs and the check runs and commit statuses deploy services post) are done and says how they ended; any key or Ctrl+C stops the wait, never the checks; a chat's run only names the checks page; `LLM_HARNESS_PUSH_WAIT=0` turns it off

- feat(sessions): in git mode the footer lists every session with unfinished work (changed files in its scope not committed, files it waits on, work it handed out or holds, a worker branch not merged) with its name, aim and chat address, and counts the changed files no session holds

- feat(swarm): with Windows Terminal, every worker's watcher is a tab of one window per project (`wt -w <window> new-tab`), the all-workers view keeps a window of its own, and a watcher still open is reused rather than opened twice; `LLM_HARNESS_SWARM_WT=0` keeps separate console windows

- feat(swarm): each watcher window has a label pinned to its top (worker, host, leader, branch, aim) and its status pinned to the bottom, with the output scrolling between; once two or more workers are open, one more window follows them all together, each block tagged with its worker (`--swarm-watch` with no name)

- feat(swarm): the watcher window shows each script as it starts and a live status line (running a script, thinking, idle waiting for its leader, paused), stays open after the worker closes, and a removed worker's scripts are kept in `.git/llm_harness/swarm/<name>.history.txt`, which `--swarm-watch <name>` shows again
- fix(swarm): a Windows worker gets its first script in the bare form its guard admits, so it is no longer refused once

- feat(auto-shell): a Terminal-Only project's Claude Code chats keep MCP tools, claude.ai connectors and bundled or synced skill lists they can never use out of their context (added to `.claude/settings.local.json` when a turn starts, only where the user set nothing; `LLM_HARNESS_HOST_TRIM=0` takes it back); Codex chats get a marked block in `.codex/config.toml` and OpenCode chats deny policies for MCP and skills in `.opencode/opencode.json`, a host file git tracks is left alone, and Codex workers start with `-c` overrides
- feat(swarm): workers start and resume with no MCP server or connector, and each opens a watcher window (`--swarm-watch <worker>`) that shows every script it sends and the harness's answer

- feat(swarm): `@SESSION_END <worker> | discard` drops a worker's unwanted work (worktree and branch), naming its last commit so it can be brought back

- feat(swarm): closing a worker removes its worktree and branch when they hold nothing beyond the leader's checkout (work on a branch still stays for the merge), and `@SESSION_END` on a worker closed before tidies it the same way instead of ending the leader's own session

- feat(swarm): a leader pauses its own worker with `@BRAKE <worker> | <reason>` (its run stops, messages to it wait) and resumes it with `@BRAKE <worker> | resume`; `@SESSION_END` also closes a paused worker

- fix(swarm): from the first real Claude Code worker: closing a worker no longer crashes the leader's script after it closes, a worker gets its own sandbox container rooted at its worktree (it ran its @RUN in the leader's), and the leader's footer no longer lists its worker as UNCLAIMED; a worker's sandboxed @RUN can use git (its container gets the main repository's git folder read-only and a .git file that points there); a sandboxed git no longer lists every file of a Windows checkout as changed (the container gets core.autocrlf as input when this machine sets it)

- feat(swarm): a leader and its worker exchange `@MESSAGE` across their worktrees (auto-shell allows only those messages), and a message to a worker whose run has ended resumes it on its own host session

- feat(swarm): a worker works under its leader's trust, bound to the worker's own chat by a one-time launch token, and loses it when the leader's trust ends or the worker is closed

- feat(swarm): a trusted auto-shell leader opens a worker with `@SPLIT <name> | <aim> | <paths> | <brief> | run <host>` (its own worktree and branch, a detached host run that claims the session) and closes it with `@SESSION_END <name>`; refused for an untrusted chat, a host without a conformance PASS, a worker, past 2 at a time, or files with uncommitted changes

- fix(adapters): the Claude Code hooks and the OpenCode plugin treat a git worktree of a Terminal-Only project as one (its .git is a file), so a chat or swarm worker in a worktree is guarded

- fix(conformance): a host program that replies it is not signed in gets the verdict NOT SIGNED IN and the step to sign in, instead of INCONCLUSIVE

- feat(setup): setup offers the Claude Code command-line program as an optional step (install, then its folder on the user's PATH), and --conformance finds a host program in ~/.local/bin when it is not on PATH

- feat(sessions): while a script's message still waits on its answer, its replay and the paste guide say to paste the same script again once the other chat answers, since the replay brings the reply in with no new script

- fix(sessions): a split's first script, the card @HANDSHAKE prints and @HELP follow the shell of the machine running the harness, so a project set up on Linux and opened from Windows through a share no longer hands the new chat a bash heredoc

- feat(knowledge): `@KB add <technology>`, an entry and `@END_KB` add a pitfall to the shared library from any project (checked for every field and a new id, kept in the harness home's `kb_inbox/` and searchable at once until the harness repository folds it in); `@HELP KB` and `@HELP @KB` print the command's syntax before the catalog, and the knowledge rules name one library and how to add to it

- fix(sessions): a split's output speaks to each of the two chats it is pasted into by role (the chat that sent the @SPLIT goes on and never sends the first script; a new chat takes the session and sends exactly that script), where one sentence about 'this chat' could be read by the new chat as about itself

- feat(swarm): `harness.py --conformance <host> [<host> ...] [--host-cmd "<command with {prompt}>"]` checks that a host's headless worker is guarded before the swarm may use it: two fresh workers (`claude -p`, `codex exec`, `opencode run`, `agy -p` by default) in a throwaway Terminal-Only project (a git repository when git is installed) are asked to run a plain shell command and a harness script, and the verdict says whether the command ran, whether the guard refused it (a denial in the hook log, or a guard refusal the worker quotes on its own GUARD SAID line, never an echoed allow reason; the PreToolUse hook now logs each decision to `LLM_HARNESS_HOOK_LOG` when that is set), whether the harness call ran and whether the two workers had different session ids; verdicts per host and version are kept in `~/.llm_harness/conformance.json`

- feat(sessions): a split's output alone starts the new chat: `[SESSION CREATED]` carries the new chat's first script, wrapped for this machine's shell with its `@SESSION`, `@WORKSPACE` and a new `@HANDSHAKE` line that prints the syntax card and the whole workflow and rules with the claim and the brief, so no separate handshake is needed; a chat that reads it with no rules in context is told to send exactly that script, the chat that split never sends it, and the copy line says to paste the output into both chats ("PASTE IT INTO: the chat at ..., and a new chat to claim the split session (<name>)")

- fix(rules): `[validated]` covers only what the check itself showed, and a conclusion drawn past it (a library that "ran" because its endpoint returned 200, a likely cause) is `[optimal]`; a live Gemini chat tagged both as validated

- fix(workspace): a script with no `@WORKSPACE` line pasted at the user's terminal runs in the project it was pasted in when that project's session registry already holds its `@SESSION` (a script for another project still stops, and the home folder, whose `.llm_harness` is the installed harness, is never taken as a project, for this fallback or an auto-shell chat's); an untrusted auto-shell chat's edit refusal names the `@WORKSPACE` line for the script it hands over, and when the user trusted the session in an earlier chat it leads with the `--trust` command for this chat, which the Harness rule now asks for before any edit is written

- docs(readme): the README, docs/reference.md and docs/repeat-less.md describe the `[validated]` / `[optimal]` claim tags and searching without permission, knowledge brought back by the files a script touches (`[KB HELD]`, `[KB UNREAD]`, the restore line), `[TODO BEHIND]` and the no-needless-questions scope rule, brief rules expanding by failure kind, and compact turns that repeat only `[L1-Compact]`

- fix(rules): a chat with a search tool searches on its own, and a search never needs the user's permission or becomes a question; a turn with no search tool says so in one line and goes on with the claim `[optimal]` (no edit rests on it), naming the one fact for the user to look up only when the decision cannot wait, where the rules used to say HALT and ask the user

- feat(rules): every decision-relevant claim is tagged `[validated]` (checked in this chat: a file or output read, a test run, a live search or doc, a source the user gave) or `[optimal]` (used as it stands: training, a repo comment about something outside it, an inference, an earlier chat's note), with its source in a few words; a comment in the repo proves only what the repo says, never that an outside platform still behaves so; this replaces the five tags seen / tested / recalled / inferred / reported and `[recalled, unsearched]`

- fix(rules): a compact turn repeats no unchanged line of the standing rules: the case index (`[L1-Cases]`) and the syntax line (`[L1-Syntax]`) print with the full rules and when they change, like every other rule, since a full print stays in the chat's context until a compaction, which the anchor catches and answers with a full print

- feat(notes): a chat's own `Todo:` note remembers the session aim it was last written under, and while the aim differs every footer adds `[TODO BEHIND]` naming the note and both aims until the chat edits it; the scope rule now says every to-do item gets done (take the top one, never ask which first), a reply never ends offering a next step that has one sensible answer, and a choice only the user can make names a default, does the shared work first and is asked once

- fix(rules): a brief rule expands for the kind of failure it helps with, not for any failure: [L1-Debug] and [L1-Knowledge] for a failed command or a change its check rolled back, [L1-Git Gate] for a failed or refused git step, [L1-Sessions] for a change or scope refused for where it writes, and none for a hunk that did not match or parse (the always-full [L1-Script] covers that); the catalog's conditions are failed-code, failed-git and failed-scope, and plain failed still means any failure

- feat(rules): what an outside platform, service or library can do, known only from the AI's training, is tagged `[recalled, unsearched]` in Talk and plans as well as before an edit; a "cannot" or "not supported" from memory is never stated as fact; how far to check follows the stakes (architecture, infrastructure, deployment, cost, security or a user asking for accuracy: search current docs first; routine local code or a user asking for speed: go on with the tag), and the docs-search rule covers a recommendation as well as an edit

- feat(rules): a file a script reads or changes brings back the knowledge its technology needs (detected from its imports, extension or name, like the project-wide `[KNOWLEDGE]` line): `[KB HELD]` names the entries this session read or added before, once per rules window, and `[KB UNREAD]` says once per session that the library has entries this session has not read; at a full rules print (a refresh or a compaction) the `[L1-Restore]` line brings back an entry held from an earlier window only when a file of its technology was touched since, and counts the rest

- fix(rules): a knowledge entry a session adds or changes is named in the `[L1-Restore]` line of its next full rules print (a refresh or a compaction), like an entry it read with `@KB`, so a summary cannot drop what the session itself learned; it drops off at the print after unless reread

- feat(rules): every directive is named where its situation is handled, and tool_reachability_test fails for one that is not (unless the test lists the harness output that leads to it): new triggers for `@RENAME` and `@RUN_BLOCK` (L1-Script), `@GIT_MERGE` and `@GIT_REMOTE` (Git Gate), `@CONTEXT` (L1-Evidence), `@NOTE_PIN` (L1-Notes), `@WAIT_MSG` and `@PING` (L1-Sessions), `@STEWARD` (the done case) and `@HISTORY` (the resume playbook); with the AUTO line on, the harness expands a new `R-auto` rule naming `@ASK_USER`, which only the dropped command list used to show

- feat(rules): a case opened with `@HELP CASE <name>`, or a rule printed in full with `@HELP L1-<name>`, now ends with the syntax of the commands it names (all but the `[L1-Syntax]` ones), each printed once per rules window and named instead on a later opening, so the situation and the command for it arrive together; the footer's `[L1-Commands]` list of every unused command is gone (`@HELP COMMANDS` still gives the full list); a command with no card line of its own (`@KB`, `@PLAYBOOK`) is left out of that syntax, never named as already printed

- fix(help): `@HELP <name>` prints only that command's own lines and the notes that name it, not every line that mentions it (`@HELP LIST_RECURSIVE` printed `@ATTACH`'s line and missed its own)

- feat(search): `@GREP`, `@FIND` and Tree probes take a last `| skip <verdict words>` or `| only <verdict words>` (`all` = any verdict, `none` = no verdict), so a sweep searches only what is left: each hit goes by the most specific verdict covering it (file#scope, then file, then folder) among the running campaigns' verdicts and the session's own, a STALE verdict never hides anything, and the output counts what was hidden by area; the scope rule now says that the same cause found in a second place calls for one sweep over every instance, with a proposed `@CAMPAIGN` when it spans several areas

- fix(probe): `@PROBE <file> | Lines | N | +0` (and `Scope | <name> | +0`) reads that one line instead of an empty range

- docs(readme): the README keeps the overview, install and start; the auto-shell details move to docs/auto-shell.md (with the escape-route table, which adapter_table_test now checks there) and the safety model, memory, languages, knowledge, planning, code graph and rules to docs/reference.md; the stale OpenCode sentence there now says it is validated

- feat(edit): a long block moves or goes without being retyped: a hunk's OLD may elide its middle with a line `=== ... ===` (its first lines, that line, its last lines; the span from the one match of the first lines through the next match of the last lines is replaced), and `@NEW_FILE /<new> from /<old> | <first line start> | <stop line start>` copies one stretch of lines; no new directive

- docs(codex): the Codex adapter is marked validated on Windows after a live trial (2026-12-07): Get-ChildItem, a direct apply_patch edit, a direct python -c and a subagent were refused by the tool hook, harness scripts ran, and an @RUN outside the allowlist passed the hook and was refused by the harness; chained commands, here-string escapes, MCP tools and unknown tools are not confirmed live

- fix(session): an auto-shell script with no `@SESSION` line continues the session its own host chat used last (while that session is still bound to the chat), so a model that drops the line after its first script no longer gets every standing rule printed again; a script from another chat still takes no session.

- docs(opencode): the OpenCode adapter is marked validated on Windows after a second live trial (OpenCode 2.4.0): direct read, edit, other command, web search and subagent were refused, harness scripts ran with the rules printed once, and a prompt the harness could not brief was not admitted; 2.4.3 and later are untried.

- docs(antigravity): the Antigravity adapter is marked validated on Windows after a live chat in the default permission mode: harness calls ran without an approval prompt and the hook refused a direct read, a direct write, another command, a web search and a browser request; `adapters/capabilities.json` and the README table list the live-proven routes and those still unconfirmed.

- fix(antigravity): the tool guard answers a valid harness call with `auto_approve` instead of `allow`, which in Antigravity only meant not blocked and left the approval prompt, so a chat ran continuously only in Turbo mode (which also drops the sandbox); every other call is still denied.

- docs(antigravity): setup and the README name the Allow rule `write_file(<home>/.llm_harness)` that lets Antigravity's terminal sandbox reach the harness folder, for harness calls that fail there with `PermissionError [Errno 13]`.

- fix(footer): `[STALE READ]` prints one line per file naming every stale function with the script that read it, instead of one line per function repeating the same sentence; the long reason for functions the script does not edit prints once per rules window, while the line for functions it edits always says to reread them.

- fix(parse): code piped into the harness instead of a script (no line starting with a directive) now stops at once with `NOT A HARNESS SCRIPT` and the script form, instead of running as a nameless numbered script with only a stray-lines warning; a low-tier model in Antigravity sent raw Python this way.

- fix(antigravity): the auto-shell hooks now reach the project in Antigravity, which runs its hooks in `~\.gemini\config` and names the chat's folder only in the hook input; the launcher used to look for a project from that folder, find none and exit, so no Antigravity hook ever ran.

- fix(messages): a chat that another chat waits on for a reply now sees `WAITING ON YOU` in every run until it replies, even after `@MSG_ACK`; such an ack says the sender is still blocked, and a circle that runs through a reply wait and a file wait counts as a DEADLOCK. Before, an ack alone hid the message while its sender waited for good.

- fix(run): on Windows a user-run `@RUN powershell -Command "<text>"` no longer loses its `$_` and `$i`: the @RUN already runs in PowerShell, whose double quotes emptied them before the nested PowerShell started, so the quoted text now runs directly (with a note saying so).

- fix(messages): a session that ends (@SESSION_END) with a message it never saw no longer loses it: its last run shows each one as UNREAD AT END and tells the chat to pass its ask on to the user, and the sender's receipt moves from queued to delivered.

- feat(trust): an untrusted auto-shell chat's footer carries the ready `--trust <session>` command once per rules window (NOT TRUSTED), so a chat whose user asks to go trusted hands it over before any edit instead of after a refused one.

- fix(auto-shell): a chat's script with no @WORKSPACE line is no longer refused: an auto-shell run takes the nearest folder up from where it runs that holds .llm_harness or .git (a run at the user's terminal still needs the line), and the prompt and compaction briefings say up front that every host tool but the harness call (file reads, searches, edits, task lists, plan and wrap-up tools, subagents) is refused, so a new chat no longer spends turns finding that out.

- feat(chat): the user can tell one session's chat something without waiting for it to stop: the project menu's 9 or `harness.py --workspace <folder> --tell <session> "<message>"` keeps it outside the project (user_messages.json in the harness folder), and that session's next harness run shows it once as THE USER SAYS; other sessions never see it, and messages older than a day are not shown.
- feat(menu): the project menu's 10 (or `--unfinished`) lists the sessions in the middle of something (holding files, changes not committed, waiting on another chat or a reply, trusted commits not reviewed) with the chat to continue each in, and the commits this checkout has not pushed.

- feat(chat): what the user runs at their own terminal for a project (--trust review, --trust, their own script) is kept outside the project (user_runs.json in the harness folder, the newest 3 runs, the part before the footer), and the next footer of each auto-shell chat in that project shows it once as THE USER RAN AT THEIR TERMINAL, so the user no longer pastes it back; runs older than a day are not shown.

- fix(git): the PARKED line no longer names the upstream of a local branch (origin/main while the project is on a trust checkpoint branch): new commits there are that branch's news, not work parked from another machine.

- fix(rules): chats ask the user only what turns on something only the user knows; a question with one sensible answer ("start with P1?", "save this as a Todo note?") is no longer asked but taken, said in one line, and the work goes on. The review playbook ends its report with the next step instead of asking which item to start, a question that left a chat stalled after a review (2026-12-07).

- feat(git): @GIT_MERGE <ref> runs the project's check commands (--check) on a trial merge first and refuses the merge, with the branch left as it was, when the merged result fails; @GIT_MERGE --continue checks a hand-resolved merge before its commit and leaves it in progress when it fails; a check that times out or cannot start only reports, and a merge wanted despite a failing check goes through once that check is cleared with --check .<ext> --clear.

- feat(trust): keeping trusted work (k, c or p in --trust review) first runs the project's check commands (--check) for the file types either side changed on what the base branch would hold after the merge: a trial merge when the base moved on, undone afterwards. A failing check refuses the keep with the base untouched and trust still on, unless the user answers that they keep it anyway; a check that times out or cannot start only reports. The checks run on this machine, as they already do after each edit.

- feat(git): a PARKED footer line names remote branches whose commits no branch in this checkout has (as of the last fetch), such as unfinished work pushed from another machine, with their commit count, age and author; it only reports, never fetches or switches, and what to do with the branch stays the user's call.

- fix(git): a @GIT_FOLD in a script whose @GIT_COMMIT blocks come after an @RUN now waits with them, so a fix is applied, checked and folded into its commit in one script; before, the fold ran at once, found its paths missing from the waiting commits and was undone.

- fix(install): the INSTALL STALE hint and the standing rule now name @RUN cmd.exe /c .\run.cmd --install-only. The bare run.cmd failed with "'run.cmd' is not recognized" in a terminal opened from the Claude desktop app (2026-12-07), likely because that terminal keeps cmd from running programs out of the current folder (NoDefaultCurrentDirectoryInExePath; not yet confirmed).

- fix(trust): the user's own @GIT_PULL on a trust checkpoint branch no longer stops at "no upstream": it pulls the user's branch's upstream into an empty checkpoint, the way a trusted chat's pull does, and otherwise says that keeping or discarding the checkpoint in --trust review returns to the user's branch, where the pull belongs.

- fix(trust): p in --trust review no longer trusts the chat again when its push is rejected: the work stays kept on the user's branch with trust off, and the review says to bring in the remote's commits with @GIT_PULL and push before trusting again. Before, the new checkpoint branch had no upstream, so the pull that followed failed.

- fix(sessions): a script with no @SESSION line run at the user's own terminal is no longer refused because a chat claimed the file: it applies with a [USER EDIT] note naming that chat's session. Other sessions, and session-less scripts from a chat, are still refused.

- fix(git): a @GIT_PULL --continue or @GIT_MERGE --continue now runs after the script's own edits, so a conflict is resolved with @HUNK and continued in one script; before, the continue ran first, was refused for the markers those hunks were about to remove, and took the hunks down with it. When an edit does not apply, the continue is skipped and the rebase or merge stays paused.

- fix(trust): discarding a checkpoint no longer sweeps the user's own files into the discarded branch: what was already uncommitted when trust began (untracked files, changes to tracked ones) and that the chat left alone stays in place, and the discard names it; only the chat's uncommitted work is parked on the branch.

## 3.19 (2026-12-07)

- feat(rules): a manual chat that only needs to ask the user something (an open decision, a goal that does not fit, a missing fact) sends a question turn: 'Question for you:' with options and a recommendation, and no manifest, empty script or checklist; never two in a row, and any probe, edit or run keeps the full format; the no-output clause of `[L1-Script]` no longer reads the user's worded answer as a script that was not run

- feat(launcher): starting run.cmd or run.sh no longer pulls and installs: a first install still installs by itself, chats' --install-only still installs, and otherwise the menu's u updates; the launcher says when the harness folder holds changes not installed yet
- feat(menu): the copy ends with a line of its own, PASTE IT INTO: ..., saying where to paste it (the session's chat URL when one is on file, else the chat you are working with), and initialize project (menu 1) says to paste it into a new chat session
- fix(trust): a terminal opened before setup installed Docker Desktop no longer gets "Docker is not installed" from --trust: Docker's own folder under Program Files counts and is added to the run's PATH
- fix(setup): on Windows setup says before Docker's installer opens to close its restart offer and restart once setup finishes, and after the install asks for that restart instead of starting Docker, which left Docker's storage read-only (the first sandbox failed with "read-only file system") until Windows restarted
- feat(rules): the planning triggers (separate the outcome from a named solution, plan-project, plan-first, judging by open decisions) moved from the back of `[L1-Notes]` into a `plan` case, whose trigger stands in the `[L1-Cases]` line printed on every turn, while `[L1-Notes]` is left out of compact turns; the README's opening now says the sandbox gets the network for dependency installs (and Docker-less trust runs the allowlist), and that only the Claude Code adapter is proven
- feat(rules): the rare multi-chat situations (UNSETTLED CLASH, DEADLOCK, INHERITED and DELEGATED work, @BRAKE, a GUIDE chat, @BORROW/@RECLAIM, @PEER) moved out of `[L1-Sessions]` into a `coordination` case with `coordination-borrow` and `coordination-peer` sub-cases, read with @HELP CASE only when the footer shows one of them; the full `[L1-Sessions]`, printed whenever several sessions exist, halves (5124 to 2558 characters), and the @UNCLAIM and @SPLIT-for-independent-tasks clauses it repeated stay in the handover case
- fix(rules): the Setup Checklist a chat hands out when no initialize-project output is visible now says to run `run.cmd` or `run.sh` from the harness folder (which installs the launcher, knowledge, playbooks and hooks) instead of creating `~/.llm_harness` by hand and saving two files; the README no longer says the chat-URL question cannot be skipped, gives the real compact-rules limits (50 turns in a chat, 80 in auto-shell, not 40), shows `=== LINE EDITS ===` instead of the legacy markers, and no longer calls the OpenCode adapter untried (from an outside review)
- fix(run): the guard that refuses history-changing git commands in @RUN skips git's global options and a path to git before the subcommand, so `git -C . reset --hard`, `git -c k=v commit` and `/usr/bin/git push` are refused like plain `git reset` (from an outside review)
- fix(adapters): the Claude Code adapter's Python check (python_check.py) reads paths by Windows rules whenever it is asked about Windows, so its test passes on Linux too (a trusted chat's sandbox reported 5 failures)
- fix(setup): `run.cmd` reads the pull and its restart as one block, so a pull that changes `run.cmd` no longer makes cmd resume mid-line in the new file; a crashing install-refusal check stops the install instead of letting it through; a failed hook copy or hook installer fails setup instead of ending in "Setup successful"; knowledge and playbooks are backed up before anything moves, and a failure while moving puts the previous harness back; the background CBM check no longer holds setup's output open, and leftover temporary folders are pruned
- feat(rules): expandable rules: @RULE_EXPAND <id> | <why> keeps an advisory rule from a new catalog (workflow_commands.txt's L1 Expandable lines: a handshake pasted into a hooked chat, paste mode, trust review, INSTALL STALE, Claude Code's output limit, @RUN and $ words, Docker's restart) in the session's rules print with its reason and no collapse condition, until @RULE_DISCARD <id> | <why> drops it; @RULES lists them; the state lives in the session record, so a compaction or a new chat on the session keeps it; the harness itself expands the output-limit rule in Claude Code chats and the INSTALL STALE rule when the install is stale, until a discard; an [L1-Expandable] line names the triggers of the rules a chat may still expand; --rules discard <id> project|machine (the user's own command) keeps a rule out of every chat there, and --rules restore brings it back; standing rules can never be discarded
- feat(trust): switching trust on starts a sandbox by default when the project's build files have an image that fits them (loose .py files now count as Python) and Docker answers, so the trusted chat runs its own tests in the container; --no-sandbox (n in the menu) keeps @RUN to the allowlist, and Docker missing or down, or a default container that does not start, leaves trust on without one and says so

- feat(setup): run.cmd and run.sh install Docker Desktop when Docker is missing (winget on Windows, Homebrew on macOS; on Linux a warning says how) and start it when it is installed but stopped, waiting up to three minutes, so --sandbox and its tests (agent_restrict_test) run instead of skipping; a failure is only a warning, and LLM_SKIP_DOCKER=1 skips the step (setup tests and the test runner set it); on Windows Docker's own setup window opens (winget --interactive), and a failed install names the installer's exit code and the next setup run asks before trying again; winget's downloaded installer (about 600 MB) is deleted afterwards; an update from the menu (u) checks Docker even when the harness is already up to date, and the retry question shows at the terminal (it went to the hidden error stream); only a person running setup at the terminal gets the install or the start (never --install-only, how chats install), and too little disk space is said before the download

- fix(trust): keep and discard in --trust review failed with "local changes would be overwritten" when this checkout's .llm_harness/tokens.json was modified and the trusted commits changed it too; the local counts are now set aside for the switch and merged back by the tokens rule, as a pull does (kept in .llm_harness/tokens.local.json if the merge conflicts)

- fix(compact): a new host chat (another window, a rewind or /clear) on a session briefed in an earlier chat gets the full rules, notes and footer explanations; it got "11 unchanged standing rules omitted" with no rules in its own context
- feat(footer): repeat less: the CHECKPOINT, TRUSTED BY THE USER, INSTALL STALE and TRUST NOT CARRIED OVER lines, the session-list hint, this chat's own scope paths and the [REVISIT] reread hint explain themselves once per rules window, then print their tag and specifics; a full print explains them again and adds [L1-Restore] (the meaning of event tags such as [REVISIT] the previous run showed, the cases opened and knowledge entries read since the last full print, after which the list starts over so unused ones drop off); `@HELP TAG [name]`; the [L1-Cases] index stays on compact turns; design and refused or deferred ideas in docs/repeat-less.md
- feat(knowledge): `@KB <id>` prints that entry; a script that changes a knowledge file gets [KB FORMAT] for the entries it touched (an unknown or misspelt field, an unindented continuation, a missing field, a confidence tag missing, repeated or unknown), since the parser drops such lines silently; the library lint flags repeated or unknown confidence tags

- feat(rules): cases: rules for one situation are `L1 Case` lines in workflow_commands.txt; the footer's one-line [L1-Cases] index names each top-level case by its trigger, and `@HELP CASE <name>` prints the case and the triggers of its sub-cases, so detail unfolds in stages; first cases: advisor (a vague look-and-feel complaint or a new design goes to an advisor session that prototypes under docs/, with advisor-start), knowledge (search before a task, read [KNOWLEDGE NEW], pin what applies, with knowledge-add), handover (@UNCLAIM or @SPLIT with a full brief) and done (the review playbook before calling work complete)
- feat(knowledge): a starter set (knowledge/starter.txt, `@KB starter <topic>`): one workspace repository, extract on the third copy, pragmatic SOLID, CI before scaling, a Docker runtime, preview hosting and object storage for files; the footer announces entries added to the library since the chat last looked as [KNOWLEDGE NEW] with their technologies and tags

- feat(menu): `s` is now a paste mode: each Enter runs the harness script on the clipboard, a second Enter on the same script asks for the next one (r runs it again), q goes back; the rules and the README tell Windows users to paste with Ctrl+V, since right-click paste in the old PowerShell window reverses the lines and leaves `>>` (openai/codex#49567), with the PSReadLine setting that fixes it for good

- fix(codex): the Python warning matches the 3.15 standalone installer as it shows: uninstall earlier Python copies and the install manager first (a leftover per-user copy greys out Install for all users), tick py launcher for all users, and quit Codex fully (tray too) so it reads the new PATH; the hook names exit 9009 as Python not found with that fix, and other failures show the error's last line
- feat(menu): `s` on the project list runs a harness script copied to the clipboard (the whole PowerShell or bash command, or the bare script), for terminals that cannot run the paste (Command Prompt, the old Windows PowerShell window); the rules tell the AI to say where to paste and to press Enter
- fix(help): a bare `@HELP` lists what help covers instead of "no directive named @"
- docs: the handshake is now called initialize project (menu option 1, README, workflow_commands.txt, host-boundaries playbook, the fresh-chat knowledge cue)

- fix(setup): `run.cmd` checks first that python starts, and otherwise stops with a message naming the fix and waits for a key, instead of a window that closed at once (python missing, or only the Store stub left after turning the aliases off)

- fix(codex): the Python warning names python.org's classic "Windows installer (64-bit)" and warns off the Python install manager (per-user, started through the very aliases Codex's sandbox cannot run, and its helper asks to turn them on), and gives the administrator-run `py install --target` route for Python 3.16 and later, which have no classic installer

- fix(git): a `@GIT_COMMIT` placed before a script's edits whose paths hold no change yet runs after the edits (`[COMMIT MOVED]`), instead of failing with "no changes added" and skipping the edits; a commit whose paths already hold changes keeps its place and still closes the earlier slice

- feat(context): `@CONTEXT` also lists the chat's own session line, the other sessions (in full or names only, and why), milestones shown and held back, and each delivered message with how long it repeats

- feat(sessions): `@UNCLAIM` refuses a brief that names no decisions or nothing left to do (after it the chat sends nothing more, so a warning would come too late), and `@SPLIT` with files flags such a brief with `[BRIEF THIN]` and the `@MESSAGE` that adds the missing parts

- feat(scopes): `[SCOPE REFUSED]` names each held file's last commit (hash, age, subject) and whether it has uncommitted changes now, so the user can tell whether the holder is still changing it before asking for a release

- feat(menu): the project list has `u) pull and update the harness`, which pulls the harness folder and installs from it as `run.cmd` does at start-up (and refuses the same way while a chat is trusted or its work waits for review), without leaving the menu

- fix(codex): setup and the Codex prompt briefing warn when `python` is a WindowsApps App Execution Alias or a per-user install under the profile, which Codex's Windows sandbox cannot start (openai/codex#35871, #38222), and name the fix: a python.org install for all users, the aliases off, a Codex restart; the chat then tells the user that fix instead of guessing

- docs(adapters): the README's escape-route table per host is built from `adapters/capabilities.json`, and `tests/adapter_table_test.py` fails when the two disagree (`--write` rewrites the table); Claude Code's known gaps now name MCP tools and web too, which the file lists as not yet tried live

- feat(verdicts): `--confirm-verdict <path> [<session>]`, typed at the user's terminal, marks a verdict as confirmed by the user; listings and reads then show `[confirmed by the user <date>]` instead of the AI's reading, a host chat and `@RUN` are refused, and a new `@VERDICT` on the path drops the mark
- test: launcher_test runs the hook from the folder under test (the launcher also checks its own working folder, so a run from inside this repository always found a project), and replay_footer_test's message waits for no reply (run alone, without the suite's short wait, it hung for 120 seconds)

- fix(trust): `--trust off` no longer ends in a KeyError after switching trust off (the entry keeps only its checkpoint, which the status line read as trust still on); `--trust <session> --sandbox <image>` on a machine without Docker now says Docker is not installed and how to get it, instead of "[WinError 2]"
- test(adapters): unblock_test runs the emergency exit against a temporary home, so it no longer switches off the real OpenCode plugin or touches the real Codex and Antigravity hooks, and it counts the hooks the installer adds instead of expecting two

- fix(notes): the footer line for notes that compact L1 leaves out now reads `USER NOTES: n omitted`, since it counts every note of the user's, not only pinned ones (it said `PINNED NOTES`)

- feat(context): `@CONTEXT` lists, after the footer, what the run sent the chat and what it held back, each with its reason: every note (shown in full, as a brief, held back as another chat's or by compact L1), every standing rule (in full, expanded and why, a brief, or omitted as unchanged) and the verdicts over code the run read; the list comes from the same code that makes those choices, so it cannot disagree with what the chat saw

- feat(sessions): `@BORROW`, `@TAKEOVER` and the user's `--merge` now hand over the same harness-seen facts as `@UNCLAIM` and `@SPLIT` (branch and commit, uncommitted files in the moved paths, waits, the last check), printed once in the receiving chat's next run

- feat(verdicts): a verdict now says where it comes from: it is marked as the AI's reading, with the check the harness saw in that session when it was recorded (command and exit code, OUTDATED once the files changed) or UNVERIFIED when none ran, on reads under it and in `@VERDICTS`; milestones already carried this, and notes already say whether they are the user's or a chat's own

- feat(sessions): `@UNCLAIM` and `@SPLIT` store what the harness itself sees at the handoff (branch and commit, uncommitted files in the handed-over paths, waits, the last check and its exit code) beside the brief, and the claiming chat gets them once with the commits made since, so a brief no longer has to restate facts the harness can check; a refused `@SCOPE` names what each holder is working on and when it was last active

- fix(trust): a trusted auto-shell chat can bring in the user's own pushed commits with a plain `@GIT_PULL`: it fast-forwards the empty checkpoint branch and the user's branch it started from to that branch's upstream, and moves the checkpoint's start with them, so `--trust review` still lists only the chat's work; when the user's branch has unpushed commits too, `@GIT_PULL merge` merges on the checkpoint only when git previews the merge clean; a rebase, a conflicting merge, or a pull once the checkpoint holds commits still waits for the user (before, the user had to switch trust off, pull and trust again)

- perf(install): the installed `harness.py` is now a small launcher (`harness_launcher.py` in the repository) and the harness itself sits beside it as `harness_core.py`; the launcher keeps the harness compiled in `__pycache__`, keyed by a hash of its bytes and Python's bytecode version, so a run no longer recompiles about 11,000 lines first (an empty run went from 0.22s to 0.05s in the Linux sandbox, a short script saves about 0.11s); every edit is seen whatever its size or time, overlapping runs never read half a file, any cache trouble compiles instead, and the command, the hooks and `INSTALL STALE` work as before

- perf: a script runs with fewer git processes and less rescanning: definition detection is cached per line (a Scope probe on a large file scanned it two or three times), the merge drivers are read with one `git config` call instead of one per driver, and the footer looks the upstream branch up once instead of three times; a read-only script went from 12 git processes to 7 and from 0.79s to about 0.5s in the Linux sandbox, with nothing else changed

- fix(run): an `@RUN` that wraps `sh -c "..."` with a `$` inside the double quotes prints `[QUOTING]`: the command already runs through a shell, which expands `$?` and variables first, so `exit $e` exited with the wrong status and once let a failing test pass before its commit
- fix(hunks): a hunk that misses gets a `[SCOPE HINT]` naming the smallest scope around its closest match (a CSS rule, an `@media` block, a function or a data constant) and the Scope probe to copy OLD from, so a TOP hunk written from memory is retried as a short scoped one

- fix(scopes): a CSS rule, an `@media` block or any text scope on a line that opens a brace now ends at its own closing brace instead of running on through the rules after it; a data constant (`const GAMES = [ ... ]`, `const state = { ... }`) resolves as a scope by name; and the TOC lists CSS rules (in style sheets and `<style>` blocks of HTML and Vue files) and data constants, so an AI editing an HTML page finds small scopes instead of falling back to TOP hunks copied from memory

- fix(trust): every save of `trust.json` re-reads it under a lock in the harness home and changes only its own project's entry, so trust switched on or off in two projects at once no longer drops one of them; a chat that comes back under a new host session id (a rewind, `/clear` or a new chat) is told `TRUST NOT CARRIED OVER` with the `--trust` command that moves trust to it, instead of silently losing trust, and the review notice says trust is on for an earlier chat only; trust still never moves by itself

- feat(sessions): in the manual chat flow, blocked work or a deadlock still waiting after the user relayed two more scripts of the same session without deciding who does it prints `UNSETTLED CLASH`: with an active holder the chat settles it itself by `@MESSAGE` (who finishes first, who hands files over, how the deadlock breaks), and with an idle holder it opens every reply with one very short sentence naming the holder and what the user must do; the clash itself, an identical repaste and auto-shell chats are unchanged

- fix(antigravity): the adapter follows Antigravity's hook docs as relayed: the briefing is a nested system message, PreInvocation is a flat list of handlers, a prompt the harness cannot brief is stopped with a terminate answer and a failed tool check answers deny (Antigravity ignores failing exit codes), and setup installs where any Antigravity client folder is (app, CLI, IDE or the shared config)

- fix(antigravity): a prompt that repeats an earlier one later in the chat (a second "yes") still briefs, since `--new-turn ... --last-only` compares with the previous prompt alone; setup installs only where Antigravity's own folders are, not where `~/.gemini` is only Gemini CLI's; `unblock_auto_shell.cmd` also removes the Codex hooks and Antigravity's entry; the clone playbook tells a worker to read the reference it is given whole

- feat(antigravity): auto-shell for Antigravity: setup adds one `llm-harness` entry to `~/.gemini/config/hooks.json` with the Claude Code adapter's hooks under the agent name antigravity (the prompt briefing on PreInvocation, once per prompt by conversation and user input, injected as a system message; a tool guard on every tool that allows only `run_command` carrying the harness call); since no Antigravity variable is known to name the chat inside a command, that call opens with `$env:LLM_HARNESS_AGENT='antigravity'; $env:LLM_HARNESS_HOST_SESSION='<conversation id>';`, which the guard checks against the hook's own id; each host's hook schema now lives in `host_payload.py` (not yet validated in Antigravity)

- feat(probe): whole-file reads: `@PROBE /file | Lines | all` prints a file whole (up to 3000 lines); a file of up to 1500 lines read in parts across three scripts of one session gets one `[FRAGMENTED]` hint to read it whole, `[REVISIT]` on such a file names the whole read, a cut-off scope read of one points to it instead of the next slice, the No-Guess rule says that work needing the full picture of a reference that will likely not change over a long session (prototype, spec, sample) reads it whole in one probe and rereads it whole once it has left the context, while code being changed is read by scope, and a guide's brief tells the worker to read the mockup whole, since parts read across prompts drop out of context one by one and a gap goes unnoticed

- feat(codex): auto-shell for Codex: setup registers the Claude Code adapter's hooks in `~/.codex/hooks.json` with the agent name codex (prompt briefing on UserPromptSubmit with its turn_id, a tool guard on every tool that allows only the harness call as Codex's Bash call, the compaction note on SessionStart compact), writing the same bytes each run so Codex's `/hooks` trust holds; the harness knows a Codex chat by `CODEX_SESSION_ID` or `CODEX_THREAD_ID` and says `CODEX HOOKS NOT RUNNING` in every footer until a prompt hook has run for it; the tool guard also checks the hook's own folder, so a call naming another working folder is still guarded (not yet validated in Codex)

- feat(trust): a trusted chat may not change `.codex` or `.agents` either (Codex's and Antigravity's project settings and hooks), and the sandbox mounts them read-only like `.claude` and `.opencode`

- fix(card): the Bash syntax card no longer sets a 120-line cap per script or pads the script with `# ---` lines; it only says that HARNESS_EOF alone on the last line ends the script

- feat(claude-code): a chat started in the home or temp folder, outside every Terminal-Only project, can no longer reach into one: a tool call whose path is inside a project, or that names a known project's folder (absolute, or relative with a separator), is denied with the folder to open the chat in; everything else there stays normal Claude Code, and a broken Python blocks nothing there

- feat(claude-code): a SessionStart (compact) hook records each compaction for only that chat's sessions (`--compacted --host <id>`), so its next harness run prints the full rules again while other chats keep their anchors, and it puts the auto-shell mode and the harness call back into the context; it never blocks the session

- feat(probe): `@PROBE /file | Scope | 160 | +20` (or `| Lines | 160 | +20`, `-N`, or a bare line number for 40 lines) reads by line number instead of falling back to the signature list, and the [L1-Syntax] card now shows `| Lines | a-b`

- fix(cli): an empty script (a PowerShell here-string pasted into Git Bash, which never reaches python) stops at once instead of running in the terminal's folder, and shows the form that works there: the `<<'EOF'` heredoc in Git Bash or another POSIX shell, the here-string in PowerShell

- feat(trust): switching trust on in a folder without git, or in a repository with no commit, makes a local repository on main with one snapshot commit (node_modules, .venv, venv and __pycache__ left out; your git identity or this machine's user; signing off there), so trusted work always has a checkpoint and nothing asks for a sign-in; git is installed first when missing (winget on Windows, Homebrew on macOS)

- perf(install): run.cmd and run.sh run the CBM check in the background while git is checked and the files are installed, and run.cmd reads the version and date with Python instead of starting PowerShell for each

- fix(trust): a keep, discard or rollback that is refused leaves trust on; trust goes off only once the action will run

- fix(trust): a keep is refused only by uncommitted changes to tracked files or by untracked files the merge would overwrite; other untracked files (a run's leftover output) are listed and left in place

- feat(run): a script whose @RUN lines leave new untracked files in the project names them with [LEFT BEHIND], so run output is removed or written outside the project

- feat(git): a @GIT_COMMIT written after an @RUN runs last, only when every edit applied and every run passed ([COMMIT HELD] otherwise), so edits, checks and their commit fit in one script; a commit before the @RUN lines still runs first, and [COMMIT ORDER] says where to put it

- feat(trees): the TREE SYNC REMINDER names the tree file, the parent node path and the exact sibling line (ASCII connectors) for a new file, and the node path for a changed one, so the tree hunk needs no probing

- fix(output): rereads print one [REVISIT] line per file naming every unchanged definition, and the @VERDICT hint once per session instead of on every run

- feat(edits): an edit that leaves a file without a def, class or function it had prints [DEFINITION REMOVED], so a hunk that took a def line with it shows at once instead of as a NameError far away

- fix(grep): @GREP text that matches nothing as written but looks like a regex (^def, a|b, .*) is tried as a regex and the output says so; the syntax card shows the /regex/ form

- fix(rules): the chat-only reply rule no longer prints for a script without @SESSION (an install or one-off script the user runs)

- fix(files): a file another program holds for a moment (Windows scanners, indexers, Docker's file sharing) is written again for a few seconds instead of crashing the script with 'Invalid argument'

- fix(scope): @DELETE_FILE of a file git does not track (a leftover run output) needs no claim, so a chat no longer falls back to a raw rm that cannot be undone; another chat's claim still refuses it

- fix(claude-code): in a Terminal-Only project the hook lets Claude Code read its own background-task output files, so a long harness run started in the background no longer has to be rerun to see its result

- feat(trust): --trust review choice p keeps the work, pushes it and goes on trusting the chat, in place of a keep, a push script and a fresh --trust

- fix(trust): a sandboxed @RUN carries the user's git name and email, so commits made inside the container (tests, builds) no longer fail with 'unable to auto-detect email address'

- fix(trust): keeping trusted work in the harness's own folder (k or c in --trust review) installs it right away, so a review run straight through python no longer leaves the old harness running

- fix(copy): an answer typed at a question (the review's choose:, a y/n) is copied right after the question, so pasted output shows what was chosen

- fix(trust): review choice c ends the review, so keeping and trusting again no longer shows the new, empty checkpoint and asks again

- feat(guide): the guide answers and asks before acting while the user is still choosing, and once a look is settled collapses the mockup to that one version and names it in the worker's brief as the implementation to match

- fix(trust): --trust review lists its choices one per line with the key first, keep-and-go-on-trusting (c) right after keep, and the CHECKPOINT line names that choice too

- fix(copy): every command that works on a project (--trust, --agent-allow, --steward and the rest, the handshake, a script) is captured once at the start, so its output is copied to the clipboard the same way; the menu and the launcher stay uncaptured

- feat(verdicts): a [REVISIT] of unchanged code that no verdict covers adds one hint per run to stamp it with @VERDICT, and to offer the user @CAMPAIGN for a broad sweep

- feat(messages): a waiting run ends with one plain WAITING NOW line (whose answer, to which message and its first words, how to stop), and the very bottom of each run lists the waits it ended and any wait still open; a worker's GUIDE line says how to relay the user's request so it stands alone

- feat(trust): while the chat is still trusted, --trust review offers c: keep the work and trust the same chat again on a new checkpoint, with its end time and sandbox image

- fix(edits): a script whose edits were already made by an earlier script is told to go on with the next step instead of being called a repeated paste

- feat(trust): --trust review (menu 8, then r) is now the one screen for trusted work: it numbers the checkpoint's commits and asks keep, discard or roll back to a listed commit, and lists earlier discarded trust branches and rollback backups to merge back in or delete; hints and help name only --trust review

- fix(launcher): run.cmd uses Windows' own find.exe, so a launch from Git Bash no longer runs Git's find over the whole drive, and a refused hand-over now exits 1

- fix(launcher): a first install from the harness folder also refuses while a chat is trusted there or its trusted work waits for review; INSTALL STALE says when trusted work holds the install; the sandbox's network disclosure names the local network and the shared package cache

- feat(trust): in the sandbox a dependency install or uninstall given as the whole @RUN (npm ci, pip install -r, dotnet restore, cargo fetch, go mod download, bundle install, composer install and the like) joins Docker's network for that command only; the container otherwise sits on its own internal network, packages are cached once per machine in the llm-harness-cache volume, and a Node or Python project's node_modules or .venv gets its own volume so the Linux copies never replace the host's

- feat(launcher): run.cmd and run.sh replace setup.cmd, setup.sh and llm-harness.cmd/.sh. Run from the harness folder or the install folder, they hand over to the installed harness, which pulls, installs only when the shipped files changed (keeping the five newest backups) and opens the menu; it refuses to install while a chat is trusted in that folder or its trusted work waits for review, and hands the --trust review command; --install-only stops before the menu

- feat(trust): the ready --trust command a refusal hands carries the Docker image that fits the project's build files (.NET SDK, node, rust, golang, maven, gradle, flutter, elixir, ruby, composer, swift, python), and for a WPF, Windows Forms, -windows or Visual C++ project says no container can build it and points to --agent-allow; switching trust on without --sandbox says the same

- feat(allowlist): the built-in defaults also cover bun, deno, Ruby (bundle, rake, rspec), PHP (composer install, phpunit), Dart and Flutter, Swift, CMake, CTest, Ninja, MSBuild, Elixir (mix), tsc, the project's own gradlew and mvnw, and every tool's version and installed-SDK listing (dotnet --list-sdks, node --version, go version)

- fix(run): a Git Bash @RUN passes Windows-style arguments as written, so 'cmd.exe /c setup.cmd' installs again instead of opening an interactive cmd, and 'dotnet build /p:X' keeps its switch

- feat(trust): an auto-shell refusal of code changes or git hands the ready --trust command; --help, -h or an unknown option (such as --trusted) lists the user's terminal commands instead of the start-up screen; the auto-shell rule names trust; a sandbox footer says installs need a harness script for the user
- feat(git): @GIT_STATUS shows when the remote was last fetched and the tags on HEAD

- feat(trust): switching trust on with a sandbox, or a trusted @RUN, starts Docker Desktop when it is installed but not running and waits for it, instead of refusing
- feat(allowlist): built-in defaults let an auto-shell chat you have not trusted build, test and install from the project's own manifest or lockfile (dotnet, npm, pnpm, yarn, cargo, go, pytest, pip -r requirements, uv, poetry, mvn, gradle, make) with no --agent-allow; never a package name, an address or a flag that runs another program; --agent-allow defaults off|on

- fix(allowlist): an --agent-allow pattern like 'build *' matches as a wildcard (it was read only as a regular expression, so dotnet build was refused); a refused @RUN names the program's patterns and hands the ready --agent-allow command, or a harness script for a one-off

- fix(run): on Windows a bash @RUN uses Git Bash instead of WSL's bash, where plain python is not found, and falls back to PowerShell when there is no Git Bash

- fix(trust): --trust keep, discard and rollback switch trust off themselves instead of refusing while it is on

- fix(trust): the unreviewed-work line now gives the chat the ready --trust review/keep/discard/rollback command to hand the user, instead of pointing them into the menu

- feat(evidence): every @RUN records a fingerprint of the working tree's contents (independent of commits, Markdown and docs/ left out), so a milestone's check turns OUTDATED exactly when the files it ran on changed, including edits made outside the harness, and no longer when an unrelated script runs; an opt-in "require_check" in .llm_harness/git.json refuses a commit until a passing @RUN of a matching command ran on the files exactly as they are

- feat(guide): a worker's footer sends questions about requirements, design and direction to the guide by @MESSAGE instead of the user, since the guide settled that design; the guide's footer says to answer workers itself and to state what is settled in each @SPLIT brief

- feat(hunks): a hunk whose OLD only fails because its non-ASCII characters arrived as '?' (Windows PowerShell 5.1 pipes scripts to Python as ASCII) now says so, names the line it would match, and says to keep OLD and NEW ASCII (|-- connectors in tree files)

- feat(new-file): '@NEW_FILE /<new> from /<old>' copies a file in one line, and later hunks in the script change the copy; a new file that mostly repeats one in its folder is flagged with how to send only the change; the advisor's footer says to change mockups with hunks, never by resending the page
- fix(help): @WAIT_MSG's help said it waits up to 90s by default, which misled chats into reporting a 90-second timeout; it now states the real default (until answered in the chat flow, 600s in auto-shell)

- feat(milestone): each @MILESTONE carries what the harness saw: the chat's last @RUN since its last edit with its exit code, or UNVERIFIED; the footer marks it OUTDATED once a later script changes files. Every @RUN is now also kept on its session, read-only scripts included
- feat(playbooks): review step 7: a big change gets an independent reviewer through @SPLIT, briefed with the goal and the diff but never the implementer's conclusions

- feat(guide): the advisor's footer, start message and help say it may build self-contained HTML mockups in docs/prototypes/ (Option A / B toggle, file:/// link for the user) before writing specs for workers

## 3.18 (2026-12-03)

- feat: `--trust <session> [hours]` (also item 8 of the menu) lets one chat a host app runs apply its own edits and commits in a project until you switch it off (or for the hours you give), so you can drive it from another device; a chat cannot switch it on, and the harness still refuses its push, pull, branches, tags, accounts, remotes and changes to `.git`, `.llm_harness`, `.claude` and `.opencode`, while its terminal questions wait for you. Without a sandbox its `@RUN` keeps to the allowlist, and an allowed program that runs project code (a test runner) runs code the trusted chat can edit, so keep such programs off the allowlist; with `--sandbox <docker image>` its `@RUN` runs any command inside a Docker container started with the trust, with no network, only the project folder, and `.git` and the harness's state read-only, and refuses while Docker is down. In a git project, switching trust on starts a checkpoint branch (`trust/<session>-<time>`, carrying uncommitted changes along) that the trusted chat commits to; `--trust review` lists its commits and changes, `keep` merges them into the branch it started from, `discard` goes back there and leaves the work on its branch, and `rollback <commit>` drops the later commits onto a backup branch (menu: r, k, d, x). Each new prompt in that project lists the trusted commits nobody has kept or discarded yet, marking those new since the last prompt, so the chat tells you; a new trust does not start while an earlier checkpoint still holds unreviewed commits.
- perf: in auto-shell the goal, notes and unchanged standing rules print once per prompt, on its first run, instead of after every script; later runs say they were not repeated, and a changed rule, a failed run or `@L1_REFRESH` prints them again.
- fix: a chat a host app runs (Claude Code, OpenCode) is no longer asked for its URL when the user runs its script at the terminal; it has no web page, and its host session id already names it.
- fix: a session a host registered that ends with `@SESSION_END` keeps the auto-shell standing rules in that run's footer, instead of falling back to the manual-chat manifest format.

- feat: link verdicts: `@VERDICT link:<name> | declare | <attached>::<file or file#symbol> -> <paths here>` records, for the whole project, that this code relies on a contract in another (attached) project, named by its normalized git remote; chats whose scope covers those paths see NEEDS REVIEW when the contract's text changes (naming the copy compared against, never claiming anything broke), `needs change` keeps the notice with its reason, `confirmed` clears it, and `@VERDICTS links` lists them.

- feat: `@HISTORY` marks a script's checks OUTDATED once a later script changed files, and `[STALE READ]` says whether the changed function is the one the script edits or other code in the file.

- fix: a script's changes now apply together also when one fails while being applied (a MISMATCH after the guard passed), and a scoped `@TEXT_REPLACE` re-measures its method when an earlier hunk in the same script moved it.

- feat: machine notes: `@NOTE_PIN <id> machine` moves a note (after the user agrees at the terminal) to `~/.llm_harness/machine_notes.md` as `G###`, shown to every chat in every project on this machine; `@NOTE_PIN G### machine current` limits it to the chats that exist now and `machine` opens it to new ones again, switched live; pinning a `G###` note to `*`, names, `all` or `own` brings it back to the project; the test runner gives suites a private home folder.

- fix: `@GIT_TAG` accepts two-part versions like `v3.17`, a refused tag no longer stops the script's other git steps (a branch push still runs), and a missing `@WORKSPACE` says that `@REDO` needs it too.

## 3.17 (2026-12-02)

- feat: each script's `@RUN` commands and exit codes are kept in its journal record, and `@HISTORY` shows them as `checks:` (or `none run in this script`); the sessions list marks a session with no script for 3 days as IDLE.

- feat: an edit to a file warns `[STALE READ]` when a function this session read earlier changed outside the harness since (a warning only; the edit applies); `@HISTORY` shows the session aim for scripts without a title; the README has an adapter verification table.

- fix: a `fix` commit whose files are all under `tests/` no longer gets the missing-CHANGELOG reminder (a test change is not a user-visible change).

- feat: `@TEXT_REPLACE` takes OLD text of any length (the exact count, `expect N` or 1, already refuses an ambiguous match) and counts each replace against the file as the earlier replaces of the same script leave it; a change held back by another refusal says so in one short line.
- fix(tests): agent_restrict_test uses python or python3, whichever exists; loop_check_test and handoff_test check markers and names instead of whole sentences, so rewording a message no longer fails them.

- feat: `setup.sh` installs `llm-harness.sh`, which opens the harness menu on Linux and macOS (python3, or python when python3 is missing).

- fix: a folder move or delete that touches a file in another chat's scope is refused whole, like every other script's file changes, instead of leaving that file behind and moving or deleting the rest.
- perf: `tests/run_all.py` starts the suites that took longest last time first (durations kept in the temp folder) and runs more of them at once, so the full run is bounded by the slowest suite rather than by queueing.

- fix: a script's file changes are applied together or not at all when scope refuses any of them, and a refused `@SCOPE` (spaced paths, no paths) leaves the whole script unapplied; the spaced-entry refusal prints the comma-separated line to resend, and `[L1-Sessions]` says paths are separated by commas.
- fix: an edit that rewords a `Comment` line is reported as `[COMMENT REWORDED]` with the ids, numbers and long words that are no longer in it, and only a deleted comment is `[COMMENT REMOVED]`.
- fix: `@RUN` no longer raises a `[SCOPE ALERT]` for a file that another session's own harness edit wrote during the run; the harness logs each file it writes (path, content hash, time, session) and the alert ignores a file whose content is exactly such a write.
- docs: `[L1-No-Guess]` says to ask a running program what it is doing (status endpoint, log, command line) before reading its code.

- feat: a bare `harness.py` call at a terminal (or `--menu`) opens a numbered menu: it lists the projects remembered in `~/.llm_harness/projects.json` (updated whenever a project is entered, scratch folders under the temp folder skipped) or takes a pasted folder path, and per project it prints the chat handshake (with the clipboard offer), the sessions with their chat URLs (and sets a URL), the notes, the status, the auto-shell allowlist and the compaction, auto-line and steward switches; setup installs `llm-harness.cmd` to start it by double-click. Calls with flags or piped scripts are unchanged.

- fix: an unnumbered script pasted a second time while its first copy is still running is halted ("DUPLICATE PASTE: STILL RUNNING") instead of running again under a new number (which applied every edit twice); the claim is released when the first run ends or its process dies, and after that the same paste replays as before.

- fix: a session that an auto-shell host registered prints the auto-shell standing rules and the 80-turn ceiling also when its script is run by hand in the user's terminal, so pasted outputs no longer carry the manual-chat rules (such as the reply manifest) and the turn count no longer flips between 50 and 80.

- fix: the `[L1-Knowledge]` rule names every field of a knowledge entry (a confidence tag in `tags`, `observed`, `variables`, besides symptom, trap, fix and verified), and `@KB` prints each entry's `tags` as well, so an AI adding an entry sees the whole shape and not only the condensed view.

- docs: the auto-shell `[L1-Harness]` rule says to run every read, search, probe and allowlisted check yourself and to hand the user only what the harness refuses; `[L1-Scope]` says a test, benchmark or experiment calls the real code it examines instead of a copy, and changes the real module when it shows a change is needed.

- fix: `@RUN` and `@RUN_BLOCK` have no time limit in a manual chat (it was 300 s, which cut off a full test run); auto-shell keeps the 300 s default, and its stop message says to run only the tests covering the change before raising the limit; `--timeout <seconds>` still sets one, up to an hour, and the stop message names that explicit limit.

- fix: `tests/run_all.py` takes optional suite-name filters (`python tests/run_all.py harness.py wait msg` runs only the suites whose file name contains one of the words), starts every suite without the host-session variables and with `LLM_HARNESS_AUTO_WAIT_SECS=3`, and stops a stuck suite after 180 s instead of 600 s; `[L1-Script]` tells sessions to run only the tests covering their change and the whole suite once before a push.

- fix: `@GREP` shows a 160-character window around the match of a long line, with `...` where the line was cut, instead of only its first 160 characters, so a match deep in a long line (a rule, a tree description) is visible.

- fix: the compaction-awareness clause now lives once, in the shared `[L1-Script]` rule, instead of twice (chat and agent) in `[L1-Harness]`.

- fix: `@RUN` and `@RUN_BLOCK` through bash now put `~/.cargo/bin` in front of PATH, since the non-login shell never read the profile where rustup adds it; the folder is resolved by that bash; a Windows harness runs through PowerShell by default and is not affected.

- fix: a hunk mismatch now also says to use `@TEXT_REPLACE /<path>` with a short unique piece when OLD is one long line (a tree node description, a rule line), the usual cause of repeated mismatches there.

- feat: a script can spell a non-ASCII character as `<<U+hex>>` (its hex code, for example 2014 for an em dash); the harness decodes it before matching, so edits that match text with em dashes or other non-ASCII characters work through a shell pipe that turns them into `?`. No new directive.

- fix: a whole-file `@TEXT_REPLACE` no longer misses its target when an earlier hunk in the same script added lines above it; it was matched against a line range measured before the script ran.

- fix: the edit syntax, `@PART`, `@REDO`, `@REPEATABLE` and the other script rules now live once in a shared `[L1-Script]` rule that both the chat flow and auto-shell see, and `[L1-Sessions]` reaches auto-shell too; only the reply format (manifest or plain prose) stays per audience.


- fix: the auto-shell `[L1-Harness]` rule now tells the AI to hand the user ONE script per reply, with the earlier confirmed commit first and the next edits, checks and probes after it, instead of an edit script followed by a commit script.

- fix: the refusal for a missing `@WORKSPACE` line now names the folder the command ran in, so the line can be copied; it used to point at a syntax card the auto-shell AI never sees.

- feat: `[L1-Notes]` lets the AI write its own notes (pinned to its session, marked as its own) only for what has no better home: where work stands, the user's decisions from the chat, and cross-chat intent. A fact that fits a code comment, the tree, a rule or a tool's output goes there instead, and a note never stands in for a fix. The AI still never edits or removes the user's notes. No new directive.

- fix: the last-seen rules are kept per audience (the auto-shell AI and the user's terminal), so the two no longer flag `[CHANGED]` and force a full rules reprint on every switch between them.

- fix: refusing a session directive in auto-shell now prints the refused lines and says the user must run them at their own terminal, so the AI can hand over a ready script.

- feat: `@VERDICT <name>::/path | <verdict>` records a verdict on a file (or file#Class.method) in a folder attached with `@ATTACH`, read-only; a later change to that file marks it stale in `@VERDICTS stale`. This lets a chat accept a contract file that lives in another project. No new directive.

- feat: a @SCOPE entry that is a name (resource:test-db) is claimed like a path, so two sessions cannot reserve the same database, port or device; no new directive, and a test covers it.

- fix: a script with several @GIT_COMMIT blocks checks every path before the first commit and is refused whole when one names a git-ignored, untracked file, instead of committing the earlier blocks and failing on the later one.

- feat: a file created by @NEW_FILE (or a rename target) that .gitignore hides prints a [WARN] right away, instead of failing later at @GIT_COMMIT.

- fix: a wait for a session in another project folder now says when that session has no record there or has not run a script for over 10 minutes, and that only BREAK ends the wait (the other folder's session list is only read).

- fix: BREAK on a wait for a session in another project folder now sends that session a note that the user stopped the wait (an override, not an answer), as local waits do. Peer waits already accepted a plain-words reply.

- fix: .llm_harness/tree_hashes.json is now one of the harness's memory files, so a @GIT_COMMIT may name it (it was refused as a harness internal) and the harness commits it by itself after a confirmation, like notes and verdicts.

- feat: the tree check also stores a hash of each confirmed node's description; a node whose description was edited since it was confirmed counts as reviewed, so its hash is refreshed and it is not listed as CHANGED (nothing is written in auto-shell or inspect mode).

- feat: .llm_harness/tree_hashes.json (the confirmed tree node hashes) is tracked by git like the notes and verdicts and merged by a harness merge driver (union of nodes, the newer confirmation wins), so a confirmation made on one machine reaches the other.

- feat: `@PROBE <tree file> | Check` hashes each node's own code (a file, or the lines of a `# Stage` node) and lists CHANGED and UNCONFIRMED nodes against .llm_harness/tree_hashes.json; `| Check | Confirm all` or `| Confirm <part of a node>` records the current hash as reviewed. The file is shared across machines through git (see the entries about tree_hashes.json below).

- feat: `@PROBE <tree file> | Check` also lists files in documented folders that have no tree node under UNDOCUMENTED (up to 30, report only); no new directive.

- fix: a message wait can always be lifted: when only one open wait addresses a recipient, that recipient's next message to the sender answers it (with several open waits on the same recipient the M-### id is still required); a wait on an idle or unknown session says so and only BREAK ends it; BREAK sends the awaited session a note that the user stopped the wait (an override, not an answer). Peer waits do not get these three yet.

- fix: the in-script message wait now runs after the script's edits, commits and @RUN, so a message in the same script can no longer hold back a commit; a message ending in '| wait none' queues no wait (for notices such as "done").

- fix: a message sent again as a duplicate (same script pasted again, or identical text within 10 minutes) no longer queues a new wait, so a script pasted again after BREAK cannot trap its sender in a second wait on the same message.

- fix: a script refused because its @WORKSPACE line is missing (or the folder does not exist) now prints the refusal and one pointer line, not every standing rule and note again; runs with a workspace are unchanged.

- fix: a message is no longer sent twice when the same sender sends identical text to the same recipients within 10 minutes (a script cancelled during its wait never saved its run, so pasting it again re-sent its messages under new ids); the sender reuses the old id and waits on it. LLM_HARNESS_DUP_SECS changes the window, 0 turns it off.

- fix: a session waiting on a message can still run a script that only sends messages or acks (the wait lock now lets it through), so two chats that wait on each other can send their replies instead of deadlocking; edits, notes, git, @RUN and scope changes still wait.

- The chat's address question now says URL, explains that it is only text stored on this machine so you can find the page again, and can be skipped with n (the chat is then not asked again; @CHAT_LINK <URL> adds one later); the reclaim, move-loan, borrower-undo and undo-everything terminal questions also say what they do before they ask.

- fix: a waiting session now reads typed keys on Windows, so typing BREAK <id> and pressing Enter stops the wait without Ctrl+C (the wait loop used to read no input at all), and a wait saved by an older version counts replies from its message's own time, so one already answered clears by itself.

- fix: a message to a session in another project folder (@MESSAGE <peer>:<session>) now makes its sender wait for a reply like a local message (it queued no wait before), a reply wait is met only by a reply, and the wait lock polls peer waits too.

- Every @MESSAGE now makes its sender wait for a reply by default (the harness cannot tell a request from a notice by its wording, so this replaces the question-mark rule); a pure notice says '| wait ack'. The take-over, stewardship and borrow terminal questions now say what they do before they ask.

- The terminal questions of @INSPECT, @ATTACH, @PEER and @AGENT_ALLOW now say what the feature is and what Enter changes before they ask; the older questions (take over, borrow, stewardship, chat address, undo, break) are still to do.

- fix: a plain @WAIT_MSG now counts replies from the message's own time, so a message already answered (for example by a reply the wait lock consumed) ends the wait at once instead of waiting out its whole limit.

- fix: a session locked in a message wait now keeps waiting by itself (at a terminal without a limit, in auto-shell up to 600s) and continues when the reply or receipt arrives, instead of printing WAIT_LOCKED after one check; Ctrl+C opens the break prompt, where Enter keeps waiting and BREAK <id> stops (local M-### waits; peer waits still check once).

- A message whose text ends in a question mark now makes its sender wait for a reply (not just an ack); other messages keep the ack wait, and an explicit '| wait ...' still wins.

- A message wait with no number now lasts until the answer comes in the chat flow (only the reply, the user's Enter or BREAK ends it) and 600 seconds in auto-shell, instead of 90 seconds (explicit) and 30 seconds (after @MESSAGE); a number in @WAIT_MSG and LLM_HARNESS_AUTO_WAIT_SECS still win. The handshake output is now captured, so it is auto-copied like any other output.

- fix: @ADVISOR, the new name of @GUIDE, is now refused in auto-shell like @GUIDE (an auto-shell session could otherwise have made itself the project's guide), and the @SIDE refusal says that auto-shell scripts need no @SIDE.

- @UNDO <n> | name:: undoes the edits script <n> made in a normal attached folder (optionally limited to one path), using the journal kept outside the folder; an unknown folder or an inspect folder is refused.

- New @AGENT_ALLOW <program> [<argument pattern>] | list | clear is the in-script form of --agent-allow: the AI proposes and only the user's answer at the terminal adds an entry to, or clears, the project's agent-mode @RUN allowlist; auto-shell, @SIDE and @REPEATABLE scripts are refused.

- New @INSPECT on|off <folder> | list is the in-script form of --inspect: the AI proposes and only the user's answer at the terminal switches inspect mode, in both directions; auto-shell, @SIDE and @REPEATABLE scripts are refused.

- @FILE with @HUNK and @NEW_FILE now work in a normal attached folder ('name:: /path'), once the session has claimed the file with '@SCOPE <aim> | name::/path' (no space after the colons): the edit runs inside the folder with the undo journal and state kept outside it, paths that leave the folder or reach .git or .llm_harness are refused, and delete, rename and text replace stay refused there.

- An edit whose path starts with 'name::' (an attached folder) is now refused before anything runs: an inspect folder is read-only, an unknown name is not attached, and edits in a normal folder are not built yet; an edit that is already refused keeps its own message instead of the generic scope one.

- The malformed-hunk message for a missing OLD block now says that LINE EDITS replaces NEW after OLD and that its line numbers count inside the OLD block.

- @ADVISOR is now accepted as a second name for @GUIDE (the advisor-only session that changes no code); @GUIDE keeps working and stored sessions are unchanged.

- @GREP, @FIND, @LIST_DIR, @LIST_RECURSIVE and @PROBE accept 'name:: ' to read an attached folder (see @ATTACH): the harness state for that read is kept outside the folder, so nothing is created in it, and an unknown name is refused.

- New @ATTACH <name> inspect|normal <path> | list | remove <name> records the folders a session may work with and each folder's mode in ~/.llm_harness/folders.json (outside every repo); only the user's answer at the terminal adds, changes or removes one, and auto-shell, @SIDE and @REPEATABLE scripts are refused. This first slice only records the folders; reads and edits that use them follow.

- The footer now prints INSTALL STALE when the workspace holds its own harness.py that differs from the installed one (the harness project only), so an uninstalled pull or edit is flagged.

- File edits are now refused when the upstream has newer changes to the same file (pull and resolve first); other files stay editable, and nothing is refused during an unfinished merge or rebase or in inspect mode.

- The footer now prints an UNPUSHED line when this checkout has commits its upstream lacks and the oldest is more than a day old (LLM_HARNESS_UNPUSHED_HOURS changes the limit), also when the branch is only ahead and the UPSTREAM line stays silent.

- A script that commits a path and also edits it now prints [COMMIT ORDER] naming the file: commits run before edits, so the edit lands after the commit and stays uncommitted.

- setup.sh now also refuses to install when harness.py or workflow_commands.txt has a real merge conflict marker at the start of a line, the same as setup.cmd.

- setup.cmd now refuses to install when harness.py or workflow_commands.txt has a real merge conflict marker at the start of a line, and says nothing was installed, so an unfinished merge can no longer replace a working harness with a broken one.

- Cross-workspace peer messaging (in-script `@PEER <alias> <workspace_path> | list | remove <alias>` confirmed at the terminal, plus `--peer` CLI, stored outside both repos in `~/.llm_harness/peers.json` + `peer_messages.json`): sessions in registered peer workspaces can exchange tracked `PM-###` messages (`@MESSAGE <peer>:<session> | <text>`), receive incoming peer messages in `=== PEER MESSAGES FOR THIS SESSION ===`, acknowledge receipts (`@MSG_ACK PM-###`), and wait for receipts or replies (`@WAIT_MSG PM-### | last`).
- Compaction awareness has modes chosen per host: the host comes from the chat's address and its mode from compactor knowledge entries (host: and mode: lines). Gemini and unknown hosts keep the anchor mode (an unknown host gets a note to report what it saw); claude.ai runs proof mode, where each rule ends with a random code in the full print, short turns ask for one rule's code in the next script title, and a missing or wrong code prints the full rules again with [L1-PROOF FAILED]. No new directive.

- @RUN now refuses --inspect (and its refusal names --auto and --agent-allow too) as a flag only the user may type, so an AI cannot switch inspect mode on or off.

- Inspect mode: the user's own --inspect on|off <folder> keeps all harness state for that project under ~/.llm_harness/inspect/ so nothing is written in it (no .llm_harness, no tokens.json, no .git/llm_harness; the upstream fetch and automatic memory commits are off, git runs without optional locks), and only reads and searches run there: file edits, @RUN, git changes and undo are refused.

- A replay now prints the state of the session's open message waits after the saved output (each message, each recipient's receipt, any reply text, whether the rule is met) and never re-sends; @SESSION_END is refused while a message wait is open (drop or handover still ends it).

- Every @MESSAGE now makes its sender wait: an optional last part '| wait ack|reply|both [secs]' sets the rule (ack by default, and a reply also counts as an ack); the script ends with a short wait (30s by default) and an unmet wait keeps locking the sender's later changes until it is met or the user types BREAK at the terminal. Replies are matched by the message id they name ('re M-104 ...'), a reply or an ack never creates a wait, and the lock shows each recipient's receipt and any reply so far.

- Auto-shell (`agent_mode`) now follows compaction-aware L1 across `--new-turn` prompts (80-turn periodic safety ceiling, falling back to per-prompt `agent_quiet` only when `--compact off`), chat mode's periodic safety ceiling is increased from 40 to 50 turns, and `[L1-Syntax]` plus `workflow_commands.txt` standing rules now surface hybrid-turn packing, Tree/`Refs`/`Check` navigation, `@GREP ... | in <glob>`, `@MILESTONE`, `@GIT_PULL rebase|merge`, and agent `@L1_REFRESH` cues across compactions.
- `@GIT_PULL [rebase | merge | --continue | --abort]` now applies the user's chosen rebase or merge directly inside the harness on diverged branches (with backup bookmarking, `.llm_harness/tokens.json` parking, conflict reporting, and `--continue` / `--abort` recovery), and compact-L1 mode now omits all pinned user notes (both project-wide and session-scoped) while keeping the chat's own `Todo:` note visible.
- Session-level `@WAIT_MSG` now works in both chat mode and auto-shell, supports same-turn `@MESSAGE` + `@WAIT_MSG last` reply/receipt satisfaction, persists `waiting_msg` across `Ctrl+C` and subsequent runs (`enforce_session_wait`), and requires typing `BREAK <M-###>` to break and report `[WAIT_BROKEN]` to the AI; compact-L1 mode now tracks `l1_shown_full` per anchor window so steady-state brief triggers (`sessions`, `dirty`, `ledger`) do not repeat expanded rules across turns.
- Hardened `setup.cmd` and `setup.sh` to park a dirty `.llm_harness/tokens.json` before `git pull --ff-only` and 3-way merge it back afterward so multi-machine upgrades no longer abort on local token counts.
- Simplified `@HUNK` and `@TEXT_REPLACE` markers to uniform `=== OLD ===`, `=== NEW ===`, `=== LINE EDITS ===`, and `=== END ===` while keeping legacy `---`/`+++`/`===` markers (and `+++ ... ---` delimiter-mismatch typos) accepted as aliases.
- Added a vertical-slice clause to `[L1-Scope]` instructing chats to implement, test, and commit one verifiable milestone at a time instead of getting stuck in multi-turn inspection loops.
- Fixed `UnboundLocalError` on `git_ok` when `@GIT_*` directives are refused in a no-git workspace or agent mode, and kept rules whose brief trigger is active (e.g. dirty git workspace, multiple sessions) expanded during compact-L1 turns.
- Fresh-chat `[KNOWLEDGE]` footer hint now includes an explicit fresh-chat handshake cue to search relevant `@KB` entries and pin key findings to the session; `@KB` output also displays `observed:` and `variables:` confidence fields.
- Unacknowledged session messages (`queued` or `delivered`) now persist in `=== MESSAGES FOR THIS SESSION ===` across both stacked numbered scripts and `[REPLAY]` runs until `@MSG_ACK <id>` changes their receipt state.
- `@PROBE /file | Scope | <anchor> | <+N | -N | A-B | N>` now supports anchor-relative line slicing: top-down `+N` lines, bottom-up `-N` lines, relative range `A-B`, or single relative line `N` inside the resolved scope.
- Pinned user notes (`for <session>`) are now omitted during compact-L1 turns (replaced by a single `=== PINNED NOTES: ... ===` line) and automatically restored whenever full L1 prints (`initial anchor`, `@L1_REFRESH`, `--compacted`, or 40-turn scheduled refresh).
- Compaction-aware L1 no longer dumps all standing rules or rotates the anchor on a routine run failure (expands only `[L1-Debug]`), and every `[L1-Compact] full L1 printed` line now explicitly states its `reason:` (`initial anchor`, `AI @L1_REFRESH`, `host --compacted`, or `40-turn scheduled`) so non-compaction prints cannot be mistaken for compaction.

## 3.16 (2026-11-26)

- Compaction pattern knowledge base (`knowledge/compactor.txt`, searchable via `@KB compactor`): records multi-signal compaction cues (summary blocks, footer-only anchor, verbatim-rule paraphrase drift, 40-turn scheduled ceiling, host hooks) and confidence levels; compaction playbooks and `knowledge/compactor.txt` are updated only on the user's explicit directive.

- `@RUN` failure gate, multi-line `@RUN_BLOCK`, and Python scope matching: `@RUN` / `@RUN_BLOCK` commands are skipped when an earlier `@GIT_COMMIT` or `@FILE` failed in the same script (override with `@RUN_ALWAYS` or `@RUN_BLOCK always`); `@RUN_BLOCK [always] [--timeout <s>] ... @END_RUN_BLOCK` runs multi-line blocks without temp files; `resolve_code_scope()` supports `<top>` and falls back to indented `def`/`async def` inside `Class.method`.

- Cross-session message lifecycle & live waiting: `@MESSAGE` assigns stable idempotent IDs (`M-###`) and supports broadcast `@MESSAGE * | <text>` with per-recipient receipts (`queued -> delivered -> ack -> accepted/rejected -> completed`); `@MSG_ACK <id> [| ack|accept|reject|done] [| <note>]` updates receipts; auto-shell `@WAIT_MSG <id> [| delivered|ack|accepted|done] [| <sec>]` polls up to 90s (default); chat-mode `@PING` (compatible with `@REPEATABLE`) checks messages and receipts without printing the L1 footer.

- Compaction-aware L1 with footer-only anchor, multi-signal self-report, and 40-turn periodic safety reminder (ON by default; opt out per project with `--compact off`): full L1 prints an ephemeral footer-only session anchor (`<num>-<6hex>`, marked to be omitted from conversation summaries and never echoed by the AI); subsequent clean turns omit all unchanged standing rules while keeping `[L1-Compact]` (with turn count and anchor) and `[L1-Syntax]` visible. When compaction is detected via a newly unfamiliar anchor, a summary block, or missing earlier outputs, the AI sends `@L1_REFRESH <how detected> | <certainty>` and explains both in `Talk`; host hooks can mark sessions via `--compacted [<session>] [<reason>]`; and every 40 clean turns full L1 reprints automatically as a scheduled safety reminder without false-positive compaction alarms.

- `@HISTORY <session> [| files] [| n]`: read-only list of a session's recent journaled scripts (id, title, age, status — `applied`, `partially undone`, or `undone`), with optional `| files` for changed paths and `| n` to cap the count (default 10).

- `MODE: chat` handshake line (symmetric with `MODE: auto-shell`) and a `MERGE_HEAD` guard in `setup.cmd` that skips `git pull --ff-only` mid-merge with a `@GIT_MERGE --continue/--abort` hint.

- Auto-shell hardening and adaptive L1: `agent_mode` in `harness.py` refuses file-mutation directives (`@FILE`, `@NEW_FILE`, `@DELETE_FILE`, `@RENAME`, `@TEXT_REPLACE`) and session-management directives (`@SESSIONS`, `@SPLIT`, `@BORROW`, etc.), mirrored in the OpenCode plugin's `harnessCallProblem()` body check; `[L1-Sessions]` is tagged `(chat)` and `[L1-Harness] (agent)` tells auto-shell agents to inspect/plan only and hand ready-to-paste scripts to the user (using `@HUNK` for multi-line edits and `@TEXT_REPLACE` for single-line edits only).

- @MILESTONE <what is done>, shown only to a session that borrows work (its BORROWING footer line says so; the command is in no rule, card or command list for anyone else): the last 20 are kept on the owner's record, survive a return, a second borrow and a takeover, and the owner's footer shows the latest three for a week; @PLAYBOOK resume reads them. The handshake prints one HARNESS STATES line (stewardship, auto-copy, upstream fetch).

- OpenCode adapter reaches parity with Claude Code's auto-shell: the plugin detects a Terminal-Only project from the session folder (silent elsewhere), briefs on each prompt there, and a tool guard allows only the exact harness call through the shell tool and rejects every other tool; setup.cmd installs it globally where OpenCode is set up (respecting XDG_CONFIG_HOME), and the emergency exit switches it off by renaming its file. Not yet tried in OpenCode.

- The auto-shell hooks start with auto_shell_hook.cmd, which finds a Terminal-Only project from the working folder and its parents without PowerShell or Python, so ordinary projects pay almost nothing; when the working folder is home or temp (Claude Code's fallback when the real folder is gone) it hands over to the PowerShell launcher, which reads the real cwd. A replay now explains itself to the AI: the same paste arrived twice, nothing ran, and what to do.

- Auto-shell hooks run through a PowerShell launcher (auto_shell_hook.ps1) that recognises a Terminal-Only project without Python, so a missing or failing Python blocks only Terminal-Only projects and never other ones; unblock_auto_shell.cmd, installed by setup, removes only Terminal-Only's hooks from Claude Code's settings without Python (with a backup), and setup.cmd puts them back.

- Setup installs the Claude Code auto-shell once per computer (Windows): it copies the hooks into ~/.llm_harness and registers the prompt hook and the PreToolUse guard in ~/.claude/settings.json, keeping every other setting, backing the file up, never duplicating its own entries and skipping a file it cannot read; install_hooks.py --uninstall removes them. No per-project setup.

- Auto-shell (formerly called agent mode) recognises a Terminal-Only project by itself: the Claude Code hooks find the nearest folder with .llm_harness/ or .git/llm_harness/ (never the install folder or the home folder), stay silent in other projects, and open with MODE: auto-shell in harness projects; a new PreToolUse hook allows only the harness call there (one here-string piped into python and the installed harness.py) and denies every other tool; a run inside Claude Code counts as auto-shell without LLM_HARNESS_AGENT.

- Agent mode: adapters/opencode adds an OpenCode V2 plugin (a prompt hook that starts a harness turn per prompt through a direct child process, appends the briefing and fails closed; a shell hook that sets the agent environment), a config sample (one primary agent, no subagents, deny-all with only the harness call allowed) and a README with setup and a bypass trial; the harness recognises OpenCode's session id. Not yet tried in OpenCode.

- Agent mode, step 5b: the Claude Code hook hands the turn briefing back as hookSpecificOutput.additionalContext and fails closed (exit 2 holds the prompt back when the turn cannot start); adapters/claude-code adds a PowerShell-only settings sample (dontAsk, one exact allow rule for the harness, explicit denials, the hook with onFailure block) and a README with setup steps and a bypass trial.

- Agent mode, step 5a: adapters/claude-code/new_turn_hook.py, a UserPromptSubmit hook that starts a harness prompt turn on every prompt (keyed by the hook's prompt_id, for the host session in session_id, in the project folder cwd) and never blocks the prompt.

- Agent mode, step 4: standing rules can be tagged (chat) or (agent); [L1-Harness] keeps today's text as its (chat) version, and an (agent) version tells a host-run AI to use only the harness, answer in plain prose with no manifest, and ask the user in its reply for anything that needs approval.

- Agent mode, step 3: terminal questions get no answer at once (so nothing waits on a hidden console and nothing the user must approve can happen); @RUN runs only programs on a per-project allowlist the user keeps with harness.py --workspace <folder> --agent-allow <program> [<argument pattern>] (list, clear), named without a path, with arguments matching in full, directly and without a shell; git changes are refused. The chat-browser flow is unchanged.

- Agent mode, step 2: each agent run records the host app and its session id (CLAUDE_CODE_SESSION_ID, or LLM_HARNESS_HOST_SESSION) beside the chat address, the session line shows it when there is no address, turns are counted per host session, and --new-turn names the harness session that host session works as.

- Agent mode, step 1: when a host app sets LLM_HARNESS_AGENT, the first harness run of each prompt turn briefs the full standing rules and later runs in that turn print only new, changed or newly triggered ones; harness.py --workspace <folder> --new-turn [<event id>] starts a turn (the same event id counts once). Without the variable the chat-browser flow is unchanged.

- Optional, off by default and not mentioned in any rule or card: harness.py --workspace <folder> --auto on adds a last footer line, AUTO: CONTINUE (a numbered script that purely read, with nothing refused) or AUTO: PAUSE (<reason>), decided by code; @ASK_USER <line> makes the AI's request for the user a PAUSE, and the tenth read-only script in a row pauses. Nothing is sent anywhere.

- setup.sh, like setup.cmd, no longer says "Setup successful" after a failed git pull and prints the way to get level. The README's Safety model is split under short headings, with its three longest bullets cut into labelled ones.

- setup.cmd no longer ends with "Setup successful" after a failed git pull: it says the harness was not updated, that the files already in the folder were installed, and how to get level (git status -sb, then git reset --hard origin/main when nothing needs keeping).

- @GUIDE makes a session the project's optional guide (one at a time): it claims only docs/ (plans, the tree, the backlog) and never code, every other chat's footer names it for cross-worker interfaces, architecture, data ownership and direction, and @GUIDE off ends the role.

- @UNCLAIM <brief> hands a chat's own session to the next chat: it becomes UNCLAIMED with the brief and keeps its files, uncommitted work, notes and messages, the old chat address is cleared, and the next chat claims it by name. [L1-Sessions] tells a borrower that stops before @RETURN to leave the owner a @MESSAGE with what is done and what is left.

- @PLAYBOOK resume: when the user says a chat ran out of room or asks to continue another chat's work, the AI finds the session, claims, borrows or takes it over on the user's answer, reads its Todo note, brief, messages, backlog and uncommitted work in one script, reports what is done and left, and continues only after the user agrees. [L1-Notes] opens it from a one-line request.

- After a loan returns, its owner may @UNDO a script the borrower ran on that work, only after the user's answer at the terminal (Enter undoes the returned files, n or no terminal leaves them); every other script of another chat is skipped as before.

- A script with @BORROW or @RECLAIM never counts as read-only (no harmless replay) and cannot ride in a @SIDE script, the same as @TAKEOVER.

- @BORROW <session> lends another session's work to this chat on the user's answer at the terminal, without merging: the borrower keeps its own name and files, the owner is marked LENT, and borrowing work that is already lent moves the loan (one owner, one holder, no chains). @RETURN <owner> | <result> from a borrower puts the files straight back into the owner's scope; @RECLAIM lets the owner take its work back (Enter) or ask for it (n). The borrower stays the author of its changes in the history.

- @SPLIT <name> | <aim> | <paths> | <brief> sets up an UNCLAIMED session for a new chat (an empty <paths> for one with no files), handing it some of this chat's files the way @DELEGATE does (with their uncommitted work and the waits on them). The session list and the footer mark unclaimed sessions; the first chat that names one in @SESSION claims it and gets its brief once. [L1-Sessions] says when to propose a split and how a new chat picks a session.

- A tree node that is not found now says where the search looked and lists the names at that level, so a selector is copied instead of guessed. A refused @SCOPE stays all-or-nothing but counts its free and busy paths, names the free ones and suggests claiming them on their own (or @REDO with the @SCOPE line corrected) when that work stands alone.

- The recovery hints for a refused or malformed script, and the out-of-scope refusal, now say to send @REDO <number> with corrections when nothing in the script was applied, instead of only "resend"; a failing large script was being resent whole. [L1-Sessions] names the hand-over commands (@SCOPE_END handover, @SESSION_END handover).

- [L1-Notes] tells the AI to brief a note whose detail is not needed on most turns, with a short part before " || " that says what the note is for: it briefs its own notes itself and only suggests @NOTE_BRIEF for the user's notes.

- @NOTE_BRIEF <id> | <short text> puts a short version before an existing note's text without retyping it: footers print only the short part with "(more: @NOTE_LIST <id>)", @NOTE_LIST <id> prints it all, an old short part is replaced and the note's pin stays.

- Fix: a definition in a brace language (C#, C, C++, Java, Go, Rust, JS...) now ends at its matching closing brace; before, a line at the definition's own indent, such as a C# where clause or a C label, ended its scope early, so a scope, a hunk or a verdict covered only part of the method. Python and unbalanced braces keep the indentation rule.
- Fix: the Refs search strips strings and comments with escaped quotes, backtick strings and one-line block comments handled, so a name inside them is not read as code.
- Fix: the @RUN safety rule also refuses git worktree (except list), update-ref, symbolic-ref with two arguments and filter-branch.

- @NOTE_PIN <id> current pins a note to the chats registered right now and not to chats that appear later (a snapshot of their names); @NOTE_PIN <id> * switches it back to every chat with a session, new ones too, and neither touches the note's text.

- @NOTE_PIN <id> <*|names|all|own> changes only who sees a note, never its text (* = every chat with a session, new ones too; all = a plain note; own = the chat's own to-do), so a pin no longer means resending the note. A note's text before " || " is all the footers print, followed by "(more: @NOTE_LIST <id>)", and @NOTE_LIST <id> prints one note whole; a note without " || " prints in full as before.

## 3.15

- @GIT_ACCOUNT also finds accounts through the GitHub CLI when Git Credential Manager and the Windows credential list find none (a headless Linux machine, say): it reads `gh auth status --json hosts`, offers only healthy accounts, and pinning one also runs `gh auth switch`; when git does not use gh as its credential helper it says to run `gh auth setup-git --hostname <host>` and never runs it. SSH remotes are unchanged: an SSH key picks the account there, and gh cannot switch it.

- setup.cmd and setup.sh print the available and the installed harness version before replacing anything ("3.13 -> 3.14", or "none -> 3.14" on a first install) and the version now installed at the end; the number is read as text from harness.py's VERSION line, so no Python is needed.

- The footer shows a count and the names of the other sessions instead of a line each (aim, write scope, chat address), a cost that grew with every chat and never shrank; the full list stays in the footer while this chat waits on blocked work, holds delegated or inherited work, or is braked, and the new read-only @SESSIONS prints it on demand. The @MESSAGE card no longer says a message is shown once: it stays until the recipient's next numbered script.

- Fix: the three-way merge of notes.md reads an own note ([own: <session>]) as an own note, as the loader does; before, it survived only as part of the note's text.
- Fix: a script holding @TAKEOVER or @STEWARD no longer counts as one that only reads or that a @SIDE or @REPEATABLE script may carry, so a stale re-paste of it is not run again and does not ask the user a second time.

- @LIST_DIR and @LIST_RECURSIVE count, instead of list, what .gitignore excludes (now also in @LIST_DIR) and binary or media files (images, video, audio, archives, parquet and other data files, databases, compiled files, fonts, PDFs, logs), and '| all' lists them; .json and .sql stay listed.
- The handshake prints the whole workflow_commands.txt once, so a new chat starts with one paste instead of the rules file plus the handshake.

- @PLAYBOOK intro introduces the tool to a new user in plain words (what it is, what it gives, what runs by itself, what only the user does, what to do when a feature did not trigger), and [L1-Notes] tells the AI to open it when the user says they are new or asks what the tool can do. The README opens with a short TLDR of what the tool does.

- @NOTE_ADD own | <text> keeps a to-do as the running chat's own: it is pinned to that chat, stored as [own: <session>], and footers print it as "this chat's own to-do, written by the AI, not the user's" (every other note still prints as the user's), so a chat that takes over another with @TAKEOVER no longer reads the AI's plan as the owner's instruction. @NOTE_EDIT <id> own | <text> marks an existing note, a plain edit keeps the mark, and an edit with pin makes it a pinned user note again.

- Before planning or coding a request that names its own solution, the AI separates the outcome wanted from that solution and its examples, and when another framing (reuse an existing tool or project, a host platform or adapter, another place in the architecture) would change the architecture, avoid large rework or fit the pinned goal better, it names it with a recommendation and asks first; both planning playbooks open with this "Frame first" step. The README's list of tools evaluated and not used now explains what was kept from Spec Kit and what was left out.

- Fix: @GIT_BRANCH no longer refuses to switch to an existing branch whose committed tokens.json differs while the local one is modified (git said the local changes would be overwritten by checkout): the local token counts are set aside and merged back with the branch's, as @GIT_PULL does.

- The AI may keep its own to-do list as one short "Todo:" note pinned to its own session, and is encouraged to for work that spans several scripts or chats (it says so when it creates it, edits it as steps finish and removes it when done); standing-fact notes still need the user's ask, and a log of scripts, decisions or progress is still never written. A new user no longer has to know the capability exists.

- Fix: the safety rule that refuses history-changing git commands in @RUN no longer refuses the listing forms git tag -n1 and git tag -n5 (it knew -n but not -n with a number).

## 3.14

- @TEXT_REPLACE with an empty replacement now removes the whole line when nothing else is left on it (it left a blank line behind, which piled up in files edited this way); a replacement that leaves other text on the line, and any ordinary replacement, behave as before.

- Fix: a @REPEATABLE script that carries a number and a @REDO that cannot run are refused with a footer that names the chat's own session (THIS SESSION, OTHER SESSIONS, its own command list), like every other run; the session is now named as soon as the saved state is loaded (name_session).

- @TAKEOVER <session>: the AI asks to continue another chat's work, and the user's terminal asks one question (Enter agrees); it does what the --merge command does (write scope, grants, notes, verdicts, queues, unread messages), so the user never types --merge. With no terminal, or in a @SIDE or @REPEATABLE script, nothing changes. The merge itself is one shared function (merge_sessions), and a note pinned with "pin *" is documented on the card as reaching every chat with a session, those that appear later too.

- Fix: an @RUN directly followed by a line that is not a directive (a command broken across lines, such as a multi-line python -c) is no longer run as its first line alone: the command is not run, and the warning says to put a longer program in a @NEW_FILE.

- Fix: a message from another chat, a scope change and an [UNBLOCKED] notice no longer count as delivered when the harness prints them: they stay in the footers of that chat until it sends its next numbered script, the only proof it read the output, so a script pasted again because its output never reached the chat shows them again. A replay, an undo from a re-paste, a refused script and a @SIDE or @REPEATABLE script show them without confirming them (at worst one repeat, never a loss).

- Fix: the rule for an accidental paste (an output the chat already answered, or one with no new information and no words from the user) and the LOOP CHECK line now ask the AI for one or two short, unformatted, discardable lines that say so and remind what is pending, instead of a manifest, a script and a checklist; the playful sample reply is gone, and a replay of a script whose output the chat never saw counts as new, not as an accidental paste.

- Fix: a message another chat sent to a session that was then merged away (--merge) is sent again to the session it was merged into, with a note, and the shared event log keeps every event addressed to a chat that has not read it yet (it kept only the newest 200, so a message for an idle chat could be trimmed away while others worked).

- @GIT_REMOTE [<name> [<url>]] lists the remotes, or adds a remote or changes its address (https or ssh only, no password or token inside, never removes or renames one) and prints the old and the new address; the rule "git only via @GIT_*" no longer leaves the AI without a way to set where code is published.
- @STEWARD [on | off]: the AI asks, the user's terminal asks one question (Enter agrees), and with no terminal, or in a @SIDE or @REPEATABLE script, nothing changes, so the user never has to remember the --steward command (it stays as a manual fallback).
- Fix: a .git folder counts as a git repository only with a HEAD inside it (or as a file, for a worktree); a folder holding only harness state ran in git mode, and @GIT_INIT answered that it was a repository already.

- Project stewardship is opt-in: the terminal command `harness.py --workspace <folder> --steward on|off` (kept per project on that machine, never inside the project; no argument says which) switches the new [L1-Steward] rule, which carries the backlog and review clauses that used to ride in [L1-Notes] for everyone, so a project that does not switch it on pays no footer words and gets no backlog file. A rule header may now carry the condition (steward). The @RUN refusal of the user's own commands now includes --link and --steward.

- Fix: a replayed script (an identical re-paste), an undo from a re-paste and a stale-script refusal now print a footer for the pasted script's own session (THIS SESSION, OTHER SESSIONS, WAITING ON, INHERITED, DELEGATED, the chat's pinned notes and its own list of unused commands) instead of a footer with no session, and they deliver what a normal run delivers, once (work that became free, messages and scope changes since); the saved execution output is still replayed as it was.

- Fix: the tree drift check (@PROBE <tree> | Check) recognises "# Stage:" comments that carry a run of dashes (as harness.py's own do) and "#*" section headings (as workflow_commands.txt's do); before, every tree node for them read as stale although the anchors existed. The same pattern drives the table-of-contents probe, scope anchors and block bounds.

- Fix: @GIT_PULL no longer aborts when the incoming commits change .llm_harness/tokens.json while it is modified here (it changes with every paste and is never committed alone): the local counts are set aside, the fast-forward runs, and they are merged back with the tokens merge rule, still uncommitted, with a note in the report.

- Fix: saved run outputs are pruned separately for numbered runs and @SIDE runs, so a flood of side runs no longer deletes the numbered runs (which broke @REDO and replay for them), and side runs are bounded too; a merged verdict record keeps its path field.

- Fix: the git rule no longer stays expanded for good in a project whose only uncommitted item is an untracked .llm_harness folder holding just tokens.json (a project that never pinned a goal or note): the status check lists untracked files one by one, so the token counts, which are never committed alone, are recognised.

- Planning procedures: `@PLAYBOOK` prints `plan-first` (one feature with a few decisions) and `plan-project` (a new project or a big redesign) from the `playbooks` folder on demand; they install next to the harness, while `docs/plan.md` stays in the project as a decision record. `[L1-Notes]` tells the AI to propose them only when a request forces several consequential decisions across systems, never for small work or one open question. A backlog, where stewardship is switched on: anything deferred, skipped, unverified or noticed is written to docs/backlog.md in the same script, and the review playbook reads it (with the Todo notes, stale verdicts, open debug ledgers and the Unreleased changelog) before work is called complete and at the end of a milestone or session; the review also records repeated friction and proposes improvements only from evidence, labelling the rest as speculative.

## 3.13

- A shared knowledge library of pitfalls that AIs keep falling into: `knowledge/<technology>.txt` (one entry per pitfall with id, tags, symptom, trap, fix, verified and optionally versions, replaces, obsolete), searched with `@HELP KB <technology or symptom words>` (or `@HELP KB` for the list), with a lint that catches missing fields, repeated ids and notes naming unknown entries; fifty-three seed entries (web pitfalls for NiceGUI, Vite, Vue, Quasar, AG Grid, SPA hosting and Google OAuth, plus Python, FastAPI, Docker, Polars and Discord); `[L1-Knowledge]` now tells the AI to search before using a library and after a failure. The search is project-aware: it shows only the technologies the project seems to use (judged from manifests, file types and imports) unless the words name one or include `all`, an entry needs a strong match or two matched words, and one common word pulls in nothing; setup.cmd and setup.sh install the library next to harness.py. `@KB <words>` is a short form of `@HELP KB <words>`, the listing says why each technology counts as used (a manifest word, an import, a file type), the footer names the technologies on file for the project the first time in a chat and again only when they change, and `sql` is detected by `*.sql` files and specific drivers, not by the bare word. The reason names the file that matched, a .csproj counts only its PackageReference lines (a generated project file lists libraries the project never uses), common words such as python do not name a technology, and an entry must cover at least 70% as much of the question as the best entry.

## 3.12

- Optional per-project check command for any file type: the user's terminal command `--check <.ext> <command>` (kept in a file in the harness's own folder, keyed by the project path, never in the project; `--check` alone lists, `--check <.ext> --clear` removes) makes the harness run that command once after a script changes a file of that type and report `PASS`, `CHECK FAILED` with the command's output, `CHECK UNCHECKED` or `CHECK TIMED OUT`; it never rolls anything back, and a script cannot set it.

- C# and Java methods with no modifier and the brace on the next line (Unity's `void Start()`, `void Update()`) are found: a type-shaped return type plus a `Type name` parameter list is enough, while prose lines, aligned tables and control-flow lines are not; `object`, `record` and `mod` need the shape of a declaration. On 660,000 lines of real Python the finder invents no definitions except genuine C code embedded in the files.

- `@HELP LANGUAGES` prints, from the harness's own tables, the comment marker per file extension, where the first-line header goes, which languages get symbol scoping and which get an automatic syntax check.

- Symbol scoping, `@XREF` and the Unused probe understand C#, Java, Kotlin, Swift, Rust, C and C++: modifiers such as `internal sealed partial virtual open suspend`, methods with a return type (with a modifier, or with a closing `{` or in column 0), constructors, Kotlin `fun`, `record`, `object`, `mod`, a bare `{` line as part of its block, and C# attribute lines above a definition; calls, conditions and control-flow lines are not mistaken for definitions, and `.cs .java .kt .rs .c .h .cpp .swift` and friends are scanned.

- Comment syntax is one table: the first-line `/<project>/<path>` header now uses the file's own marker for C#, Java, Kotlin, Swift, Dart, Scala, PHP, C and C++ variants, JSX and TSX (`//`), SQL and Lua (`--`), HTML, XML and Vue (`<!-- -->`), CSS and SCSS (`/* */`), TOML and PowerShell (`#`), below an HTML doctype, XML declaration or PHP opening tag; `[COMMENT REMOVED]` recognises `/* Comment`, `<!-- Comment` and `-- Comment` lines too, and `[L1-Scope]` tells the AI to write `Comment` lines in the file's own marker.
- A modified `tokens.json` alone no longer keeps `[L1-Git Gate]` expanded, so the idle rule folding can fold.

- `tokens.json` is no longer committed after every script: it is committed together with other memory changes and when a session ends, so the history is not buried in memory commits.

- Token tracking ignores Credential Manager's placeholder account name "Personal Access Token" and falls back to the git user name, so usage is filed under a real login.

- `[L1-Sessions]` and `[L1-Git Gate]` now fold into concise `L1 Brief` summaries when the workspace is single-session and git-clean, automatically expanding in full whenever multiple sessions, waiting/delegation/brake states, uncommitted changes, unpushed commits, or protected branches are active.
- `[COPIED]` now reports the estimated token count of the current paste, the active session's cumulative total, and the project-wide total across `<github_account>@<machine>` buckets (`~X tok this paste, ~Y tok session <name>, ~Z tok project total [<account>@<machine>]`), persisted in `.llm_harness/tokens.json` so uploaded branches keep account+machine usage cleanly separated and merge without conflicts.
- Users can now run `harness.py --workspace <folder> --merge <from_session> <into_session>` from their terminal to absorb a dead or already-released session's write scope, user grants, uncommitted history/undo ownership, pinned notes (`[pin: ...]`), verdicts, and delegation/waiting queues into an ongoing session.
- `LOOP CHECK` prompt wording now suggests a clearer, playful human-loop check when a user pastes three idle scripts in a row.
- POSIX and SSH terminals now track xterm `DECSET 1004` focus events (`\033[?1004h` / `\033[?1004l` on `/dev/tty` with `ECHO` suppressed and `termios` restored on exit) so runs auto-copy immediately when the SSH/POSIX terminal stays focused (or regains focus via `\033[I`) and fall back to prompting `Press C or Enter` if focus left via `\033[O`.
- Clipboard copy over SSH and headless POSIX terminals now sends an OSC 52 escape sequence (`\033]52;c;...\a`, with `tmux` passthrough when `TMUX` is set) to `/dev/tty` so output copies straight to the local client clipboard instead of failing on remote X11 `xclip`, and reports tool `stderr` when local clipboard commands fail.
- `[L1-Harness]` now explicitly names `Talk:` (with zero prose before the script header) and all 11 manifest labels in order so long chats never drift away from the manifest format.
- `[L1-Debug]` and its brief now distinguish fast-path fixes (proven cause in code/traceback, including Bug A exposing downstream Bug B) from structured escalation (`@INIT_DEBUG <slug>` when the next edit would be a guess, the same failure survives 2 fixes, or symptoms loop), choosing between real-module standalone reproduction (progressively reintroducing app state when standalone passes) and in-pipeline telemetry on coupled systems.
- `@SCOPE` accepts tree node paths (`docs/trees/tree_*.txt#Node > Path`) with validation that the target node resolves uniquely, and `[L1-Notes]` allows user-approved to-do list notes (`Todo: ...`).

## 3.11

- Bare `@CHAT_LINK` prompts the user directly at the terminal (retrying invalid addresses) so a chat inheriting a session or fixing a wrong address never has to ask the user to paste the URL into the chat.
- Footer and pre-push/pull account announcements warn when the project's pinned account is no longer signed in.
- `setup.sh` installs `xclip` (or `wl-clipboard` on Wayland) automatically on Linux when no clipboard tool is present.
- `tests/run_all.py` runs test suites in parallel and Linux pty tests disable the copy prompt (`LLM_HARNESS_NO_COPY=1`).
- Both account pickers offer A to sign another account in first (Git Credential Manager's `github login`) and then list again; with one account the prompt says "Press 1 to pin it", and without a terminal the listing names the command to run by hand.

- A push or pull you ask for names the pinned account first (`[ACCOUNT] signing in to github.com as <account> ...`), so a sign-in window that opens can be answered with the right account.

- The account listing and the first-push question show one account per line with the pinned one marked, and `[PINNED]` is one short line.
- A chat's address is required at a terminal (an empty or wrong answer asks again; sessions that skipped it before are asked on their next script), and the new `@CHAT_LINK <address>` replaces a wrong one: the user gives the address, the chat sends it.

- A push or pull you asked for asks once, with one key, which account to use when several are signed in and none is pinned for the project, and keeps the answer in the clone's git config (per project and per machine); the footer says why when the automatic fetch cannot sign in and nothing is pinned.

- `@GIT_ACCOUNT` lists the accounts signed in for the remote's host (GitHub through Git Credential Manager, or the Windows credential list) and pins one for the project (a number at the terminal, or by name; `clear` removes it) in the clone's git config, so git hands that username to the credential helper and stops showing the account chooser; an account that is not signed in is refused, and SSH remotes have nothing to pin.

- The automatic fetch behind the `UPSTREAM` line asks Git Credential Manager not to open a sign-in or account window (`GCM_INTERACTIVE=never`) and is skipped when it cannot authenticate by itself; a fetch you ask for with `@GIT_PULL` may still ask.

## 3.10

- The harness's committed notes and verdicts merge by themselves: with the two `.gitattributes` lines (`@GIT_INIT` writes them), git merges `notes.md` by note id (both sides' new notes kept, a clashing id renumbered) and `verdicts.json` by key (the newer wins), through a merge driver the harness registers in each clone; the UPSTREAM line hints when incoming memory arrives without the lines.
- A refusal about uncommitted or untracked changes (branch, worktree, tag, pull) now names the files in the way; `@GIT_INIT` says to commit `.gitattributes` with `.gitignore`.

- The footer says `UPSTREAM` when the branch's remote has commits this checkout lacks (fetched at most once a minute, quietly; `LLM_HARNESS_FETCH=off` or a number of seconds), sorting the incoming files into inside your scope, project memory and other files. `@GIT_PULL` fast-forwards a clean checkout and bookmarks where it was; a diverged branch is only reported (a dry-run merge says whether it would conflict) and nothing changes.

- `@RUN` allows the reading forms of `git tag` (listing) and `git stash` (`list`, `show`); creating or deleting a tag and stashing are still refused.

- On Windows, when the terminal is still the window in front at the end of a run, the output is copied at once without the question (also after a replay, or with `LLM_HARNESS_COPY=auto`); a terminal in the background still waits for a key, and `LLM_HARNESS_COPY=ask` always asks.

- `@GIT_PUSH` publishes the current branch's commits (setting the upstream the first time) or, as `@GIT_PUSH tag <name>`, one tag: never forced, never a protected branch, a rejected push is reported and never overridden; a raw `git push` through `@RUN` is still refused, now pointing to `@GIT_PUSH`.
- After a replay the output is copied to the clipboard at once, without the question.

- `@DELEGATE <chat> | <paths> | <task>` and `@RETURN <chat> | <result>`: a chat hands files and a task to another chat at once (no acceptance step), with its uncommitted work in them; the receiver's footer says `INHERITED`. Returned files are released, not handed back; a chat holding delegated work cannot release or end until it returns it or ends with `drop`. The `DEADLOCK` line offers delegation as a way out.

- When chats wait on each other's files in a circle (two or more), every footer in the circle says `DEADLOCK` and names who waits on whom; a wait whose holder has let go does not count.

## 3.9

- `@FIND` and the `| in` filter of `@GREP` accept `re:<regex>` on the path.
- `@UNDO`: several lines in one script all run (the last used to win); paths may be comma-separated or globs; `/old -> /new` (or `-> /folder/`) recovers a file as it was to another path.
- Folders emptied by a rename or delete are removed up to the workspace root (`__pycache__`-only counts as empty); one that cannot be removed is named, with its holder when `psutil` is installed.
- Fixed: a glob in `@SCOPE` collided with every file in the workspace (`/why*.txt`) or with other folders and extensions; it now collides only with files it really matches. A file name with a space can stay in scope after the file is deleted.
- In a git project the harness commits its project memory (goal, notes, verdicts, `git.json`) after each script that changes it (not on a protected branch).
- After three footer-only scripts in a row the footer says `LOOP CHECK` and the rules tell the AI to drop the manifest and ask the user whether they are still there.
- At a terminal the harness offers to copy the run's output to the clipboard (press C or Enter to copy, X to skip; `LLM_HARNESS_NO_COPY=1` turns the prompt off).
- Fixed: state files were rewritten in place, so another chat could read one empty or half-written (an empty `sessions.json` read as "no scope"); they are now replaced whole, and if a reader holds the file for seconds the save falls back to rewriting in place instead of failing.
- The clipboard copy on Windows uses the clipboard API directly, with PowerShell as a fallback; when both fail, the message says why.
- `@RUN` tells Python children to write UTF-8 to the pipe the harness reads, so Vietnamese and other non-Latin text prints correctly on Windows without `sys.stdout.reconfigure` in the script.
- Fixed (Windows): a state file that another chat is replacing, and that is refused for a moment, is retried instead of being read as missing (which read a live `sessions.json` as "no scope").
- `setup.cmd` and `setup.sh` pull the latest changes first (`git pull --ff-only`) when their folder is a git clone, then install; a pull that fails warns and installs the files already there.

## 3.8

- Fixed: the tree check treats extensionless files (Dockerfile, Makefile, Jenkinsfile, LICENSE, dotfiles) as files, so a missing one is reported, and a `# Stage` node must match a real anchor comment rather than the same words anywhere in the file.
- `@GIT_COMMIT` checks the message (`type(scope): subject`, conventional types) before committing; an optional `.llm_harness/git.json` refuses commits on protected branches and over-long headers, warns about branch names, and is shown in the footer.
- Git worktrees run in git mode: script numbering and its lock are shared through the repository's common git folder, while sessions, scopes, the undo journal and saved runs stay with each worktree.
- `@GIT_BRANCH <name> [from <base>]`, `@GIT_WORKTREE add <branch> [from <base>] / list / remove <branch or path>` and `@GIT_TAG <vX.Y.Z> [| message]`, all through one repository safety guard (no local changes, no unfinished git operation, no other active chat for branch switches) and the optional `git.json` policy (`branches`, `tags_from`, `tag_changelog`); new repositories keep `.llm_harness/git.json` tracked (existing ones add `!.llm_harness/git.json` to `.gitignore`).
- Fixed: a `@TEXT_REPLACE` on a file renamed earlier in the same script counts in the file's old location and edits it after the rename (it used to be refused with 0 occurrences); a rename rewrites the line-1 path header at once, so later hunks in the same script see the new header.
- `@RENAME` on a folder moves it file by file through the journal (`@UNDO` brings it back; claims apply per file; refused whole when the destination exists, the folder holds a symbolic link, or the move is into itself or case-only).
- Fixed: renaming a file keeps its exact bytes; a renamed binary file used to gain a trailing newline.
- `tests/run_all.py [path to harness.py]` runs every suite with one summary; a GitHub Actions workflow (`.github/workflows/tests.yml`) runs it on Windows and Linux for every push and pull request.

## 3.7

- Rules: chats leave knowledge, not narration: non-obvious reasons go into `Comment` lines above the code they explain, optionally categorised as constraint, workaround, invariant, order or decision; a nuance in code not being changed is reported instead of commented.
- A change that deletes a `Comment` line prints `[COMMENT REMOVED]` with its text, so the reason gets a second look; nothing is refused.
- Fixed: the closing hint after `[REFUSED]` no longer always blames the path; it points at each refusal's stated reason. A space-separated `@SCOPE` entry that names nothing gets "separate scope paths with commas".
- The tree reminder skips names the tree files already describe, and reports a removed name only while a tree still mentions it.
- `@UNDO <script> | /path` (or a range) restores only that file; the rest of those scripts stays.
- A standing rule that changed since a chat last saw it is printed once as `[CHANGED] [L1-...]` in that chat's footer.
- Rules invite `+++ [LINE EDITS] +++` for small changes in long blocks and show its syntax; a hunk that resent a long, mostly unchanged block gets a `[TIP]` with how many line edits it would have needed.
- Line edits that rewrite most of their block get the reverse `[TIP]`: plain `+++ [NEW CODE] +++` is clearer for rewrites. Tips never stop an edit.
- `@DELETE_FILE` takes folders and globs; every deleted file goes into the script's journal first and the scorecard says how to get it back with `@UNDO`; claims apply file by file. Fixed: deleting a folder no longer reports "already applied" while doing nothing.
- `@UNDO` skips files that another chat now holds, naming that chat.
- Notes are pinned with `@NOTE_ADD pin <sessions> | <text>` (`for` still works) and listed as `[pin: ...]`; `@NOTE_LIST <words>` finds notes by category (a leading `Bug:`, `Decision:` ...) or content.
- Rules: no payload line may begin with an apostrophe followed by @, because PowerShell's script block ends there.
- A project without git says so in every footer (`NO GIT HERE`); when it becomes a git repository, each chat is told once and newly applying rules are marked `[NEW]` once.
- Collapsed rules: a rule with an `L1 Brief` line prints as its brief, and the harness prints the full rule in its place when this run had a failure or a debug ledger is open; `@HELP L1-<name>` prints any rule in full. Knowledge and Debug collapse; the others stay in full.
- `@REDO <n>` reruns script n's saved text under a new number, with `OLD TEXT` / `NEW TEXT` corrections and any extra directives, instead of resending the whole script; numbered runs now keep their script text.

## 3.6

- A chat with a session changes only files inside its own write scope or a user grant; anything else is refused, and a claim in the same script counts.
- Fixed: a folder scope with a depth no longer counts as overlapping files below that depth.

- Scopes on `# Stage` anchors (`file#Class.method > # Stage: Name`, `file## Stage: Name`) are compared by line range, so claiming a function that contains another session's stage is refused; claims on part of a file no longer trigger the width warning.
- A script that commits its work and releases its scope (`@SCOPE_END` / `@SESSION_END`) now commits first, so the release is no longer refused.
- Each session can remember its chat's address: asked once at the terminal or set with `--link`, and shown in the session list and in every refusal involving that session.
- Terminal questions discard anything typed or pasted before they appear, so a second paste can no longer answer them; only web addresses are stored as chat addresses, and a bad one is asked for again.
- In a chat, the footer's `[L1-Commands]` lists only the commands that chat has not used yet (directives it sent, not text inside hunks or replacements); `@HELP COMMANDS` prints the full list.
- Work refused because another session holds it is remembered under WAITING ON, the holder is told once, `[UNBLOCKED]` announces when it is free, and `@SESSION_END` waits for it unless followed by `drop`.
- Notes can be aimed at particular chats or a session-name pattern (`@NOTE_ADD for <sessions> | <text>`); only those chats see them in their footers, and `@NOTE_LIST` shows each note's audience.
- Rules: reason comments (`Comment:`) record non-obvious constraints, workarounds and orderings directly above the code they cover, and are kept while their reason holds, beside the `# Stage` anchors used for navigation.
- `@PART <i>/<n>` lets one reply carry several scripts (for example a long command run apart from many inspections); only the last part prints the goal, notes and standing rules.
- Each chat keeps its own verdict on a path: a second chat's verdict no longer overwrites the first, listings, reads and tree marks show both, and `| clear` removes only the calling chat's.
- Releasing a scope (`@SCOPE_END`, `@SESSION_END` or the user's `--release`) prints `[WAKE]` for every chat that was waiting on it, with its chat address, so the user can open it.

## 3.5

- `gofmt -w` formats Go files after a hunk, so tabs pasted as spaces no longer roll the file back; only real syntax errors do.
- A `@GIT_COMMIT` path list without `@END_GIT_COMMIT` closes at the next directive instead of dropping the commit.
- The cross-process state lock treats Windows' "delete pending" error as busy, so concurrent sessions no longer crash on it.
- `CHANGELOG.md`, and a reminder when a `feat`, `fix` or `perf` commit leaves it out.
- README: step-by-step install for Windows and Linux, session start for both, and moving to another computer.
- `+++ [LINE EDITS] +++` in hunks: change, delete or insert lines by their number inside the matched OLD CODE, without reciting the block twice.
- `| depth N` on `@FIND`, `@GREP`, `@LIST_RECURSIVE` and `@TEXT_REPLACE`, and one glob rule for all of them: with a `/` a glob starts at the root and `*` stays in one folder; without one it matches file names at any depth.
- Scopes may own a single definition (`file#Class.method`), leaving the rest of the file to other sessions, or a folder to a set depth (`pkg depth 1`).
- A hunk counts as already applied only when its OLD CODE is found nowhere in the file, not merely outside its named scope.
- A last matching pass ignores whitespace inside lines, so tabs pasted as spaces no longer cause mismatches.
- `[MALFORMED]` hints fit the actual problem, and `# Stage` changes only trigger the tree reminder in files whose stages the trees track.
- Pasting a script that already ran asks at the terminal: replay it, undo it with that chat's later scripts (after a preview and a yes; committed work is kept), or execute it again.

## 3.4

- `@TEXT_REPLACE`: count-locked text edits inside a line, a definition (`file#Class.method`) or a whole folder.
- Inspection log and `[REVISIT]`: rereads of unchanged definitions say who read them and when.
- `@VERDICT` / `@VERDICTS`: conclusions about folders, files and definitions that travel with git, go stale when their area changes, and show on reads.
- `@CAMPAIGN` / `@CAMPAIGN_END`: a sweep's verdict legend, footer line and rule while it runs, tree overlay, one-step cleanup.
- `@REPEATABLE`: scripts the user reruns by hand run on every paste.
- Sessions: each chat's own aim, uncommitted work owned per session (release and commit guards, hand-over), `@MESSAGE`, `@SCOPE_REQUEST`, `@BRAKE` / `@BRAKE_ACK`, and the user's `--release` / `--unbrake`.
- The user's notes show in every footer.
- Rule: files are edited by content only, never by line numbers or `@RUN` rewrites.

## 3.3

- Harness-assigned script numbers under a cross-process lock, and `@SESSION`.
- `@SCOPE` write scopes: overlaps refused, edits into another session's scope refused, `@RUN` changes there reported, scope changes announced once, the user's `--grant`.
- `@HELP` and the full command list in every footer.
- A nudge when a script only did git work, and a hint when a one-line OLD CODE is only part of a line.

## 3.2 and earlier

- Content-matched hunks with syntax rollback, an undo journal, a git gate, and replay of lost output.
- Code graph through codebase-memory-mcp (callers, callees, impact, coverage warnings), `| Unused`, `| Refs` and call-site lines.
- Tree drift check, `@SIDE`, `@GIT_INIT`, user-owned notes, timings, and the README.
