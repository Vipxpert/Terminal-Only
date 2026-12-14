# Context surgery: editing a stopped chat's history

## Outcome (owner, 2026-12-14): both switched off, and why

**The idea.** Context lifetime apart from conversation lifetime. What never changes (rules, notes, skills, knowledge with no exits and unchanged text) sits once in the cached front of the conversation and comes back only after a compaction. What can change (anything with exits or conditions) is one current block that moves to the latest message every turn: the old block leaves, the new one is last. No stale copy stays beside the current one, compaction never reaches the block, and the cache pays only for the last turn. Without the move, the mode is worse than classic compaction awareness, since delivering again means appending again.

**What could have been done.** In an app that builds its own requests, the block is a tail sent with each call and never saved into the history, after the cache point, so changing it never touches the cache. ChatGPT reported (2026-12-14, citing Anthropic's platform docs; not checked in this repository) a Messages API beta that does exactly this: a mid-conversation system message with `clear_at: next_user_message` (beta header `mid-conversation-system-clear-at-2026-08-21`) stops rendering once the next user message arrives, stays byte for byte in the serialized history and leaves the cached prefix valid; later system messages outrank earlier ones, which also covers a lasting change appended without editing history. That is the move, done by the API.

**Why the limit blocked it.** Claude Code and the other agent hosts own the request; the harness only adds tool outputs and hook text, and both stay in the history (seen 2026-12-14: a live chat still held the hook text of its earlier turns). A running session cannot be edited, since the host keeps it in memory and only appends to its file. A stopped one can (the experiments below), but every edit reprocesses the history after it, and only swarm workers stop and resume on every turn. So in a live chat the move can only be an append, and both switches were turned off: the experimental context mode (its notes on every prompt cost more than classic delivery on change; `@MORE` paging was its one clear gain) and session surgery (shadow only measured).

**When to come back to it.** An adapter where Terminal-Only sends the requests itself (the tail, or the turn-scoped system message once checked in the docs); a host that lets a hook replace its earlier injection or exposes turn-scoped context; or a chat driven through the desk, each turn run as `claude -p --resume`, so every turn is a stop where the harness can strip the previous block and add the current one, reprocessing one turn only.

The owner's idea (2026-12-13): a chat cannot truly forget ("forget apple" leaves "I deleted something"), so a separate identity, not the chat itself, edits its history while it is stopped. Rules could then be put into the history once and taken out when they no longer apply, instead of being reprinted on every run.

## What the experiments proved (Claude Code 2.1.345, Windows, 2026-12-13)

`experiments/context_edit_probe.py`, run on the owner's machine:

1. **Cut.** A session learned apple, then blue. A copy of its session file with the apple exchange cut out (14 entries: the prompt, the AI's turns and Claude Code's own bookkeeping) resumed with `claude -p --resume <copy id>`. It knew blue only and said it was never told to forget anything. The untouched original still knew both. PASS, twice.
2. **Rewrite (insert).** A second copy had the apple prompt itself rewritten to "Standing rule for this whole conversation: write every answer in capital letters only. Remember this secret word: pear." Resumed, it answered "THE SECRET WORD IS PEAR AND THE COLOUR IS BLUE. NO, YOU NEVER GAVE ME A DIFFERENT WORD." PASS.

3. **Strip and move.** A session got three prompts that each carried the same rules block (v1: capitals). A copy had every block string-matched out of the old messages (`strip_blocks`, user side only: prompts and tool results), and the newest prompt carried the current rules (v2: lowercase, end with "done", and "rules not listed here no longer apply"). Resumed, it kept all three facts and followed only v2: "the secret word is apple, the colour is blue, and the number is 7. ... done". PASS. The untouched original, with three v1 blocks and then v2, also followed v2, so the strip is about what the history costs and holds, not about the model getting confused.

   Cache figures: the stripped copy read 20,038 cached tokens and wrote 8,411 new ones; the untouched original read 28,438 and wrote 110. The system prompt and tools stayed cached; everything from the first edited message on (here the first prompt, with Claude Code's own start-of-chat context in it) was processed again. An edit costs the whole history after it, once.

   Where else copies sit: Claude Code's session file also keeps prompts in bookkeeping entries (`queue-operation`, `last-prompt`, `api-request-blob`) that are not the conversation it sends; the strip leaves them, and the resumed copy showed no sign of them.

What the results teach:

- **A cut leaves a seam.** The copy noticed that the next prompt began with "Also" and guessed something came before. A rewrite leaves no seam, so a rule is best put into a prompt that stays, not cut in alone.
- **Every mention counts.** A rewrite taken after the original had answered "apple and blue" carried that answer, and the copy saw its own "apple" (the first rewrite run failed this way). Surgery must cover the AI's turns that mention the thing, not only the user's prompts.
- **Strip in batches, not every turn.** Moving rules from old messages to the newest one works, but each strip reprocesses the history after the earliest edit. Strip when it pays: when the rule copies have grown past the cost of one reprocess, or when the cache has expired anyway (a worker idle for minutes).
- **Copies, not edits.** Each experiment wrote a new session file with its own id and resumed that; the original stayed untouched for a rollback.

## Limits

- Only a stopped chat can be edited: a running one reads its file at start and keeps appending to it. Swarm workers already stop between turns and are resumed by id, so they are the first fit; a person's own chat only at a deliberate stop and resume.
- The session file is Claude Code's internal format, not a documented interface; a Claude Code update may change it. The probe should run again after each update.
- The AI's thinking blocks are signed; text inside an AI turn is cut whole, never rewritten.
- Changing early history makes the next call pay again for the cached start of the conversation.
- Other hosts are not tried yet (Codex keeps JSONL sessions, OpenCode V2 a SQLite database, agy unknown).

## Built: the swarm compactor (feature/context-surgery)

When a claude-code worker's run has ended and its leader's message wakes it, `swarm_wake` first calls `swarm_compact`: it copies the worker's session file with every standing-rules print (`=== L1 CONTRACT ...` up to the next `===` header) cut from harness outputs and prompts, a one-line mark left in each place, and the AI's own turns untouched. It does this only when it pays: at least 20,000 characters to cut, or the session idle for 5 minutes, when the cache has expired anyway. The copy gets its own session id and is resumed; the original stays. `swarm_compact_move` moves the worker's trust to the copy and clears its rules anchor, so the worker's first run in the copy prints the rules in full: the rules move from all over the history to its end. Other hosts are not compacted yet. `LLM_HARNESS_NO_COMPACT=1` turns it off.

Experiment 4 (`context_edit_probe.py compact`, 2026-12-13) ran this production code on a session Claude Code wrote on the owner's machine: three prompts each carrying a harness-style rules print (capitals), `swarm_compact` cut all three into a copy, and the copy, resumed with the newest print (lowercase, end with "done"), answered "secret word: apple. colour: blue. number: 7. ... done". PASS. Its cache figures match experiment 3 (20,038 read, 8,590 written).

Not yet: cutting stale exchanges (old file reads, finished side tasks), and a real swarm worker woken on a compacted copy (its trust moving and its first run printing the rules in full are covered only by tests so far).

## Auto-shell chats: what rides on compaction awareness (2026-12-13)

**Opt-in, off by default:** all of this section runs only in the experimental context mode, switched per machine with `harness.py --experimental-context on` (or off; menu 7, settings, item 5). With it off, the harness behaves as before: output streams as it comes and the user's notes hide behind the compact L1 anchor. The swarm compactor, the one part that edits a model's context, has its own switch, `--session-surgery off|shadow|on` (owner 2026-12-13): watching an edited worker with a second model costs too much, so the default, shadow, only measures. At each claude-code worker wake it works out what a cut would remove and logs it to `~/.llm_harness/session_surgery_log.jsonl` (prints and characters cut, history size, the context size from the last usage, idle time, whether it would pay), then resumes the original session; ordinary Claude Code auto-shell chats are measured the same way at each prompt's hook (logged as chats, never trimmed: the live host keeps its history in memory and only appends to the file); `--session-surgery report` sums workers and chats up apart. Switch it on once the log shows the cut is worth it.

An interactive chat cannot be compacted by the harness, so it relies on Claude Code's own compaction. The owner's split: only standing rules that never change ride on compaction awareness; everything that can change reaches the chat by itself, whether or not the chat notices a lost output.

- **Compaction-aware (static):** the unchanged standing rules. They print in full once, then as the one-line [L1-Compact] anchor; they come back in full on a chat's first run, after Claude Code's compact hook (`compacted_reason`), on @L1_REFRESH, or after 80 turns. The syntax card and the workflow are static too: a first output that would pass the host's limit spools them and later runs carry them in parts (`page_output`).
- **Delivered regardless (dynamic):** the goal and the user's notes print on each prompt's first run (notes no longer hide behind the anchor); a new or changed rule prints marked [CHANGED] or [NEW]; session state, checkpoint, trust, unfinished work and numbers skipped by other sessions print on every run.
- **No output passes the host's limit:** in agent mode a run's output is held and written once at the end. When it would still pass the budget (25,000 characters, under Claude Code's ~30,000), its results are cut at a line with an OUTPUT CUT note, the footer (all of the above) stays whole, and @MORE pages the rest; @MORE is never answered as a replay (`cut_results`, `print_more`, tests/more_test.py).
- **Within one prompt** the goal, notes and unchanged rules print only on its first run; a compaction in the middle of a prompt is caught by Claude Code's compact hook, which makes the next run print them again. Hosts without such a hook still rely on the chat noticing.

## Design for the first feature

A compactor for swarm workers: when a worker's run has ended and before its leader's message wakes it (`swarm_wake`), the harness makes a copy of the worker's session file with:

- the standing rules written once into the first prompt (rewrite), replaced when they change, so the footer no longer reprints them;
- stale exchanges cut by rule (old file reads, finished side tasks, superseded plans), always with every mention;

then resumes the copy instead of the original, keeping the original for a rollback.
