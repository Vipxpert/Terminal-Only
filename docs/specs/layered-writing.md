# Following and writing layered content (PROPOSED, the owner reviews the two texts)

Owner, 2026-12-23: a todo needs an exit that removes it, or an edit when the work is only good enough; following layers and writing them are two rules; no further storage area. The format itself stands in `docs/spec-context-format.md`; this file holds the texts a chat reads and what must be built for them.

## Names

Owner, 2026-12-23: "layered rule" named both the whole family and one member of it. The family is **layered content**; each kind keeps its own word, and "rule" means only a rule.

| word | what it is | write it when |
|---|---|---|
| layered content | anything shown one layer at a time and moved by exits | the name of the family, never of one piece |
| rule | always in force | it is always true |
| case | opens in one situation | it matters only then |
| skill | a package for a procedure; a plain skill (SKILL.md only) has two fixed layers, description and body | there are steps to follow |
| knowledge | a proven fact on a technology, two fixed layers, title and entry | a test proved a cause; an entry that needs branches is a skill |
| note, todo | what this project or chat must remember; a todo ends by its Done when | there is a fact to keep, or work left |

- `@RULE_GO` moves any layered content, so it becomes `@LAYER_GO`; the old word goes on working and is no longer taught. `@RULES`, which lists where each piece stands, becomes `@LAYERS` the same way.
- `[L1-Layered]`, the README, the format document, the help and the page say layered content for the family.
- The keys inside files (`rules` in layers.json, `layered_rs.json`) stay: renaming them would change the hash of every approved skill and ask the owner to approve each again, for a word no reader sees.
- Rule B asks first which kind to write (the third column), and gains a short part on knowledge: one pitfall per entry, a cause proven by a test, nothing of one project, a new id with `replaces:` instead of a rewrite.

## Decisions

- A todo is a note whose text starts with `Todo:`. One task is one note, so its exit can remove it whole. No list inside a note, no file of its own.
- The footer shows the task in hand and how many more wait, so more notes do not mean longer footers.
- Rule A is always on and short. Rule B waits unseen and opens only when a chat is about to write.

## Brief is a state of the item

The owner, 2026-12-28: "Adjust "bring the work back", "I'm back" . Should be back brief when all the procedural on that is done probably." After a chat read that as "give one short brief": "Give to who? After the rule is done, it "gets" briefed into just conditional gate. I don't like the fact that I get paranoid and have to explain all these every time. Should be a part of the layered content adjustment thing I think."

- Brief names the first layer of an item: only the condition that opens it. It is never a message, a report or a summary to anyone.
- The layer behind it holds the procedure and shows only while the procedure is being done. When the last step is done, the item goes back to its brief by itself.
- What ends a procedure is a fact the harness sees, wherever one exists. A case line names it with `closes on: <signal>`, beside `opens on: <signal>`. Words the chat reports are for what no signal can tell.
- An item at its brief shows no exit back to its brief.
- Built for the case `returned`, with the signal `caught-up`: the last pull or merge lies in an earlier prompt, and the upstream has nothing more. The run that pulls does not close it, since what came in still has to be told. A pull from before the case opened does not close it either.
- Every chat gets this from the case `layered-writing`, which opens when it is about to write or change such an item. That case is the short form of rule B below; the full rule B still waits for the owner's review.

## The user's words come first

Owner, 2026-12-24: designs and nuances they had given were gone after a compaction, and they had to paste an old conversation back: "There need a change in philosophy here."

**What went wrong.** The record was made for the next step, not for the thought behind it. Notes were asked to be a line or two, and one note for all work; a diagnosis became a title ("roles and names") with a place in a queue; what the owner required became a label ("shows no role yet"). A summary then summarised those titles. Nobody could see that something was missing, since only the shortened form was left.

**The change.** The user's own words are the source, and the chat's reading of them is only a reading.

1. **Quote, then interpret.** What the user asks, decides, corrects or explains is kept in their own words, with the reason they gave; below it, marked as the chat's reading, what it means for the work. Shortening is for the footer, never for the record.
2. **One request, one todo.** It holds the quote, the reading, what is still open, and its Done when. A queue of titles is no record.
3. **It lives where the work reads it.** A decision about a feature goes into that feature's spec in the same turn, before any building; the todo points to it. No new storage.
4. **Whoever builds from it gets the quote**, not the leader's summary: a worker's brief names the todo and the spec section.
5. **Finishing is measured against the quote.** Before a request is called done, its words are read again and each point is built, still open, or dropped by the user. A weaker version of what was asked is an open point, and is said.
6. **A compaction loses nothing**: the first run after it prints the user's messages since the last landed round, from the host's own transcript, before the chat goes on.

**What the harness does, so it does not rest on the chat's memory**

- The turn hook sees every message of the user, and the host keeps the transcript; the harness stores only which messages were taken up. A message counts as taken up once a todo or a spec names it, or the chat says why nothing is to be kept (a yes, a question that was answered).
- `NOT TAKEN UP: <time> "<first words>"` stays in the footer until then, a compaction included.
- `@SAID [<words>]` prints the user's messages of this chat in full, newest first, from the transcript. Read-only; nothing of it goes into git, and what looks like a secret is masked.
- A manual chat has no hook and no transcript here, so there rules 1 to 5 carry it, and the chat quotes the message in its script.

Done when: after a compaction a chat answers what the user said about a feature, and why, without the user pasting anything; and a request that was only half recorded shows as not taken up.

## A description says how far it is

Owner, 2026-12-24: "Some of them might have been already partially implemented. This completion state could get lost if the status of those feature description is not tracked. The todo one track the task state."

State: wanted. The lines in team-and-roles.md are written by hand until the check exists.

- Two states, kept apart: a todo tracks the task, the feature's own description tracks how far the feature is. Closing the todo never removes the description.
- Every part of a spec has one line under its heading: `State: wanted | building | built, not on main | on main`, with the commit, what was seen working, and what is open. `not confirmed by the owner` is said there too.
- The case behind it: on 2026-12-24 desk channels were on main while their todos (N047, N049) were still open, and one request stood in two todos (N048, N050).
- The harness keeps it true (to build): a commit names the part or todo it serves; when it reaches the base branch, the run shows each todo and State line that still says otherwise. It never marks something finished by itself: the todo's `Done when` has to be checked.
- Done when: a test lands a commit that names a part and sees the stale line reported, and a todo whose work is on main can not stay open unnoticed.

## A refresh gives the text back

Owner, 2026-12-24: "The purpose of a refresh is to give back the exact text that would get lost. Including the layered content (skill, note, knowledge,...) with the exact exited stage before, the persistent things. Not to show that something is unchanged."

Owner, the same day, on the goal: "The fix must simply be refresh it on refresh then."

State: building, not on main. Built on the workers' branches: the goal, the notes and every reached layer come back, in the middle of a prompt and at a second and third refresh. Open: the host's limit in the plain mode, the listener taking held-back text, and naming a text that can not be found.

How we read it:

- A refresh is `@L1_REFRESH`, and the first run after the host compacted the chat. Both print the same things.
- It prints the exact text, never a summary, a count, an id to look up, or a line saying that something is unchanged or was listed earlier.
- What it prints: the session's aim, role with its description, and full scope; hand-outs, waits, contracts and unanswered messages; the goal; the user's notes and the chat's own todos; every piece of layered content the chat had open (rule, case, skill, note, knowledge), each at the layer it had reached, with that layer's text and its exits; the standing rules. The order is the leader's choice, not the owner's words; what matters in it is that the standing rules come last, because they are long and would push the rest out of the first output.
- A refresh moves nothing: a piece that had left its first layer comes back at the layer it had reached, not at the first one.
- When it does not fit in one output, the rest leads the next runs, in the same order, until all of it has been given. No later line may call a part unchanged before that part was printed.
- Every output for a host stays under that host's limit, in every mode, measured as finally written, in characters and in bytes, with the harness's own lines counted. An output over the limit counts as not given.
- A run that only waits (`@WAIT_MSG`) gives and marks nothing: the chat may never read its output.
- Everything the chat reached comes back at every refresh, until it exits, is discarded or the session ends. An entry whose text can not be found is named, with where it was looked for.
- Between refreshes the short "unchanged" lines stay: the text is still in the chat then.

What was wrong on 2026-12-24, reproduced on the Rust engine:

- `@L1_REFRESH` as a later run of a prompt printed neither the goal nor the notes, because the check for a repeated footer does not look at the refresh.
- The host's compaction hook marks only sessions recorded in the folder it runs in. For a chat id with no session in that folder it answers "marked no matching session" and still says the next run will restore everything. A chat working in a worktree is such a case.
- [L1-Restore] names the cases and knowledge that were open, and leaves the rereading to the chat.
- A case opened before one refresh was missing from the next one.
- Seen live in Claude Code: two lone refreshes wrote 30.9 KB and 30.7 KB. The host kept a preview of 2 KB, so the first page was lost, with the goal and the notes, while the harness counted it as given and later runs called it unchanged.
- Seen live: after a refresh, about 12,000 characters of rules never reached the chat, and the only run between was the background listener. They came when the refresh was repeated without it. The cause in the code is not confirmed yet.

Done when: one test opens a rule, a case, a skill, a note and a knowledge entry, moves each past its first layer, then refreshes in the middle of a prompt, and finds the goal, the notes and each reached layer's text word for word; the same test passes through the compaction hook for a session in a worktree; no line of a refresh says unchanged or listed earlier; a long refresh stays under the host's limit in both modes and its runs together hold every item, also with a listener started between them; and a refresh on the owner's machine, after the install, reaches the chat whole.

## Rule A: following ([L1-Layered])

Brief, on every print:

```text
Layered content shows one layer at a time. When an exit's words hold, send @LAYER_GO <name or aspect> <n> | <why>. The harness makes every move.
```

Full, once per rules window:

```text
1. The newest print of a piece of layered content replaces its earlier ones: a layer no longer shown no longer applies. Standing rules differ: one reported as unchanged stays in force.
2. Report an exit when its words are true now, not when they soon will be. <why> names what you saw (an output, a commit, the user's words), never a feeling.
3. Several exits hold -> report them in one script; numbers count from the start of the script.
4. [RULE STAY] ... waiting on signal(x): your report is kept. Do the missing part and do not report again; it moves by itself.
5. Never act on a layer you have not been shown, and never report an exit to be rid of something. No exit fits -> stay, and say so in Talk when that blocks the work.
6. A todo is layered too: its Done when is its exit.
```

## Rule B: writing (case/layered-writing)

Waits unseen. Opens on the words "you are about to write or change a note, a todo, a rule or a skill", and by itself when such a write was refused.

Layer `shape`, stays visible under the others:

```text
1. Read the thing as it stands first. A small wording change -> replace just those words. A change of layers or exits -> resend all its layers; never flatten what has several.
2. Flat is the default: one layer, no exits, for anything that always applies or is read from top to bottom. Add a layer only for text that matters in some situations and costs attention in the others. More than 3 layers -> it is probably two rules.
3. The first layer is paid for on every turn: at most 160 characters, saying what it is for or when it matters, never the steps. Leave it empty when a signal opens the rule.
4. An exit waits for a fact the code sees (a signal) wherever one exists, and for words only where judgment is needed. Words describe something observable: "the test passes twice in a row", not "it looks fine".
5. No secrets, and no address, path or count that will soon be wrong.
6. Hide a guide from modes or roles that cannot use it (via `for` / `requires`, e.g. hide a manual-chat guide on auto-shell) instead of showing it and adding a "never in <mode>" forbid clause: feeding the AI text it cannot use only to forbid it wastes tokens.
```

Its exits: 1) it is a todo or another note -> `note`; 2) it is a rule or a skill -> `rule`; 3) it is written and accepted -> back to waiting.

Layer `note`:

```text
Todo: <what will be true, at most 160 characters> || The user: "<their words, with the reason they gave>". Reading: <what it means for the work>. <what the next chat needs: decisions, files, what was tried>. Done when: <a condition someone else can check>
1. One task, one note. "Add X and fix Y" is two notes. The order of the notes is the order of the work.
2. Done when names the proof and where it must hold: "merged into main and the desk suites pass", not "X works".
3. When the state changes, choose one, in the same script as the work:
   - it holds -> @NOTE_REMOVE <id> | done: <the proof>.
   - it works but part is missing -> @NOTE_EDIT: only what is left, with a new Done when. Never leave finished work in the text.
   - no longer wanted or replaced -> @NOTE_REMOVE <id> | dropped: <why>. Dropping what the user asked for is the user's choice.
   - blocked -> keep it, and add "Waits for: <who or what>".
4. "Good enough" is an edit, never a removal, unless the user accepted it as done.
5. A fact that outlives the task (a decision, a trap) moves to the code, the spec or the knowledge library before the note goes.
```

Layer `rule`:

```text
1. Every exit has one condition and one destination: next, back, first, discard or a layer's id. Every layer can be reached from the first, and every deeper layer has a way out. The last layer has no next.
2. Conditions: any, none, or words; combined with all, any, none, xor and not, at most two lists deep, no not inside not. Deeper -> two exits to the same layer.
3. At most one exit fires per turn: a reported one first, then the first listed whose signal became true. So put the most specific exit first.
4. retain: true only when the deeper layer is useless without this text.
5. Exits that answer one question share an aspect: user-intent, ui-design, code-shape, failure-pattern, task-stage.
6. Changing the text of a rule in use sends it back to its first layer, in every session.
7. Check before writing: --context-import <file> --dry-run. A skill works only after the user approved it, and any change asks again. A knowledge entry is never rewritten: new id, with replaces: <old id>.
8. Review what another chat wrote, never your own.
```

## To build

- Rule B as a case, opened by its words and by a refused write; the refusal prints the layer that fits instead of a template of its own.
- `@NOTE_REMOVE <id> | done|dropped: <why>`: removed notes stay readable with their reason, and `@NOTE_RESTORE <id>` brings one back.
- `Done when:` takes an optional code part, as exits do: `Done when: the owner saw the window, and signal(merged)`. The harness removes the note by itself once all of it holds. A signal for "this work is on main" does not exist yet; `dirty` does.
- The footer line: the task in hand in full, then "+4 more todos (@NOTE_LIST)".
- `[TODO MIXED]` beside the present `[TODO NO EXIT]` and `[TODO BEHIND]`, when a todo holds several tasks.
- `[L1-Notes]` says "one todo note for all work" today and changes to one note per task.

Done when: a chat told "note this as a todo" writes it in this form with no hint, its note leaves the footer in the run where its condition holds, and a half-finished task is edited to what is left instead of removed.
