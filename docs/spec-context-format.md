# Context format: layered rules

Terminal-Only decides, on every turn, what an AI sees: which rules, how much of each, what it knows about a technology, and which instructions it may open. This document describes the data that drives those choices, so that another system (an app's AI layer, a bot, a device's backend) and an editor UI can read and write the same data. Terminal-Only is the reference implementation: what it does with each item is described here as the expected behaviour. The model was decided on 2026-12-09; the README's "Layered rules" section lists the decisions.

`harness.py --context-export` prints everything as one JSON document, format `terminal-only-context/2`. The JSON is the exchange format; the text files of section 5 are where Terminal-Only keeps its own content.

## The idea in one paragraph

There is one mechanism, the layered rule. A rule is a short stack of layers; the AI sees one layer at a time (plus the earlier layers marked to stay), and the rule moves between layers through exits. An exit is taken either on a signal the code detects (something failed, there is unsaved work, the session is tagged go) or on a situation the AI reports in words (the same bug survived two fixes). The code makes every move; the AI only reports. Standing rules with a short form, cases, advisory rules, knowledge entries and skills are all layered rules, and a layered skill is a named package of them, so one editor shows and edits all of it.

## 1. A layered rule

| field | meaning |
|---|---|
| `id` | stable name, unique in its package, such as `L1-Debug` |
| `kind` | what it came from: `rule`, `case`, `advisory`, `knowledge` or `skill` (shown by an editor; it changes nothing in how the rule moves) |
| `for` | optional: the audiences, modes or roles it applies to (`chat`, `agent`, `git`, `nogit`, `campaign`, `steward`, `step`, `nostep`, `worker`, `advisor`, `leader`); absent means everyone |
| `requires` | optional: list of signal names (or `!signal` negations) and/or role names (`worker`, `advisor`, `leader`) that must hold for the rule to activate or be opened by fan-out (prevents zombie open rules on clean repos or non-worker roles) |
| `layers` | the layers, in order; the first is where the rule starts |
| `exits` | optional: exits of the whole rule, open from every layer |
| `why`, `who` | optional: why the rule exists and who wrote it, for people reading it (never needed by the AI) |
| `data`, `source` | optional: structured fields kept with it (a knowledge entry's fields) and the file it came from |

A layer:

| field | meaning |
|---|---|
| `id` | unique in the rule; not `next`, `back`, `first` or `discard` |
| `text` | what the AI is told while the rule stands here; may be empty (a rule that waits, unseen, for its trigger) |
| `retain` | `true`: the layer stays visible while the rule is on a deeper layer reached from it (default `false`: the deeper layer replaces it) |
| `exits` | optional: the exits open while the rule stands here |
| `why`, `who` | optional, as above |

An exit:

| field | meaning |
|---|---|
| `when` | exactly one of `{"any": [signals]}` (one of them holds), `{"none": [signals]}` (none of them holds) or `{"words": "<a situation>"}` (the AI reports it), or a combination of them (see Combined exits) |
| `go` | `next` (the following layer), `back` (the layer visited before this one), `first` (a full reset, retained layers included), `discard` (the rule is off for the rest of the session) or a layer's `id` |
| `aspect` | optional (word exits only): one of the closed canonical aspects (`user-intent`, `ui-design`, `code-shape`, `failure-pattern`, `task-stage`); when `>= 2` waiting word exits share an aspect, `[L1-Layered]` groups them under `<aspect>: 1) ...; 2) ...` and `@RULE_GO <aspect> <n[, m, ...]> \| <why>` resolves all indices against the start-of-script snapshot before moving any cursor |
| `also` | optional: list of single-hop fan-out targets (`<rule>#<layer>` same-skill, `<skill>/<rule>#<layer>` cross-skill, or `core/<case>#open`); `--context-import` hard-validates same-skill, core, and locally present external skills while warning (not failing) on not-yet-installed external skills; at runtime fan-out only opens core or approved active skills, skips targets whose `for`/`requires` preconditions fail, never resets a target already open past layer 0, and marks targets moved for the turn (no cascades) |

**Combined exits** (since 2026-12-22, read by the Rust engine only: `harness.py` refuses them at import). `all`, `any`, `none` and `xor` (exactly one holds) take a list, `not` takes one part. A part is a signal, `{"words": ...}` or one more list, at most two lists deep:

```json
{"when": {"all": [{"words": "the work is ready to close"}, {"not": "dirty"}]}, "go": "next"}
{"when": {"all": [{"any": ["failed", {"words": "the user reports a bug"}]}, "dirty"]}, "go": "next"}
```

- The second one is `(A or B) and C`. A deeper one, `((A or B) and C) or D`, is refused: write two exits to the same layer.
- The AI sees only the words, each with a number that does not change while the exit waits.
- A report is kept for the layer it was made on, and every move forgets it. While the rest does not hold, `@RULE_GO` answers `[RULE STAY] ... waiting on signal(dirty)=true` and the list shows the words as reported.
- The harness moves the rule by itself on the first run where the rest holds, also when a commit later in the reporting script makes it hold.
- Import refuses an unknown signal, deeper nesting, `not` inside `not`, and a condition that holds before anything was reported.

The README's debugging rule, written in this format:

```json
{"id": "debug", "layers": [
  {"id": "brief", "text": "Fix directly when the cause is proven.",
   "exits": [{"when": {"words": "the same bug survives 2 fixes"}, "go": "next"}]},
  {"id": "ledger", "retain": true, "text": "Keep a bug ledger; write a test and iterate until it passes.",
   "exits": [{"when": {"words": "the test passes but the same code in the system still fails"}, "go": "next"}]},
  {"id": "clash", "text": "Bring the system's surrounding features into the test one at a time until it fails.",
   "exits": [{"when": {"words": "this shows the test itself was wrong"}, "go": "back"}]}],
 "exits": [{"when": {"words": "the fix works in the system"}, "go": "first"}]}
```

## 2. How the code moves a rule

- Each session keeps a position per rule: the current layer and the path of layers that led to it. A new session starts every rule on its first layer, and a rule whose text changed while in use starts again from its first layer.
- What the AI sees of a rule: the text of each retained layer on the path, then the current layer's text, and the word exits it may report: the current layer's, then the whole rule's, numbered.
- Each turn, at most one exit fires per rule. An exit the AI reported (by its rule id and number) fires first; otherwise the first signal exit, of the current layer and then of the whole rule, whose condition holds now and did not at the rule's last turn. So an exit fires once each time its condition becomes true, and two exits waiting on one signal never loop. When two exits become true together, the first listed wins.
- `back` returns to the layer visited before the current one; `first` clears the path; `discard` hides the rule until the session ends; a named layer already on the path cuts the path back to it.
- A rule whose `for` does not match the current audience or mode is left out.

The engine is `layer_view`, `layer_step` and `layer_move` in harness.py; `tests/layered_rules_test.py` is the reference for each point above.

In Terminal-Only:
- The rules print carries the rules of every approved layered skill that fits the session (no tags, or one of the session's tags). A rule with visible text shows as `[skill/rule] (layer <id>, <i> of <n>; <why it last moved>) <texts>`, followed by its word exits; rules waiting unseen for words are gathered into one `[L1-Layered]` index line, and a rule waiting on a signal shows nothing until it moves.
- A chat reports a word exit with `@RULE_GO <skill/rule> <n> | <why>`. The harness refuses an exit the rule does not show now, a standing rule, and a script without a session; `@RULES` lists where each rule stands, and the user's `--rules` lists it for every session. Positions are kept in the session's record.
- A standing rule's brief is decided by the same engine: its two layers, stepped on the signals that hold now.
- Cases (`@HELP CASE <name>`) and advisory rules (`@RULE_EXPAND`, `@RULE_DISCARD`) keep their own commands; their layered form is for the export and for other systems.

## 3. Signals

A signal is a named condition the code tests before it builds the request. A rule may wait only for a signal the code sends, so a typo cannot leave a rule waiting forever: the checks refuse an unknown one. Terminal-Only sends:

| signal | holds when |
|---|---|
| `failed` | this run had any failure |
| `failed-code` | a command failed or a change's check rolled it back |
| `failed-git` | a git step failed or was refused |
| `failed-scope` | a change or scope was refused for where it writes |
| `ledger` | a debug ledger is not yet marked RESOLVED |
| `sessions` | several sessions, or a handoff, wait, delegation or brake |
| `dirty` | uncommitted changes, unpushed commits, a git operation in progress or a protected branch |
| `install-stale` | the workspace's harness.py differs from the installed one |
| `claude-code` | the chat runs in Claude Code |
| `auto` | the user switched the AUTO line on |
| `tag:<tag>` | the session is tagged with that official tag (section 6) |

Another system registers its own signals the same way (a name and what it means) and its import refuses the rest. A signal is preferred over words wherever the code can see the condition: words are judged by the AI, signals are facts.

## 4. Layered skills

A layered skill is a named package of layered rules, plus files its text refers to. The export is a list of them:

| field | meaning |
|---|---|
| `id` | the package name |
| `kind` | `core` (Terminal-Only's own rules), `knowledge` (one technology's entries) or `skill` |
| `description` | one line: what it is for |
| `tags` | official tags that make it relevant to a session |
| `rules` | its layered rules |
| `layer`, `layered`, `approval`, `hash`, `warnings` | for a skill: where it came from (`project`, `personal`, `harness`), whether its folder holds a `layers.json` (otherwise its SKILL.md is read as one rule whose description opens its body), whether a person approved its exact files (`approved`, `unapproved`, `changed`), the hash the approval is tied to, and problems found in it |

Content from outside the project is used only after a person approved it at their own terminal; a changed skill asks again.

## 5. Where Terminal-Only keeps its content, and how each becomes layers

- **Standing rules** (`workflow_commands.txt`): `- **L1 Rule - `[L1-Debug]`:** `<full text>`` and, for a short form, `- **L1 Brief - `[L1-Debug]` (failed-code, ledger):** `<short text>``. A rule with a brief is two layers: `brief`, whose exit on any of its signals goes to `full`, and `full`, whose exit when none holds goes back to `first`. A rule without one is one layer. `(agent)` after the id becomes `for`, and its id gets `@agent`.
- **Cases**: `- **L1 Case - `[name]` (top or parent) when <trigger>:** `<text>``. A top case is a rule whose empty `trigger` layer opens, on its trigger words, the retained `open` layer; each sub-case is a layer opened from its parent by its own trigger, going `back` once handled; the whole rule goes `first` once the situation is handled.
- **Advisory rules**: `- **L1 Expandable - `[R-name]` (chat or signals):** `<text>``. An empty `waiting` layer opens `expanded` on its signals or, for `chat`, on words the AI reports; it goes back once it no longer helps.
- **Knowledge** (`knowledge/<tech>.txt`: a header, then per entry `## <id>` and `key: value` lines): one package per technology; an entry is a `title` layer (id and symptom) that opens the whole `entry`, with its fields in `data` (`tags` with exactly one confidence tag, `symptom`, `trap`, `fix`, `observed`, `variables`, `verified`, optional `versions`, `replaces`, `obsolete`).
- **Skills** (a folder with a `SKILL.md`: front matter with `name`, `description`, optional `metadata.terminal-only-tags`, then the body): a package with one rule whose `description` layer opens the `body`.

## 6. Tags

One official list (`knowledge/tags.list`) names every tag once, with its kind (`stack`, `area`, `workflow`) and its true equivalents (`py` for `python`). Tags make a package relevant to a session, and reach rules as `tag:<name>` signals, so a UI should offer only official names.

## 7. Problems

`problems` lists what does not hold together: a brief with no rule, a case whose parent is missing, a rule or case written twice, an exit waiting for a signal the code never sends, an exit to a layer that does not exist, `next` from the last layer, a layer nothing reaches, and a deeper layer with no way back out (no `back`, `first` or `discard` on it, on a layer it leads to, or on the whole rule). `--context-export` exits with 1 when the list is not empty, so it can guard a save in an editor or a build.

## 8. Import

`harness.py --context-import <file.json> [--dry-run]`, run in the project folder or with `--workspace <folder>`, takes a `terminal-only-context/2` document, one layered skill or a list of them. Everything is checked first (section 7's checks, official tags, ids), and nothing is written unless all of it holds; `--dry-run` only says what would happen. It exits with 1 when anything is refused.
- `core` must equal Terminal-Only's own rules, since those are edited in `workflow_commands.txt`; an equal core is reported unchanged, so a whole export imports back as a no-op.
- `knowledge`: each new entry (its `data`) goes to the knowledge inbox, where the harness repository's chat files it into `knowledge/<tech>.txt`. An entry the library already has is unchanged; one with the same id but other content is refused, since a changed entry takes a new id and `replaces: <old id>`.
- `skill`: written as a project skill folder `.agents/skills/<id>/` holding `layers.json` (the layered skill) and a `SKILL.md` (its name, description and layers in words, for hosts that read only SKILL.md). No chat uses it until the owner approves it at their own terminal with `--skills approve <id>`, and any later change asks again. A project skill of that name with only a SKILL.md is never overwritten.

## Using this outside a chat window

A system that builds every model request itself (an API layer, a bot backend) does not need Terminal-Only's compaction checks: it knows exactly what it sends. Per request it:
- evaluates its signals, steps every rule (section 2), and sends what each rule shows now, with its id;
- gives the model one tool to report a word exit (rule id, exit number, reason), and applies it on the next step;
- keeps each session's positions with the session, so a conversation picked up days later stands where it stood.
