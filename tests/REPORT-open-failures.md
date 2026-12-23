# Open failures from the backlog's 12 suites (rename-qa, 2026-12-23)

Not committed; for cli-redesign to read. Binary: rust/target/debug/llm_harness built 05:00 with 8bc8143.
All three below fail the same way on harness.py, so they are real defects, not porting slips and not test faults. The tests stay as they are.

## 1. handoff_facts: "commits made since the handoff are named"

- Test: tests/handoff_facts_test.py:52 expects `=== SINCE THE HANDOFF: 1 new commit(s)`.
- Seen (engine and harness.py alike):
  ```
  === SINCE THE HANDOFF: 2 new commit(s) on master; check them before trusting the brief ===
    a0c0d1d later
    e29171b chore(harness): update project memory ()
  ```
- Cause: `@UNCLAIM` stores the handoff facts first; `handoff_facts` in rust/crates/harness-core/src/engine/r3/split.rs:277 records `head`. Later in the same script, auto_commit_memory (r2/scopes.rs, about :340) commits the harness's own memory files. So the next chat is told that the harness's own commit is new work to check.
- Where the count and list print: rust/crates/harness-core/src/engine/r2/sessions.rs:385-398 (`rev-list --count <head>..HEAD`, then `print_git_log_since`). In harness.py: 7187-7196.
- Fix, either of:
  - (a) count and list only commits that touch something outside the memory folder: `git rev-list --count <head>..HEAD -- . ":!.llm_harness"`, with the same pathspec in the log;
  - (b) record `head` after auto_commit_memory has run in the handing-off script.

  (a) also covers memory commits made by later scripts before the claim, so I recommend it.
- Files: r2/sessions.rs (and print_git_log_since if it is shared); r3/split.rs only for option (b).

## 2. Side bug in the same commit: subject ends in "()"

- The memory commit is named `chore(harness): update project memory ()`.
- Likely cause (not proven by a repro): the portable sessions folder is untracked, so `git status --porcelain -- <paths>` names it as `<dir>/`. Its `basename` is then empty, and the joined list is "".
- Where: rust/crates/harness-core/src/engine/r2/scopes.rs:340 (harness.py:8669 does the same).
- Fix: trim a trailing '/' before taking the basename (for example `basename(c.trim_end_matches('/'))`), or list the files with `--untracked-files=all`.

## 3. l1_refresh_size: "an @L1_REFRESH run that outlives the hold time stays under 25000 characters"

- Test: tests/l1_refresh_size_test.py:42-45.
- Seen: 52884 characters on the engine and 52873 on harness.py, at load average 2.6. The other two size checks pass (24135 and 24265).
- Not load: harness.py fails the same way under the same light load. Not a port slip: both give the same number.
- Cause: with LLM_HARNESS_HOLD_MAX_S=0.2 the run outlives the hold time. The output tee then writes what it holds (the @PROBE of 250 lines) and switches to streaming, so the standing-rules footer that follows is streamed whole instead of being cut for @MORE. The cut that keeps a held run under the limit never applies once the hold has been released.
- Where: rust/crates/harness-core/src/engine/r1/tee.rs (OutputTee; HOLD_MAX_S at :13, and the hold and spill logic around :84-150). LLM_HARNESS_HOLD_MAX_S is read in r2/output.rs:11-17.
- Owner: rust-direct (r1). Please forward it with the @KB add cache bug (r4/knowledge.rs kb_entries, the 2 s _KB_FOLDER_CACHE).
- Fix direction: after a spill, keep counting what was sent, and cut the footer at the budget like a held run (OUTPUT CUT plus @MORE, or RULES CONTINUED on the next run).
- Repro: a git repo holding a 400-line big.txt. Set env LLM_HARNESS_EXPERIMENTAL_CONTEXT=1, LLM_HARNESS_HOLD_MAX_S=0.2 and LLM_HARNESS_AGENT=claude-code, plus a session id. Make one `--new-turn`, then run:
  ```
  @L1_REFRESH x | High
  @PROBE /big.txt | Lines | 1-250
  ```
  The output is about 52 KB.

## Still failing of the 12, none a test fault

| Suite | Checks failing | Cause | Owner |
|---|---|---|---|
| kb_add | 2 | r4 KB cache bug | rust-direct |
| handoff_facts | 1 | #1 above | cli-redesign |
| l1_refresh_size | 1 | #3 above | rust-direct |
| tool_reachability | 1 | the rule texts for @GIT_COMPARE, @GIT_CONFLICTS, @MSG_REDIRECT and @DUTY | cli-redesign |
