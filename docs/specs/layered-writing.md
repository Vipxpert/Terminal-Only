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
Todo: <what will be true, at most 160 characters> || <what the next chat needs: decisions, files, what was tried>. Done when: <a condition someone else can check>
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
