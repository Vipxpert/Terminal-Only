# Repeat less

The owner's request (2026-12-06): say each thing once, and when a chat's memory is compacted, bring back exactly what it needs: the rules, the notes, the meaning of the tags it still sees, and the cases and knowledge it was using. Unused knowledge should drop away instead of staying pinned, and the knowledge format must not drift. This page records what was built, what already worked, and every idea that was refused or deferred, with the reason, so the owner can come back to any of them.

## The rules window

A **rules window** is the stretch between two full prints of the standing rules. The footer's `[L1-Compact]` anchor marks it. A full print happens:

- when a chat starts on a session;
- when a host's compaction hook reports a summary (`--compacted`);
- when the AI reports one with `@L1_REFRESH`;
- when a different host chat runs the session (new in this change);
- when a proof code fails, on hosts that keep recent turns verbatim;
- on the scheduled refresh: 50 clean turns in the manual chat flow, 80 in auto-shell.

Inside a window, anything that was explained is not explained again. A full print explains everything again, because a summary may have dropped it.

## Built

1. **A new host chat gets the full rules.** A session briefed in one host chat kept that chat's anchor. A second chat on the same session (another window, a rewind, `/clear`) was told "11 unchanged standing rules omitted" with no rules in its own context. This was seen at G-475 and G-493. A changed host session id now counts as a compaction. The run prints `[NEW CHAT: ...] -> full L1 for this chat`, with the rules, the notes and the footer explanations.
2. **The case index prints with the rules.** `[L1-Cases]` lists the triggers ("when ... send @HELP CASE <name>"). Compact turns once kept it (and the `[L1-Syntax]` line) in view. A full print stays in the chat's context until a compaction, and the anchor catches a compaction, so both now print with the full rules and when they change, like every other rule; only `[L1-Compact]` repeats.
3. **Footer lines explain themselves once per window.** Each line prints its explanation the first time in a window. After that it prints only its tag and its specifics:
   - CHECKPOINT;
   - TRUSTED BY THE USER;
   - INSTALL STALE, both forms;
   - TRUST NOT CARRIED OVER;
   - the hint at the end of OTHER SESSIONS;
   - the "reread it whole" hint after `[REVISIT]`;
   - this chat's own scope paths: a count once they were listed, and the full list again whenever the scope changes.

   The explanations are kept in one table, `GLOSSARY` in harness.py. Adding a line to this scheme takes one table entry plus a `gloss_due()` call.
4. **A full print restores what the chat was using.** Before `[L1-Compact] full L1 printed`, the `[L1-Restore]` line gives back:
   - the explanation of an event tag the previous run showed, such as `[REVISIT]`, if this output does not explain it already. State lines (checkpoint, trust, install, session list) are not restored: one this print does not show no longer applies;
   - the cases opened since the last full print (`@HELP CASE <name>`);
   - the knowledge entries read (`@KB <id>`) or added since then, and entries held from an earlier window when a file of their technology was touched since (the rest are counted).

   The list then starts over. Whatever is not reopened or reread drops off at the next full print, so unused knowledge stops following the chat around.
5. **`@HELP TAG [name]`** explains one footer tag, or lists them all. The compact line now ends with "a tag or short footer line you cannot explain: @HELP TAG <name> for one, @L1_REFRESH when several".
6. **Knowledge by id.** `@KB <id>` prints exactly that entry. The restore line names entries by id.
7. **Knowledge format guard.** Before this change, the parser dropped any line that was not one of its known fields, without a word. A misspelt `observerd:` or an unindented second line simply vanished. Now:
   - a script that changes a knowledge file gets `[KB FORMAT]` for the entries it touched. It reports an unknown or misspelt field, a line that is neither a field nor an indented continuation, a missing field, and a confidence tag that is missing, repeated or unknown;
   - the library lint flags repeated or unknown confidence tags everywhere;
   - `tests/knowledge_test.py` checks the shipped library for dropped lines and checks that the starter set is complete.

   The fields stay as they were: tags with one confidence tag, symptom, trap, fix, observed, variables, verified, plus versions, replaces and obsolete. The compactor entries' `host:` and `mode:` lines are known keys, because `compact_mode_info` reads them.

## Already in place before this change

- **Pinned notes** are hidden on compact turns and shown again on every full print.
- **Expanded rules**: a full print is the expanded rules. A brief that expanded once stays held back for the rest of its window (`l1_shown_full`).
- **Repeats within one prompt**: in auto-shell, later runs in the same prompt say "unchanged since this prompt's first run" instead of repeating the rules.

## Refused, with reasons

1. **Short forms for refusals, failures and warnings that demand an action.** This covers `[SCOPE REFUSED]`, `[COMMENT REMOVED]`, `[DEFINITION REMOVED]`, `MISMATCH`, `[KB FORMAT]` and the like. Each one marks the moment the AI must act. A short form would depend on a remembered definition at exactly the moment the AI is most likely wrong. These lines are also rare, so they cost little.
2. **Opaque codes in place of tag names** (such as `T3`). After a summary, a tag name still carries meaning without its definition; a code carries none.
3. **Shortening the goal and the aims.** The aim is what every action is checked against, and it belongs to the user. The short THIS SESSION line keeps the aim and drops only the repeated path list.
4. **Deleting unused knowledge or notes.** "Returned if unused" is implemented as dropping off the working set that the restore lists. Library entries are never deleted, because they are shared across projects. Notes are never deleted, because they are the user's.
5. **An ids-only `@KB` view.** `@KB` already prints at most six entries (about 5000 characters). An entry's value is its trap and fix, and an ids-only view would force a second read.
6. **A "(read)" mark on cases in the index.** It would claim the case text is still in context, which is exactly what a silent compaction breaks. The restore lists opened cases instead.
7. **Listing only a count of unused commands on compact turns.** This was tried and reverted. The list is designed to shrink as a chat uses commands, and `commands_test.py` and `replay_footer_test.py` rely on it. Changing it is the owner's call.
8. **Requiring a confidence tag on the 56 older entries now.** They predate the tag, and choosing high, medium or low needs the evidence their author had. The lint requires the tag only on entries a script touches, and flags only repeated or unknown confidence tags across the whole library.

## Deferred, with reasons

1. **Briefs or cases for the remaining long rules.** Candidates are clauses in L1-Scope, L1-Notes, L1-No-Guess, L1-Script, L1-Harness and L1-Sessions (see docs/backlog.md, Gaps). Moving a clause into a case changes when the AI sees it, and the wording is the owner's, so each clause needs the owner's review.
2. **Opening a case automatically** (for example, the knowledge case on a chat's first script, or the done case when a Todo note's last step is marked done). The harness cannot yet tell these moments reliably, and a wrong guess adds noise.
3. **Other once-only marks after compaction.** These include `[CHANGED]` and `[NEW]` on rules, the knowledge hint, the git greeting and `[WAKE]`. The restore covers footer tags, cases and knowledge; whether each of these marks comes back after a full print is still unchecked (backlog line from 2026-11-22).
4. **Large outputs in Claude Code.** An output over about 30 KB is saved to a file, and the auto-shell hook forbids reading that file. This happened in this very session: a full rules print after compaction, sent with a large probe, landed in such a file, so the restored rules never reached the chat. Until the hook allows reading the host's own saved outputs (an adapter and guard change, so the owner's decision), send a refresh alone.
5. **The user's long note N011.** It is pinned to every chat and prints in full on every full print. A short part (`@NOTE_BRIEF N011 | <short text>`) would keep its purpose in view. Notes are the user's, so this is only suggested.
6. **More glossary entries.** Candidates are the `[VERDICT]` lines and the explanation in `[KNOWLEDGE NEW]`. Measure how often each repeats before adding it.
7. **Stateless mode for team repositories**: plan first (docs/backlog.md, Deferred).

## Checking it

- `tests/repeat_less_test.py` covers the window, the restore, the case index, `@HELP TAG`, the new host chat, knowledge by id and `[KB FORMAT]`.
- `tests/knowledge_test.py` covers the shipped library's format.
- Changes to harness.py take effect for chats only once the installed copy is updated. In a trusted chat, that happens when the user keeps the work in `--trust review`.
