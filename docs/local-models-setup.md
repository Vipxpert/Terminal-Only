# Offline Local Models with Terminal-Only (LM Studio / Bionic + Claude Code CLI)

How to run an offline local model served by **LM Studio / Bionic** through **Terminal-Only** auto-shell hooks on Windows (zero cloud API calls, zero cloud quota).

## Architecture (Option B — Recommended)

Instead of chatting inside Bionic's own UI (which has no public `PreToolUse` / `UserPromptSubmit` / `Stop` hook lifecycle), use **Bionic / LM Studio** strictly as the local inference server (**Local Model API**) and keep **Claude Code CLI** (or **Codex CLI** `--oss`) as the agent host so all Terminal-Only native Rust hooks, desk tabs, `@SCOPE` locks, and `@UNDO` stay active.

```text
You <-> Claude Code CLI (Terminal-Only hooks + desk tab) <-> Local Model API (127.0.0.1:1235) <-> Local GGUF model
```

## Setup Flow (Windows, Verified 2026-12-31)

1. **Download & configure the model in Bionic / LM Studio**:
   - In **Local Model Defaults**, set **Minimum AutoFit context length** to `16384` (fits 6 GB VRAM cards like RTX 3050 alongside ~4.7 GB weights; use `32768` on 24 GB+ VRAM).
   - For stricter Terminal-Only `@SCRIPT` / `@HUNK` adherence, lower **Temperature** to `0.1`–`0.2` (default `0.7` increases syntax drift) and cap **Reasoning Budget** (e.g. `2048` instead of `8192`).
2. **Fix strict Jinja Chat Templates for Claude Code** (only needed if Claude Code returns `500 Error: Jinja Exception: System message must be at the beginning.`):
   - Open **Library -> `<model>` -> Advanced -> Chat Template**.
   - Find:
     ```jinja
     {%- if message.role == "system" %}
         {%- if not loop.first %}
             {{- raise_exception('System message must be at the beginning.') }}
         {%- endif %}
     ```
   - Replace the `raise_exception(...)` line with:
     ```jinja
             {{- '<|im_start|>system\n' + content + '<|im_end|>\n' }}
     ```
   - Save, then **Eject** and reload the model under **Loaded Instances**.
3. **Start the Local API Server**:
   - In **Local Model API**, toggle **Local API server** ON (Bionic defaults to `http://localhost:1235/v1`; LM Studio defaults to `http://localhost:1234/v1`).
   - Copy the exact model ID shown under **Loaded Instances** (e.g. `prism-ml/bonsai-27b`).
4. **Launch Claude Code CLI pointed at the local server** (note: **omit `/v1`** from `ANTHROPIC_BASE_URL`, because Claude Code appends `/v1/messages` itself):
   ```powershell
   cd D:\Work\Web\project\llm_harness
   $env:ANTHROPIC_BASE_URL = "http://127.0.0.1:1235"
   $env:ANTHROPIC_AUTH_TOKEN = "lmstudio"
   $env:CLAUDE_CODE_ATTRIBUTION_HEADER = "0"
   $env:CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC = "1"
   claude --model "prism-ml/bonsai-27b"
   ```
   *(Claude Code prints a harmless yellow warning `Model "..." isn't recognized` for non-Anthropic model names — it still sends requests locally to `127.0.0.1:1235`.)*

## Live Trial Findings (2026-12-31, RTX 3050 6 GB, `prism-ml/bonsai-27b` Q1_0)

- **What passed**:
  - Offline `/v1/messages` routing worked 100% locally after the 1-line Jinja template fix (zero 500s, zero cloud calls).
  - Terminal-Only `--hook-turn` briefed the model cleanly (`"I see this is a Terminal-Only project"`).
  - Terminal-Only `--hook-pretool` enforced strict safety across **49 consecutive malformed attempts** (`49 actions not run · permission denied`), blocking every bad command.
- **What failed / lessons**:
  - **1-bit (`Q1_0`) syntax drift**: `Bonsai 27B Q1_0` (at default `Temperature = 0.7`, `Reasoning Budget = 8192`) repeatedly invented wrong PowerShell wrappers (`@'\n$engine = ...`) instead of copying the exact one-line pipe format required by `--hook-pretool`, looping 49 times over 9m 45s until hitting `API Error: Failed to generate a valid tool call`.
  - **Trial #2 (`Temperature = 0.15`, `Reasoning Budget` capped, `32,768` ctx)**:
    - Lowering temperature made `Bonsai 27B Q1_0` loop **verbatim** on the exact same broken command 10+ times, then stall thinking for 8m 5s. Confirmed that 1-bit `Q1_0` is not viable for strict agentic harness loops on a 6 GB GPU; test a 4-bit (`Q4_K_M` / QAT) 7B–12B model next instead.

## Harness Friction Backlog (logged here due to `docs/backlog.md` parked-branch cascade)

- **2026-12-31 (`rust/crates/harness-core/src/engine/r2/hookpretool.rs:41-55`)**: (1) Line 49 only accepts single quotes around the binary path (`^&[ \t]+'([^'\r\n]+)'[ \t]+--engine$`) and line 52 only checks `llm_harness(\.exe)?'?(?:[ \t]|$)`, so a valid multiline here-string piped into `& "C:\...\llm_harness.exe" --engine` (double-quoted path) misses both checks and falls through to line 55 with the misleading generic error `"the command is not one here-string piped into the harness"`; (2) the rejection hint prints single-line `@'<script>'@ | & '...' --engine` without the newlines PowerShell here-strings require after `@'` and before `'@`, causing weaker/local models to take `@'<script>'@` literally and loop endlessly. Fix: accept double quotes (or report the exact quote error) and show a valid multiline `@'\n...\n'@` example.
- **2026-12-31 (`docs/backlog.md` parked-branch cascade, `rust/crates/harness-core/src/engine/r2/guard.rs:196`)**: Even though `docs/backlog.md` is in `DEFAULT_SHARED_FILES` (`r2/scopes.rs:168`), editing it on an active trust checkpoint triggered sequential `[REFUSED]` parked-branch gates one branch at a time (`cli-redesign`, then `swarm/harness-leader/mcpedit-developer`, cascading across ~12 `swarm/harness-leader/*` branches that share commits touching `docs/backlog.md`). Fix: exempt shared files properly (use `is_shared_file` instead of `shared_edit_ok`, or allow-parked by shared file / batch) so logging a backlog entry never requires a dozen `--allow-parked` confirmations.
