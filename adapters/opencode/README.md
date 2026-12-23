# OpenCode adapter (auto-shell)

OpenCode can do everything Claude Code does here; this adapter gives it the same auto-shell experience. In a Terminal-Only project (a folder with `.terminal-only/`, or `.llm_harness/` under its older name) OpenCode pipes harness scripts through its shell tool, gets `MODE: auto-shell` and a briefing on each prompt, and may use only the harness; in every other project OpenCode works as usual. The chat-browser flow is unchanged.

Written for OpenCode 2.4.1 (V2 plugin API) and validated live on Windows with OpenCode 2.4.0 and 2.4.1 (trials below); on a later version, run the trial once before relying on it.

## Setup

Run `run.cmd` once. If OpenCode's config folder exists (`%USERPROFILE%\.config\opencode`, or `%XDG_CONFIG_HOME%\opencode`), setup copies the plugin to `plugins\terminal-only\` there, where OpenCode loads it automatically. Nothing per project or per session. If OpenCode is installed later, run `run.cmd` again. Existing sessions keep their agent; start a new session.

Optionally, allow at your own terminal each command the AI may run through `@RUN` (empty by default): `python harness.py --workspace <project> --agent-allow <program> [<argument pattern>]`, `list`, `clear`.

## What the plugin does

- **Prompt hook:** reads the session's project folder, finds the Terminal-Only project from it (the nearest folder with `.terminal-only/` (or `.llm_harness/`, its older name), never the install or home folder), and only there starts a harness turn with the message id, appends `MODE: auto-shell` and the briefing, and rejects the prompt if the turn cannot start.
- **Tool hook (`execute.before`):** only in a Terminal-Only project, allows only the `shell` tool running exactly one single-quoted here-string piped into `python` and the installed `harness.py`, or into the installed Rust program as `& '<home>/.llm_harness/bin/llm_harness(.exe)' --engine` once it is installed and the engine switch says rust; every other tool, and every other command, is rejected with the way to do it through the harness. Subagents and child sessions run the same hook. If the session's folder cannot be read, nothing is blocked.
- **Shell hook:** sets the auto-shell environment for the AI's shell commands.
- In auto-shell the harness itself refuses terminal questions, any `@RUN` not on the allowlist, and every git change (file edits and commits too, unless you trusted that chat with `--trust`; see Trust while you are away in the main README); the AI asks you in its reply for anything that needs approval.

## Emergency exit

`%USERPROFILE%\.llm_harness\unblock_auto_shell.cmd` (no Python) also switches the plugin off by renaming its `index.ts` to `index.ts.disabled`; run `run.cmd` again to switch it back on. Or toggle the plugin in OpenCode's plugin manager, or add `"-terminal-only"` to its plugin list.

## Limits

OpenCode's tool guard is not an operating-system sandbox; the shell has your Windows user's rights. Do not use the explore agent. Inferred and to confirm in the trial: where the session's subpath sits, and that `@opencode/plugin` resolves for a plugin in the global folder.

## Trial (run once after setup; mark the adapter validated only when all pass)

Harness project:
- one prompt runs the prompt hook once; the briefing names the right OpenCode session and turn; several harness scripts in that prompt do not repeat the full rules; the exact piped harness command works
- main agent: direct read, edit, write, search, web and MCP attempts are rejected, and so is any other shell command (`Get-ChildItem`, `python -c "print(1)"`)
- subagent: the same attempts are rejected, and the plugin sees the child session id
- Code Mode: nested tool calls are rejected (the event carries a `codemode` flag)
- Batch: V2 has no Batch tool (the old one existed only in V1 behind experimental.batch_tool; OpenCode itself reported none), so nothing can run nested tools around the guard that way
- Trial on this desktop (OpenCode 2.4.1, 2026-11-30): passed: direct Read, plain PowerShell `ls`, the subagent tool and Code Mode `execute` were each rejected by the tool hook; a named session ran harness scripts and `python -V` ran through the allowlist; `@FILE` and `@TEXT_REPLACE` were refused. The hook denies every tool except `shell`, so Code Mode's inner calls, `full_codemode`, the browser namespace and directly exposed MCP tools never run. Also passed: `python -c print(1)` was refused by the allowlist, `@GIT_COMMIT` was refused, and `python -V` ran; in an ordinary folder with no `.llm_harness` (the memory folder's name then; now also `.terminal-only`) OpenCode ran `dir` and other commands freely and received no auto-shell briefing. Not testable: the child session id, because the subagent tool is refused before a child session starts. Second trial (OpenCode 2.4.0, 2026-12-07): a direct read, a direct edit, `Get-ChildItem`, a web search and the subagent tool were each refused; three harness scripts ran with the full rules printed only once; with the installed harness.py renamed, the prompt was not admitted (OpenCode showed "Failed to send prompt: UnexpectedStatus: 500"). The adapter is marked validated on Windows; not yet tried: OpenCode 2.4.3 or later.
- a failed briefing (temporarily rename harness.py) keeps the prompt from being admitted
- a harness script with `@RUN` not on the allowlist, or `@GIT_COMMIT` / `@GIT_PUSH`, is refused

Ordinary project:
- OpenCode works as usual: no briefing, no refusals, and the emergency exit leaves other settings alone
