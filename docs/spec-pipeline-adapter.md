# Pipeline adapter: the plugin contract

A plugin drives a manual chat (one where the AI writes harness scripts for a person to paste) without the person copying anything. The plugin lives outside this repository; whoever builds and runs it answers for it, including for the terms of the chat service it talks to. The harness side is one command, `harness.py --pipeline-adapter`. Everything below is what a plugin can rely on.

## The plugin's jobs

1. **Start the chat.** The first message of a manual chat is the project's handshake: run `python harness.py --workspace <project folder>` and send its whole output as the first message. Without it the chat answers with a setup checklist.
2. **Wait for a whole reply.** Act only once the chat has finished replying. A half-streamed reply can hold half a script.
3. **Take the reply's text with its code blocks intact.** The scripts sit in fenced blocks as a PowerShell here-string (a line holding only `@'`, the script, then a line starting `'@ | python`) or a bash heredoc. The plugin passes the reply's plain text, not its HTML; the harness finds the scripts itself.
4. **Call the harness, one call at a time per chat:** `python harness.py --pipeline-adapter --chat <id> [--approve] [--changes ask|run]`, with the reply on stdin (UTF-8). `--chat` is any stable id for that conversation; it keeps one chat's repeat check apart from another's.
5. **Act on the one JSON line it prints** (the last line of stdout), as below, then go back to 2.

## The answer

Every answer has `action`. The rest depends on it.

| action | fields | what the plugin does |
|---|---|---|
| `send` | `text` (the harness output to send back), `kind` (`read` or `change`), `scripts` (how many ran), `loop_check` (true when the output asks the chat to answer in short lines) | Send `text` as the next message. |
| `confirm` | `script` (every script in the reply, joined), `asks` (up to 20 lines that need approval), `kind`, `detail` | Show the person `asks` (and `script` on request). On their yes, call again with the same reply and `--approve`; on their no, stop and let them write. |
| `stop` | `why`: `question`, `no-script` or `repeat`; `detail` | Do nothing more until the person writes in the chat. Then go back to 2. |

`stop` reasons:

- `question`: the chat sent a question turn, opened by `Question for you:`. It needs the person's answer.
- `no-script`: a reply with no harness script, such as a short reply after a loop check or a report that the work is done.
- `repeat`: the same script that already ran for this `--chat`. Sending its output again would loop.

## What runs without asking

A script runs on its own only when every line is a plain read: `@SESSION`, `@WORKSPACE`, `@SCRIPT`, `@PART`, `@PROBE`, `@GREP`, `@FIND`, `@XREF`, `@LIST_DIR`, `@HELP`, `@CONTEXT`, `@PLAYBOOK`, `@RULES`, `@PING`, `@VERDICTS find` and `@KB` (not `@KB add`). Anything else (a file change, git, an `@RUN` command, notes, sessions, `@UNDO`) comes back as `confirm`, because a reply can be steered by whatever the chat read, and nobody reads a script before it runs. `--changes run` lifts this for a person who accepts that risk; a plugin should never pass it on its own.

The scripts run exactly as a pasted script runs: the same scope, git and allowlist checks, and none of the auto-shell rules.

## Limits the plugin handles

- **Message size.** `text` can be long, and chat inputs have limits. The plugin splits or trims it; the harness does not yet.
- **One reply, several scripts.** A reply with `@PART 1/2` and `@PART 2/2` runs both in order, and `text` holds both outputs.
- **Failures.** A last line that is not JSON means the harness itself failed: show the output to the person and stop.

## Not in this contract

How the plugin reads or types into a chat, and which chat it drives, are the plugin's own business and stay out of this repository.
