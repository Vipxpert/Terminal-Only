# Plan: the auto-shell swarm

A living decision record (from `@PLAYBOOK plan-project`). It holds decisions, milestones and open questions, not every requirement: those go in the milestone's Todo notes.

## Vision

The user hands one request to a leader chat. The leader decides the topology itself (how many workers and advisors, their roles, how they are grouped and who talks to whom), opens a worker session for each piece, lets them run in parallel in auto-shell, and closes them when done. The user reviews one checkpoint at the end. The owner's bar: a leader that can open and close sessions is enough for the swarm to be real; everything else builds on that.

Non-goals:
- workers that spawn workers (depth stays 1);
- any push from the swarm, or any permission-bypass mode (`--dangerously-skip-permissions`, `opencode --auto`);
- host-native subagents as workers;
- a worker trusted only because its CLI started.

## Decisions

1. **A worker is a separate headless host process**, launched by the harness: `claude -p`, `codex exec`, `opencode run` (with `--standalone`), `agy -p`. Rejected: the host's own subagents (auto-shell refuses them, they get no host session id of their own to brief, scope or trust, and Codex subagent hooks report the parent's session id); chats the user opens by hand (kept as the fallback through a split's output, which now starts a chat by itself). Revisit when a host's headless path fails the conformance test.
2. **Trust is granted once for the swarm.** The user's one grant at the terminal covers the leader and every worker it opens, with the same sandbox; only the leader opens workers. Rejected: a grant per worker (one terminal question per worker defeats the swarm). Revisit if a worker host cannot run inside the sandbox.
3. **The leader decides the topology alone, within the user's caps**: the most workers at a time and a total budget (scripts or tokens). Rejected: the user approving each topology. Revisit if leaders over-split work in practice.
4. **Isolation**: each worker gets its own git worktree and branch and an exclusive scope; the leader merges a worker's branch with `@GIT_MERGE` once its checks pass, and the user reviews one checkpoint. Rejected: workers sharing the leader's checkout (scopes alone do not stop a `@RUN` from writing elsewhere).
5. **Who talks to whom**: a worker messages only its group's leader or advisor (`@MESSAGE`); the leader can message anyone. Rejected: all-to-all.
6. **Host and model per role**, chosen by the leader among the hosts that passed conformance (a cheap model for sweeps, a strong one for design and review).
7. **Failure**: a worker that meets a refusal it cannot settle, or runs out of budget, stops and reports to the leader, which reassigns or reopens the work.
8. **The leader changes the swarm as it goes** (owner, 2026-12-08): it opens more workers, pauses or resumes one, and closes one at any time. No new command: a worker opens with `@SPLIT <name> | <aim> | <paths> | <brief> | run <host>`, and pause, resume and close go through the session commands the leader already has: `@BRAKE <worker> | <reason>` pauses it (its run is stopped, messages to it wait), `@BRAKE <worker> | resume` resumes its host session, `@SESSION_END <worker>` closes it (built in milestone 3, 2026-12-08). Like a worker whose run has ended, a paused one does not count toward the cap, and resuming it is not checked against the cap. Closing stops the worker's run and frees its scope; its worktree and branch are removed when they hold nothing beyond the leader's checkout (no commits, no changed files besides the harness's own memory) and otherwise stay for the merge (owner, 2026-12-09: the leftovers of finished workers should not be the user's chore); deleting a branch that holds work stays with the user's review, or the leader's explicit `@SESSION_END <worker> | discard`, which names the last commit so it can be brought back. A worker is a host session id plus headless runs the harness resumes, not one long-lived process: running = a run is alive, paused = the harness does not resume it and messages queue, closed = the session ended. The open and resume commands sit in a host table, like the conformance one, so a wrong flag is a one-entry fix. Until milestone 3 a default cap of 2 workers at a time holds, and a worker can never open one (depth 1).

9. **Worktrees keep their own registries; the swarm bridges them with a roster** (found while building milestone 2, 2026-12-08). Sessions, scopes and messages live in each worktree's own git folder, on purpose (scopes on different branches must not clash), so a worker could not see the session the leader made for it. Opening seeds the worker's UNCLAIMED session in the worktree's registry as well as the leader's, and `swarm.json` in the repository's shared git folder (under the shared state lock) lists each worker's leader, host, process, worktree, branch, log, state and both sides' message files; slice B routes a message to a session that is not local but is on the roster. Rejected: one shared registry (scopes and undo journals of different branches would mix).

## Evidence (relayed by the user from ChatGPT's search, 2026-12-08)

- Headless modes and guard hooks: Claude Code `claude -p` (PreToolUse; a Windows denial test passed on 2.1.336, an older Windows release had a reported regression); Codex `codex exec` (PreToolUse on local shell, exec, apply_patch and MCP paths; hooks must be trusted, and a hook timeout, error or malformed answer can let the tool run); OpenCode `opencode run` (V2 `execute.before`, expected but not documented for every headless setup); Antigravity `agy -p` (PreToolUse documented for the CLI, not promised for every headless run).
- Worker identity: `CLAUDE_CODE_SESSION_ID`, `CODEX_THREAD_ID` (root `CODEX_SESSION_ID`), `OPENCODE_SESSION_ID`, and for Antigravity the hook input's `conversationId` (`ANTIGRAVITY_CONVERSATION_ID` is reported but not in the official docs).
- None of this is checked on this machine yet: milestone 1 does that.

## Milestones

1. **Host conformance** (the riskiest unknown first). Done when:
   - a conformance run launches a fresh headless process per installed host in a disposable project, and the guard hook denies a harmless command before it runs, with no side effect;
   - two workers launched one after the other report different session ids, also after the host restarts;
   - Codex's hook timeout and malformed answer are shown to fail closed, or Codex is marked not eligible;
   - the result is recorded per host and version in `adapters/capabilities.json`, and only passing hosts are eligible as workers.
2. **Open and close one worker** (depends on 1). Done when:
   - the leader opens a Claude Code worker on a new session in its own worktree, with the swarm's trust, and the worker works, commits on its branch and messages the leader;
   - the leader closes it: the process stops, its scope is freed and its branch stays for the merge.
3. **Topology and caps** (depends on 2). Done when the leader opens several workers in groups with roles, the user's caps are enforced (a worker over budget stops), and one status view lists every worker with its state, budget used and last message.
4. **Merge and one review** (depends on 3). Done when the leader merges passing worker branches and `--trust review` shows one checkpoint with each worker's commits.
5. **More hosts** (depends on 1 per host). Done when a Codex, OpenCode or Antigravity worker passes milestone 2's test.

## Progress

- 2026-12-08: plan written; the owner accepted decisions 2 to 7 as recommended and decision 1 from the research. A split's output now starts a new chat by itself (c7524b9), which is the manual fallback for opening a session.
- 2026-12-08: milestone 1's tool is built and tested with a fake host: `harness.py --conformance <host> [--host-cmd "..."]` runs two headless workers in a throwaway project, the PreToolUse hook logs each decision to `LLM_HARNESS_HOOK_LOG` when set, and the verdict (PASS, FAIL, INCONCLUSIVE, NOT INSTALLED) per host and version goes to `~/.llm_harness/conformance.json`. Not yet run against a real host; Codex's fail-open cases and OpenCode's plugin (which does not write the hook log) are not covered.

- 2026-12-08: the user's machine has no `claude`, `opencode` or `agy` command-line program on PATH and no Codex, so conformance reported NOT INSTALLED for every host; milestone 2 is built and tested against a fake host until the Claude Code CLI is installed and passes.

- 2026-12-08: Claude Code 2.1.339 on Windows passed conformance (the guard refused before running, the harness call went through, two distinct session ids), so it is eligible as a worker. Milestone 1 stays open: the restart check, Codex failing closed, and recording in `adapters/capabilities.json` (the verdict is in `~/.llm_harness/conformance.json` for now). The host hooks now treat a git worktree as Terminal-Only, which a worker needs.

- 2026-12-08: milestone 2 slice A built and tested with a fake host (tests/swarm_worker_test.py): a trusted leader's `@SPLIT <name> | <aim> | <paths> | <brief> | run <host>` passes auto-shell's session-command refusal, is refused for an untrusted chat, a host without a conformance PASS, a worker, past the cap of 2 and for files with uncommitted changes, and otherwise makes `<project>.swarm/<name>` on branch `swarm/<leader>/<name>`, seeds the session there and starts the host detached with the first script in its prompt; `@SESSION_END <worker>` from the leader stops it, frees its scope and keeps the branch. Slice A2 (same day): the worker inherits the leader's trust through a token in its launch environment (trust.json keeps only its hash), bound to the worker's host session id on its first run, valid only while the leader is still trusted and the worktree is on its swarm branch, removed on close. Slice B (same day): a message between a leader and its running worker goes over the peer bus to the other side's folder (found on the roster); auto-shell lets @MESSAGE through but sends only those; a leader's message to a worker whose run has ended resumes it on its own host session (`claude -p --resume <id>`, recalled, unchecked), which settles the first open question. Pausing a worker (a brake that reaches the worker's own registry) moves to milestone 3. Real run on Windows (same day, Claude Code 2.1.339): worker smoke1 started from the leader's @SPLIT, claimed its session, got the leader's trust, committed 29fa7f2 on swarm/msg-visibility/smoke1 and messaged back; a leader message resumed it after its run ended and it answered; @SESSION_END closed it with its branch kept. It found three bugs, fixed the same day: a crash after the close, the worker's @RUN running in the leader's sandbox container, and the leader's footer listing the worker as UNCLAIMED. Second real run (same day, after the fixes): worker smoke2's `@RUN ls -la docs` ran in its own container on its worktree (its docs dated at the worktree's checkout, the leader's days older), it reported over @MESSAGE, and `@SESSION_END smoke2` sent during its `@RUN sleep 300` stopped it on Windows (taskkill /T): no later run record, no further message, its log stayed empty, the branch and worktree kept. Third run (smoke3, after the worktree git fix): git in the worker's sandbox found its branch and last commit, but `git status` listed every CRLF file as changed, as it also did in the leader's sandbox (this machine's global core.autocrlf never reaches the container); fixed the same day by giving each sandboxed @RUN core.autocrlf=input. No console window opened during the three runs (the owner watched). Milestone 3 real run (2026-12-09, smoke4): `@BRAKE smoke4 | real pause test` stopped it during its `@RUN sleep 240`; a message sent while it was paused waited and nothing resumed it, also past the time the sleep would have ended; `@BRAKE smoke4 | resume` resumed its host session (so `claude -p --resume` works after a stopped run, not only after one that ended by itself), and the worker read the message, quoted it back word for word and went on to its next step without repeating the interrupted one.

## Open questions

- Settled 2026-12-08: a worker's sandboxed `@RUN` could not use git, because the worktree's `.git` file points at the main repository's folder by its Windows path; its container now gets that folder read-only at `/gitcommon` and a `.git` file pointing there (read-only, as in the leader's sandbox).

- A headless run answers one prompt and exits: does a worker run its whole task in one prompt, or does the leader resume it (`claude -p --resume`, `codex exec resume`) for each message?
- On Windows, how the harness starts, watches and stops a detached worker process, and where its output goes (a log file the leader probes).
- How a worker's token use is counted when no paste happens (the host's own usage output, or the harness output it received).
- Settled by decision 8: no new directive; `@SPLIT ... | run <host>` opens a worker. Still open: the exact resume flags per host (recalled, not checked), which the conformance run could settle by resuming worker 1 once.
