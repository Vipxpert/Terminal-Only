# Auto-Shell Platform Evaluation Prompt (ChatGPT Handoff Template)

Reusable question template for evaluating any new coding-agent host, local LLM runtime, or IDE for **Terminal-Only (`llm_harness`)** auto-shell and swarm integration without re-inspecting `hooks.rs` and `adapters/capabilities.json` each time.

> Fill in `<PLATFORM>` (e.g. "LM Studio Bionic", "Cursor", "Windsurf") and paste the block below into ChatGPT.

---

## Copy-Paste Research Prompt

I want to connect **`<PLATFORM>`** (on **Windows**, plus Linux/macOS if relevant) to my **Terminal-Only (`llm_harness`)** auto-shell harness so models work on projects with the exact same guardrails as Claude Code, Antigravity, Codex, and OpenCode.

Please research the latest official documentation, releases, and GitHub issues and answer with exact version numbers, file paths, JSON schemas, and citations (distinguishing verified facts from unknowns):

### 1. Exact Product & Architecture
- What is **`<PLATFORM>`** (exact latest version, release date, official docs/repo/issue-tracker)?
- Does it run its own agent loop (shell/file tools), or is it an inference server / chat UI / plugin host?

### 2. Native Hook / Plugin Lifecycle (Terminal-Only's 3 Entry Points)
Terminal-Only's native Rust binary (`llm_harness.exe`) integrates with hosts via three lifecycle hooks:
- `--hook-pretool <agent>` (**PreToolUse**): inspects every tool call before execution and returns allow/deny + a denial reason string shown back to the model.
- `--hook-turn <agent>` (**UserPromptSubmit / PreInvocation**): runs before a model turn, receives workspace/cwd, conversation/session ID, user prompt, and transcript path, and can inject `additionalContext` (silent-by-default after turn 1).
- `--hook-stop <agent>` (**Stop**): fires when the agent's turn ends (so the desk tab flips from `CHAT WORKING` to `CHAT DONE`).

Questions:
- Does `<PLATFORM>` expose native lifecycle hooks or an external plugin API?
- What are the exact Windows config file paths, event names, stdin/stdout JSON schemas, and exit codes?
- Does it expose a stable `conversationId`/`sessionId`, `cwd`/`workspacePaths`, `lastUserInput`, and on-disk `transcriptPath`?
- Does it expose a context-compaction event or observable truncation signal?

### 3. Tool-Gating & Escape-Route Coverage (`adapters/capabilities.json`)
Inside a Terminal-Only workspace, **only** the exact harness pipe call (`llm_harness.exe --engine` with `LLM_HARNESS_AGENT` and `LLM_HARNESS_HOST_SESSION`) is allowed. All escape routes must be either `hook`-blocked or `none`:
- `harness-call`, `other-command`, `chained-command`, `here-string-escape`, `python-by-path`, `other-shell-tool`
- `read`, `search`, `edit`, `write`, `notebook-edit`
- `mcp-tool`, `subagent`, `web`, `unknown-tool`

Questions:
- Which built-in tools does `<PLATFORM>` expose, and do **all** of them pass through a pre-tool hook?
- Are there any `outside-hook` bypass routes (built-in web search, browser, direct file/folder attachments, internal sub-sessions)?
- Can built-in tools be globally disabled in favor of a single approved tool?

### 4. Headless CLI & Swarm Compatibility (Windows)
Terminal-Only spawns and resumes background swarm workers via CLI (e.g., `claude -p ... --resume <id>`, `agy -p ... --conversation <id>`).
- Does `<PLATFORM>` provide a headless non-interactive CLI, conversation resume by stable ID, and structured streaming logs on Windows?

### 5. Integration Path Comparison (Option A vs B vs C)
Compare and recommend the cleanest option on Windows:
- **Option A (Native Adapter)**: Hook directly into `<PLATFORM>`'s own lifecycle hooks/plugins.
- **Option B (Existing Supported Host + `<PLATFORM>` Local API)**: Point an already-supported Terminal-Only host (Claude Code `/v1/messages`, Codex CLI `/v1/responses`, or OpenCode) at `<PLATFORM>`'s local model API — keeping 100% of existing hooks, desk tabs, and swarm support with zero new adapter code.
- **Option C (Single-Tool MCP Wrapper)**: Disable built-in tools in `<PLATFORM>` and expose a single `run_harness` MCP tool wrapping `llm_harness.exe --engine` (flagging any missing lifecycle pieces: turn-start briefing, `Stop`, `@SAID` transcript, stable session ID, compaction).

### 6. Model & Protocol Reliability (for Offline/Local Models)
- Which models/quantizations and context-length settings reliably follow Terminal-Only's strict single-script grammar (`@SCRIPT`, `@FILE`/`@HUNK`, `=== OLD ===`/`=== NEW ===`/`=== END ===`) without emitting parallel tool calls or malformed JSON?
- Any open upstream bugs affecting tool calling, `parallel_tool_calls: false`, or long-running JSON output?
