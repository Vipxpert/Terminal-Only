# Context format: rules, knowledge and skills

Terminal-Only decides, on every turn, what an AI sees: which rules, how much of each, what it knows about a technology, and which instructions it may open. This document describes the data that drives those choices, so that another system (an app's AI layer, a bot, a device's backend) and an editor UI can read and write the same data. Terminal-Only is the reference implementation: what it does with each item is described here as the expected behaviour.

`harness.py --context-export` prints all of it as one JSON document (format name `terminal-only-context/1`). The JSON is the exchange format; the text files below are where Terminal-Only keeps it.

This describes today's format. It is being replaced by one mechanism, the layered rule, decided on 2026-12-09: see the README's "Layered rules" section.

## The idea in one paragraph

Context is assembled, not accumulated. A short set of rules is always present, each in its short form. A rule's full text replaces its short form only while a condition holds (something failed, a certain kind of work is going on). Rules for rare situations are not shown at all; only a one-line index of their triggers is, and the AI opens one when its trigger happens. Knowledge about a technology appears as titles when the work touches that technology, and in full only when asked for. Skills (longer instructions) are listed by description and opened on demand, and only after a person approved them. Everything carries an id, so a UI can show it, edit it and say why it is in the context right now.

## 1. Rules

A rule is one instruction the AI should follow. In the JSON:

| field | meaning |
|---|---|
| `id` | stable name, such as `L1-Debug` |
| `kind` | `rule` |
| `for` | who or when it applies: `always`, or one audience or mode (`chat`, `agent`, `git`, `nogit`, `campaign`, `steward`) |
| `text` | the full rule |
| `brief` | the short form shown by default, or `null` when the rule is always shown in full |
| `expand_when` | the signals that put the full text in place of the brief |

Expected behaviour:
- A rule with a brief is shown as its brief. While any of its `expand_when` signals holds, the full text is shown instead, marked as expanded and with the reason.
- A rule without a brief is always shown in full.
- A rule whose `for` does not match the current audience or mode is left out.

Signals Terminal-Only uses: `failed` (anything failed this turn), `failed-code` (a command failed or a change was rolled back), `failed-git`, `failed-scope`, `dirty` (unsaved work exists), `ledger` (a debugging record is open), `sessions` (more than one working session). Another system defines its own signals with the same meaning: a named condition the code can test before it builds the request.

In `workflow_commands.txt`:
```
- **L1 Rule - `[L1-Debug]`:** `<full text>`
- **L1 Brief - `[L1-Debug]` (failed-code, ledger):** `<short text>`
- **L1 Rule - `[L1-Harness]` (agent):** `<text for that audience>`
```

## 2. Cases

A case is a rule for one situation. Only an index of top-level cases is shown (each by its trigger); the AI opens the case when the trigger happens, and a case can have sub-cases that its parent lists, so detail unfolds in stages.

| field | meaning |
|---|---|
| `id` | the case's name |
| `kind` | `case` |
| `parent` | `null` for a top-level case, else the id of the case that lists it |
| `trigger` | when it applies, written as a situation ("when the user asks for a new page") |
| `text` | what to do |

In the text file: `- **L1 Case - `[name]` (parent or top) when <trigger>:** `<text>``

## 3. Expandable rules

Advice that is not always needed. The AI (or a signal the code detects) adds one to its rules with a reason, and drops it again when it no longer applies.

| field | meaning |
|---|---|
| `id` | such as `R-install-stale` |
| `kind` | `expandable` |
| `signals` | `chat` (the AI decides when it sees the trigger) and/or named signals the code detects |
| `text` | the advice |

## 4. Knowledge entries

A pitfall: something an AI keeps getting wrong about a technology, with the fix. Entries are found by technology and tags, shown as titles first, and read in full on request.

| field | meaning |
|---|---|
| `id` | stable name |
| `tech` | the technology it belongs to |
| `source` | the file it lives in, or `inbox` while it waits to be filed |
| `tags` | comma-separated, including exactly one of `high-confidence`, `medium-confidence`, `low-confidence` |
| `symptom` | what someone sees |
| `trap` | the wrong belief or the hidden cause |
| `fix` | what to do instead |
| `observed` | who saw it, where and when |
| `variables` | what is still unconfirmed |
| `verified` | how it was checked |
| `versions`, `replaces`, `obsolete` | optional: which versions, which entry it supersedes, whether it is retired |

In `knowledge/<tech>.txt`: a header (`# tech:`, `# detect:` words that show a project uses it), then one block per entry starting with `## <id>` and `key: value` lines; a line indented by two spaces continues the previous value.

## 5. Skills

A skill is a folder with a `SKILL.md`: YAML front matter (`name`, `description`, optional `metadata` with `terminal-only-tags`) and a body of instructions, plus any files the body refers to. Only the name and description are listed; the body is opened on demand. A skill from outside the project is used only after a person approved its exact files (a hash per file), so a changed skill asks again.

| field | meaning |
|---|---|
| `name`, `description` | what is listed |
| `layer` | where it came from: `project`, `personal` or `harness` (a higher layer hides a same-name skill below it) |
| `tags` | official tags by kind |
| `body` | the instructions |
| `hash` | the approval is tied to this |
| `warnings` | problems found when checking it |

## 6. Tags

One official list (`knowledge/tags.list`) names every tag once, with its kind (`stack`, `area`, `workflow`) and its true equivalents (`py` for `python`). Rules, knowledge and skills are matched to the current work through these tags, so a UI should offer only official names.

## 7. Problems

`problems` lists what does not hold together: a brief with no rule, a case whose parent is missing, a rule written twice for the same audience. `--context-export` exits with 1 when the list is not empty, so it can guard a save in an editor or a build.

## Using this outside a chat window

A system that builds every model request itself (an API layer, a bot backend) does not need Terminal-Only's compaction checks: it knows exactly what it sends. It keeps the rest:
- Build each request from: rules (brief or expanded by the signals of this request), the case index, matching knowledge titles, and skill descriptions, then the conversation.
- Give the model tools to open a case, a knowledge entry or a skill by id, rather than putting their full text in every request.
- Keep ids in what the model sees, so a person reading the request in a UI can tell where each part came from and edit it there.
