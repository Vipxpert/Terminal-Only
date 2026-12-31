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
  - **Two things to try next before writing any harness changes**:
    1. Lower **Temperature** to `0.1`–`0.2` and **Reasoning Budget** to `2048` on `Bonsai 27B`, or test a **Q4_K_M** 7B–14B model (higher bit-precision often obeys exact literal command templates far better than 1-bit `Q1_0`, even with fewer parameters).
    2. If local models still struggle with exact PowerShell quoting in `Bash`, consider a small **bounded-retry / exact-copy** hint or a dedicated local-model benchmark before wiring offline swarm workers.
