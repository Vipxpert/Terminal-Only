# Handoff: the roles work, for the next machine (2026-12-22)

Why this file: chats in auto-shell may not send @UNCLAIM (only the owner may, at a terminal), and prefetch, role, duty and the team record do not travel through git. So each session's brief is kept here. The three worker briefs were written by the workers themselves and are copied as they sent them. Delete this file when the work is on main.

## Start here

1. Branch: cli-redesign. It holds the engine part (4a2f45d), the page part (501cfd4, unfinished and untested) and the role tests (1cd5b33, not run yet). None of it is on main.
2. Read this file, docs/specs/team-and-roles.md section 1b and the top of docs/backlog.md.
3. Propose the team below to the owner with @TEAM propose; it needs the owner's approval on this machine. Give each worker its brief from this file as its first message, with its first reads as a @PREFETCH block.

## Leader: cli-redesign

Role: leader of this work; holds harness-core, workflow_commands.txt, the spec, the backlog, CHANGELOG and the tree, and does the merges.
Decisions (owner): worker, advisor and leader are basic privileges that any session mixes, and an advisor may draft a prototype. What matters is the role: what it delivers and that it ends correctly. Nothing is blocked by a role's name. The page shows and filters by role first. A user request that arrives mid-work is queued and does not interrupt. A finished feature goes to main before the next one starts.
Done: @DUTY with its states (owes, working, waiting, delivered, handed, ended), refusal of new claims after handed or ended, job and job_hint on the record. Crate tests 422 passed and the Windows check passed on 4a2f45d, before the page and test branches were merged.
Left, in this order:
1. Finish the page and the tests from the briefs below. scopes_test fails 2 of 13 on 4a2f45d; the missing 'etl scope released' line is unexplained, so nothing goes to main before its cause is known.
2. Merge origin/main (it touches docs/trees/tree_master.txt), run the suites, bring the work to main, install.
3. Carry prefetch, role, duty and the team through git, and give a worker in auto-shell a way to hand its own session over.
4. desk-flow, if the owner approves it: the five points are in docs/backlog.md.
5. Rename .llm_harness to .terminal-only, the rest: the move findings in storage.rs (add the new-name line beside each old one only if absent; use the common git dir for a worktree's info/exclude; skip symlinked .gitignore and .gitattributes), message texts that still name .llm_harness, wire the move, and MOVE_ON last.
6. Queue: warn when another branch is ahead on a file being read; an install from an unmerged branch says so; typed exits such as not A and not (B or C); message bubble state on the page; a permanent test for @MORE runs; unused-Result warnings; tree sync of r3/mod.rs.
Owner's checks: the page in a real browser.

## Team

| Session | Role | Files | Approved |
|---|---|---|---|
| cli-redesign | Leader | harness-core, rules, spec, merges | yes, roles-end |
| page-ui-dev | UI developer | harness-desk/src/ui.html, web.rs | yes, roles-end |
| rename-qa | QA | tests/** | yes, roles-end |
| rust-direct | Developer | r2/desk*.rs, r3/review.rs, r3/keep.rs, r4b/install.rs | no, desk-flow is only proposed |

One heavy build or test suite at a time on one machine; one review per finished feature.

## page-ui-dev, in its own words

Role: UI developer. Branch: swarm/cli-redesign/page-ui-dev, last commit 501cfd4 (WIP).

Decisions: a card leads with its role (job), then duty.owes and duty.state (a job with no duty = working; neither = state unknown); 'no role yet' plus job_hint as a suggestion, never as the role; colour from a hash of the role name (no copy of the role list on the page); privileges are small chips; filters go Role, State (one-click Waiting for me = duty waiting or a script waiting for y), Privilege, Activity, and the Lens filter is gone; a dotted hand-over line runs to duty.to; a role is set only through --session-role (POST /api/sessions/job -> set_session_job -> run_engine_command), never by writing the record; duty.accepted shows as 'reported by the chat'; no edits to CHANGELOG.md, harness-core, contracts or prototypes.

Done: server half tested 49/49; page half in ui.html written but untested.

Left: 1) @GIT_MERGE 4a2f45d; 2) add a result field to UiDuty and read it in read_duty, then show duty.result and accepted as 'reported by the chat (not confirmed)' in roleHeadHtml's state title; 3) Set role suggestions from engine::r3 l1_duties and l1_lenses through the server, replacing jobListOpts; 4) cargo test --manifest-path rust/Cargo.toml -p harness-desk (about 15 minutes after a merge) and python3 tests/web_console_test.py, then commit as feat(desk); 5) the UI advisor replay, the spec's first slice; 6) report what needs a browser: card heights, wrapping, the hand-over line, the filters, Set role; positions, previews and the sidebar keep working.

First reads:
- @PROBE /docs/specs/team-and-roles.md | Lines | 13-50
- @GREP /function roleHeadHtml | function privHtml | function jobAndDutyFilters | function dutyState | sess-job-save | tf-me | hand-edge/ | in rust/crates/harness-desk/src/ui.html
- @GREP /struct UiDuty | fn read_duty | fn session_job_words | fn set_session_job | "\/api\/sessions\/job" | fn a_card_reads_role_duty_and_hint/ | in rust/crates/harness-desk/src/web.rs

## rename-qa, in its own words

Role: QA. Branch: swarm/cli-redesign/rename-qa, last commit 1cd5b33.

Decisions: tests come from docs/specs/team-and-roles.md 1b, never bent to the engine; failures go to cli-redesign with their output; suites run one at a time; edit only tests/.

Done: tests/role_duty_test.py (a7f4e4a, 1cd5b33), not yet run against 4a2f45d.

Left: 1) owner_sets_role edits sessions.json: call the harness with --workspace <proj> --session-role <name> <role> instead, as role_kernel_test.py does; 2) @GIT_MERGE 4a2f45d, build, sh tools/rust_suite.sh role_duty, report output; 3) scopes_test 'after A releases its scope, B may edit there': missing 'etl scope released' line, run on 4a2f45d and e4b7ed2, find the cause; 4) scopes_test '@RUN change in A's scope is reported': use sys.executable, not python; 5) attack the PM-055 move fix when it comes (extend tests/storage_move_test.py); 6) tree sync for approved_prefetch_test, harness_source, role_duty_test, storage_move_test.

First reads:
- @PROBE /tests/role_duty_test.py | Lines | all
- @PROBE /docs/specs/team-and-roles.md | Lines | 13-52
- @GREP etl scope released | in tests/scopes_test.py
- @GREP python | in tests/scopes_test.py
- @GREP session-role | in tests/role_kernel_test.py

## rust-direct, in its own words

Role: Developer. Goal: the menu, hooks, guards and install scripts ask harness_core::storage for the project's memory folder (.terminal-only new, .llm_harness old) instead of writing .llm_harness by hand; MOVE_ON stays false; harness-core is the leader's; home ~/.llm_harness, .git/llm_harness and the -backup suffixes keep their names.

Decisions: Rust code asks storage (project_dir_name, MEMORY_DIRS); code that cannot call Rust (hooks .py/.cmd/.ps1, OpenCode index.ts, run.cmd, run.sh, tools) keeps one list of both names, new first, checked against storage.rs by tests/memory_dir_names_test.py; the Rust hook finder leaves out the home folder and an install (harness.py or bin/llm_harness(.exe)); run.cmd picks the tokens.json folder after the pull with a for loop, not a called label (the pull may replace run.cmd); CHANGELOG, README and docs/ stay with the leader.

Done (merged): 770b0cd, 6300bc5, a7fdf43, 6e87b0c, cbb7769, 5c0d862, 8164ea1, 93234cc, 0ad8cf0, 6445e03, 147e936.

Left: (1) hooks.rs is_install_dir is a private copy: swap it for harness_core::storage::is_install; (2) tree syncs for menu.rs, hooks.rs, notes.rs, check.rs and tests/memory_dir_names_test.py; (3) never executed: auto_shell_hook.cmd/.ps1, unblock_auto_shell.ps1, opencode index.ts, run.cmd (no Windows, pwsh or node in the sandbox; run.sh only sh -n); (4) pre-existing adapter_hook failure "the same prompt_id again does not start a second turn"; (5) opencode README line 36 still records the old test with .llm_harness. Likely next task, waiting for the owner's approval, not started: trust back right after the merge while the install finishes on its own.

First reads:
- @PROBE /rust/crates/harness-core/src/engine/r4b/install.rs | TOC
- @PROBE /rust/crates/harness-core/src/engine/r3/keep.rs | TOC
- @GREP /install-only | INSTALLING | --launch/ | in run.cmd
- @GREP /install | trust/ | in rust/crates/harness-core/src/engine/r3/keep.rs
- @PROBE /rust/crates/harness-desk/src/hooks.rs | Scope | root_below
- @GREP /pub fn is_install/ | in rust/crates/harness-core/src/storage.rs
