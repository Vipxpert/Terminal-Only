# Terminal Only (Chat Interface LLM Harness)

<p>
  <a href="https://github.com/Vipxpert/Terminal-Only/stargazers"><img src="https://img.shields.io/github/stars/Vipxpert/Terminal-Only?style=flat" alt="GitHub stars"></a>
  <a href="https://github.com/Vipxpert/Terminal-Only/commits/main"><img src="https://img.shields.io/github/last-commit/Vipxpert/Terminal-Only" alt="Last commit"></a>
</p>

Where there is a terminal and an AI, you can maintain a whole mega code project.

<p align="center">
  <img src="docs/assets/banner.png" alt="Terminal Only banner" width="100%">
</p>

## A TLDR by me (not AI)

Terminal Only answers these questions that seem big but are very simple:

If any big-corp AI disappears from this world, or even if a machine dies, or if an OS is unreliable, can you still code with the same quality and how fast would you set everything back up?

After all that, can your AI still grow with your project and become your partner full of experience like an old friend?

The solution is here.

Introducing just

**Terminal ONLY**

A multi-platform CLI that pipelines AI's inputs and outputs, figures out the exact state of the AI's context, and injects rules only when needed.

Underneath is a mega infrastructure of roles and scopes orchestration between multiple AIs, no matter what platforms.

## Quick Start (2 minutes)

1. **Prerequisites:** [Git](https://git-scm.com/) and [Rust (`cargo`)](https://rustup.rs/) (to build the native binaries on first install; Python 3 is only needed for agent host hooks/tests).
2. **Clone & install:**
   - **Windows (PowerShell):**
     ```powershell
     git clone https://github.com/Vipxpert/Terminal-Only.git llm_harness
     cd llm_harness; .\run.cmd
     ```
   - **Linux / macOS:**
     ```sh
     git clone https://github.com/Vipxpert/Terminal-Only.git ~/llm_harness
     sh ~/llm_harness/run.sh
     ```
3. **Start working:**
   - In the menu, choose **Initialize project** on your repo folder.
   - **Auto-shell** (Claude Code, Antigravity, Codex, OpenCode): just open a chat in your initialized project — the installed hooks brief the AI automatically, and the **Desk tab** / **Web UI** (`llm_harness --ui`) let you approve edits or review trusted checkpoints with one key.
   - **Manual chat** (any web chat): paste the handshake output into your chat along with your requirements, then run each script it writes.

Full setup details (including Codex Python notes and optional Docker/CBM): [Install (once per machine)](#install-once-per-machine) and [Start a session](#start-a-session).

## A (TSNEMP) Too Short Not Enough More Please by me, not AI

### Either a manual chat or an autonomous shell chat can apply code extremely quickly with nothing but Terminal Only.

- **Manual chat:** the AI writes scripts that use Terminal Only to navigate the project and apply batches of edits, work that would otherwise have you browsing files, hunting for the exact code and applying it carefully. You paste the script into the terminal and bring the output back to the AI, in a loop, until the requirements are done.
- **Auto-shell:** the AI runs Terminal Only silently in its own thinking process. It loops until it is done, then comes back and reports what has been done; commit markers set during auto-shell runs make undoing the whole batch quick and easy. Terminal Only enforces rules so it can only test inside an isolated Docker environment with no internet (except while it installs dependencies), or, without Docker, run only the commands you allowed. It is read-only by default and writes only under your guidance, which you can unlock with trusted auto-shell mode. (this mode is proven with Claude Code, and with Antigravity, OpenCode and Codex on Windows).

Terminal Only works with what is already made to talk to you clearly: the chat websites. If you want it autonomous, trusted auto-shell is a silent script-executor mode. Because it batches many actions into one big script, it stays manageable, unlike thousands of edit turns where you have to expand hundreds of dropdowns to view full contents by hand and action logs overflow your screen. Fewer turns also mean less computation and lower cost.

### No IDE, no MCP server, no pile of plugins, just any AI with Terminal Only

Terminal Only relies on the local code graph [CBM](https://github.com/DeusData/codebase-memory-mcp) (recommended by my senior) to search code relationships efficiently (it reportedly saves 99% of context in later runs of a code session, per the original repo), plus tree files that branch out files -> classes -> methods -> comment anchors and describe what they mean. That makes an MCP server unnecessary: the orchestration is all built into Terminal Only's output. Because it's all-in-one, adjusting it to work with any workflow is super simple and maintainable. Because Terminal Only is the only thing needed in the entire workflow, it doesn't refrain from scaling into any single category, unlike the dedicated plugins.

You need no IDE either, because you don't even need to read code, and no VS Code-based agent app like Antigravity or Codex. Just any AI. You observe the product and lay out the requirements.

### You don't have to remember syntax, and the AI talks to you in plain words

The AI remembers how to use Terminal Only, you only remember which features Terminal Only has (or doesn't). Terminal Only helps the AI take notes, keep to-dos, put verdict marks on documents, spot a task or feature that needs planning, keep a bug ledger, message other chat sessions, act as an advisor... Most of this is already automated.

These features are automatically run by the AI when needed:

- to-do notes
- a bug-tracking protocol for bugs that persist
- keep track of and lay out a detailed plan and architecture
- chats on the same project can message each other
- a new chat taking over a dead one's session (you confirm)
- chat addresses kept as reminders (a wrong one doesn't break the flow, it's just a label)
- knowledge follows the files: reading or changing a file brings back the pitfalls the session already learned for its technology, or says the library has some it hasn't read, and after a compaction only the knowledge for the files still being worked on comes back
- a to-do written under an earlier aim is flagged (`[TODO BEHIND]`) until the AI brings it in step, and every item gets done without asking you which comes first
- a rule for a rare situation brings the syntax of the commands it needs, so the AI never hunts for them
- splitting work into a new chat is one paste: `@SPLIT` prints the new chat's first script, you paste the same output into the chat that split and into a new chat, and each follows the line addressed to its role; the new chat sends that script, whose `@HANDSHAKE` prints the syntax card and the rules, so it needs no separate handshake

These features require your decisions:

- a chat taking over (merging) or borrowing another chat's session needs your answer at the terminal, for when something went wrong with the original chat (token exhaustion, context loss, accidental deletion, or offloading the work to a more capable chat); creating, splitting, claiming and unclaiming sessions the AI does by itself when the rules call for it
- a session can act as the project's advisor (@ROLE advisor, one of the roles workflow_commands.txt defines beside worker and leader; a chat picks its role once and only the user changes it): it claims only docs/, changes no code, builds self-contained HTML mockups in docs/prototypes/ to settle a look before specs go out (changed with hunks, a variant copied with `@NEW_FILE /<new> from /<old>`, never resent whole), guides other chats by message (workers send it their requirement and design questions instead of asking you) and can read an untouchable source project through @ATTACH (used in real work: an advisor chat guided a clone project)

If something should have run and did not, the rules have a gap: simply tell it to do the job manually. It's likely the note taking, the bug-tracking protocol activation and so on, but manually.

### Maintaining code from any device is the same: easy, extremely quick, local, no remote control

Terminal Only is simple: installing it is double-clicking the run script and waiting. The same script starts a session: you initialize your project folder and copy what it prints to the AI along with your requirements.

Because Terminal Only keeps the orchestration state in git, and your chat session lives online (except local auto-shell sessions), working on the same project from any machine with Terminal Only is the same. It takes under 2 minutes to install and get the basic features working, with no dozens of plugins and no compatibility issues: Terminal Only is all your code needs. Even if a chat is lost, a new chat inherits the old chats' work with ease through the notes, verdicts, docs and CBM they left behind.

### Linux and Windows work the same

Terminal Only works across Linux and Windows with no fundamental difference in how it operates, simply because it's one self-contained program built for both. That also means there is no reason it couldn't work on an Android phone too, using Termux with file-write permission: with a phone and a cheap AI chat subscription, you could host a whole repository and maintain a mega website without compromising against a desktop, because the work is mostly copy-paste and plain text, and needs no IDE.

### Extreme savings on tokens and context

State drift and hallucination are almost impossible. It works stably even on the lowest-tier models (like Gemini Hydrogen Medium), and runs Opus 5.5 High, fine with Extra too on the lowest Claude subscription for the whole day without ever running out of tokens, thanks to compaction awareness, adaptively briefed rules, smart readings, fact taggings and silencing the agent's gibberish.

- **Adaptively briefed rules:** Terminal Only gives the AI rules, but not all of them: only when the AI needs them, through a set of briefed rules like "in case of ..., expand this rule". It also sends instructions on programmatic failures and on specific cases that only happen occasionally, matched to the kind of failure: a failed command opens the debugging and knowledge rules, a failed git step the git rules, a refused scope the session rules. Traditional agents instead carry one fixed set of rules prepared for every kind of situation, repeated every time: it either overwhelms the AI with variables or cuts its capabilities short, and that is inefficient even with context caching. On occasional conflicts, they have to work it out from their training, search outside, or wait for your manual guidance.
- **Compaction awareness:** Terminal Only sends the rules once, and again only each time the AI forgets them, instead of always reminding it. It marks the rules with a nonsense gibberish string that lures the compactor into deleting them; once that string is absent from memory, the AI immediately recalls all notes and rules with a memory-refresh command. With the rules in memory only once, there is never a conflict over which copy to follow and which to skip, so the thinking becomes one linear conclusion that gets context-cached, and following your orders becomes as simple as an if-else. Context caching only saves work on old text; duplicated rules appended to the latest message are new text that the cache cannot help with.
- **Experimental context mode (off by default):** keeps every auto-shell output under the host's tool-output limit, pages the rest with `@MORE`, and lets only the rules that never change ride on compaction awareness. Switched off on 2026-12-14, because agent hosts never let the harness move the changing context to the latest message; what it could do with that, and why it cannot here: [Experimental context mode](#experimental-context-mode-off-by-default).
- **Smart reading:** Terminal Only warns the AI against stale reads, when related code might have changed, and against fragmented reads, which leave messy context with small chunks of code scattered everywhere in memory.
- **Fact taggings:** the AI tags each claim a decision rests on [validated] when it checked it in this chat (a file read, a test run, a doc fetched, a source you gave) and [optimal] when it rests on its training, an earlier note or an inference. [validated] covers only what the check itself showed: three successful HTTP responses validate those responses, not that the library behind them ran, so a conclusion drawn past the check stays [optimal].

### Some other features

- Automated git actions, with commit-lint standards and an automatic conflict resolver; `@GIT_PICK <commit> [<commit> ...] onto <branch>` copies commits onto another branch in a temporary worktree (this checkout, its branch and anyone's uncommitted files stay as they are; a conflict or a failing check changes nothing; onto main, master or a protected branch, and always in auto-shell, it opens in your desk tab, where one key picks and pushes); a merge (`@GIT_MERGE`) and the keep of trusted work run the project's checks on the merged result first, and a PARKED line names unfinished work pushed from another machine
- Session coordination, session borrowing when a chat breaks, and an advisor session mode that builds prototypes and explores another tech stack without overwhelming the other session
- Safe mode, which adds no docs or Terminal Only state to the project's git tracking but still applies code normally
- Undo, and a recycle bin for deleted files
- Code-aware for C, C++, C#, Java, Kotlin, Scala, Go, Rust, Swift, Dart, PHP, Python, JavaScript, TypeScript and Vue; edits any other text file safely (SQL, Lua, CSS, HTML, XML, YAML, shell, PowerShell...)
- Layered rules: rules, cases, knowledge and skills share one format that moves a rule layer by layer as the work goes, exported and imported as plain JSON so other apps and an editor can use the same files (see [Layered content](#layered-content-decided-2026-12-09-rebranded-2026-12-23))
- An unfinished-work report at the very end of every output, just above PASTE IT INTO: which sessions hold changed files not committed, waits, hand-outs or trusted commits not reviewed yet, or one line saying none (the menu's Chats and sessions > Unfinished work, or `--unfinished`, lists them with the chat to continue each in)
- A desk tab per chat on Windows: a full-screen view of the chat's changes and its thinking, where the scripts that wait for you are previewed like an editor's diff and answered with a key (see [The desk tab](#the-desk-tab-windows))
- A web page of the same workspace: every session is a card in one tree, with its role, its files, its output and the answers it waits for, so you can follow and answer all your chats from one place (see [The web page](#the-web-page))
- Teams: a leader chat proposes who works on what, you approve it by name, and each worker gets its own branch and folder, while the leader reviews and merges (see [Auto-shell](#auto-shell))
- What a chat remembers: a view of what its context should still hold since its last compaction (code read and written, test and command output, searches, rules), each piece with its size and whether its file changed since; open it with the Context button in a session's drawer on the web page, "What a chat remembers" in the menu, or `llm_harness --context-view` (the chat itself uses `@CONTEXT held`)
- Fallback prefetch: when a new chat takes up a session nobody prepared reads for, the harness builds them from that session's own record: changed files first, then what its last runs were for
- Backup, restore, reset and uninstall for a project or the whole harness, from the menu or one command (see [Backup, reset & uninstall](#backup-reset--uninstall))
- Reaching a working chat without waiting for it to stop: tell it something from the menu's Chats and sessions > Message a chat (or `--tell <session> "<message>"`), and what you run at your own terminal (`--trust review` and the like) shows in its next footer, so you need not paste it

## How was Terminal Only started?

I prefer cheap subscription usage over most traditional agents.

I can't stand preparing a careful plan first due to trust issues, then leaving an agent running for 15 minutes on a task, constantly printing out jargon that I can't understand at a speed I can't even read, only for it to fail somewhere I can't catch mid-way, then run out of tokens.

I prefer the way the chat websites are made to output something that people can read by default. I don't prefer the way the agents are aligned to overwhelm people by default. It traps people in a loop of spending more tokens until it works.

The cost of aligning the agents back to normal would definitely be something (unmeasured), but it is surely not as simple and singular as this entire code base, which makes debugging and instant updates easy and eliminates compatibility issues. Configuring an agent takes dozens of plugins and orchestrators to make it reach this state. For me it's an obvious burden, but there is a trade-off: those dedicated plugins might have standardized implementations over this demand-adaptive design.

It turns out agents can operate this harness naturally: clients like Claude Code or OpenCode run its scripts themselves, so you keep readable replies without the copy-paste, and auto-shell keeps them inside its rules.

## How was the logo of this app created?

It was made by Gemini using this prompt:

> Generate for me an image with a bunch of generated by Gemini watermark everywhere so they don't know if it's made out of Gemini or not. The official fainted white watermark. Simplistic and official, no word, just the logo everywhere.
> Make this a square logo can you?

---

_Below is VLRIYWTJ (Very Long Read If You Want Technical Jargon) by AI, not me anymore :((_

## Native Rust CLI, Web UI & Recent Architecture (v3.21)

Terminal Only's primary runtime is a standalone, zero-Python **Rust workspace** under `rust/` (9 pure-Rust crates: `layered-content`, `scoped-edit`, `harness-core`, `harness-tree`, `harness-rules`, `harness-git`, `harness-desk`, `harness-mcp`, `harness-cli`; its unit tests run with `cargo test --manifest-path rust/Cargo.toml`) compiled into `llm_harness` / `llm_harness.exe` + `llm_harness_engine`. `harness.py` remains in-repo strictly as a frozen reference (`LLM_HARNESS_NATIVE=off` fallback only; all new features and fixes go into `rust/`).

- **Interactive launcher & browser Web UI (`run.cmd` / `run.sh`)**:
  - Running `run.cmd` (Windows) or `run.sh` (Linux/macOS) opens one arrow-key menu (`llm_harness --menu`): Up/Down moves the pointer and the description below follows it, Enter opens, Esc goes back, q quits; over a pipe the same options come as a numbered list. The menu and the web page draw on one action list (`harness-desk/src/actions.rs`), where each action says whether the terminal and the web page have it, or why not (`--install-only` is guarded so updates never launch a menu or server).
  - `llm_harness --ui [--port N] [--lan] [--no-open]` (one at a time: a new one takes over from the one that runs, and open pages refresh themselves after an update; from a terminal it runs in the background, `--ui --stop` or Harness > Stop the web UI ends it, `--foreground` keeps it in the window) starts the local `127.0.0.1` + bearer-token Web UI server (serving `/assets/*` with an embedded `logo.png` fallback so the header logo renders in any workspace) and opens the browser; `--export-ui <dir>` exports the Phase 1 static `projects.json` + `homeData.js` bundle. A chat's console on the page is its desk tab: it shows the waiting script with its preview, answers it with the same keys, shows the run's output as it comes, and opens by itself when a chat asks.
- **Privileges, roles & multi-session conflict safety**:
  - What a session may do is a set of 3 privileges (`worker`, `advisor`, `leader`), enforced via `--session-role` and `@ROLE` with held-scope guards; what it is for is its role, a preset such as `ba` or `ui-advisor` or your own words, with what it delivers and when it ends (see [Roles](#roles-mode-x-territory)).
  - **Pre-edit & pre-commit dirty-file guards**: per-session `dirty_files` attribution blocks sibling edits even after the holder moves its active `@SCOPE`, safely auto-clears stale attribution when `git status` is clean (never touching live uncommitted code), auto-queues deduplicated `[CONFLICT NOTICE]` alerts in the holder's next output, and auto-emits `[UNBLOCKED]` notices to waiting sessions on commit, release, or handover.
  - **Portable project & machine policy**: `--work-mode [one-machine|solo|collab]` and `--portable-sessions [on|redact|off] [--local]` keep project defaults in `.terminal-only/git.json` with optional per-machine overrides.
- **Zero-Python host hooks, timeout-guarded `@RUN`, `@REDO` & self-updater**:
  - Native `--hook-pretool <agent>` and silent-by-default `--hook-turn <agent>` (with automatic `agent_turn_rs.json` turn advancement) replace Python host hook scripts.
  - `@RUN` runs with `LLM_HARNESS_RUN_TIMEOUT` process-tree termination (`taskkill /T /F` on Windows, direct POSIX `kill(-pid)` syscall on Unix) and head-40/tail-120 output clipping; scripts are saved pre-execution so failed `@HUNK` runs can always be replayed via `@REDO` (with `@TREE sync` defaulting empty/`/`/`prune` targets to `/docs/trees/tree_master.txt`), and `@RULE_GO` persists cursors in `layered_rs.json`.
  - `--update [--repo O/R] [--dest P] [--dry-run]` downloads and atomically installs the platform binary from GitHub Releases (`--release-asset` prints the current OS/arch asset name).
- **Team Preview & Approve (`@TEAM` / `--team` / Web UI)**:
  - Upfront solo-vs-team evaluation (`@TEAM eval|propose|show|approve|launch|reject`, CLI `--team`, menu **Waiting for you > Team proposal**) with plain-text terminal and interactive Web UI preview, one-click approval that creates isolated `swarm/<leader>/<member>` worktrees inheriting `work_mode`, and automatic leader inbox wakeup (`[TEAM APPROVED]` / `[TEAM REJECTED]`).
- **Read-only `@PREFETCH` warm-up on `@SPLIT` and `@UNCLAIM`**:
  - Attach a quick, strictly read-only `@PREFETCH [<session>] ... @END_PREFETCH` block (`@PROBE`, `@GREP`, `@FIND`, `@LIST_DIR`, `@XREF`, `@GIT_STATUS`, `@KB`) to any `@SPLIT` or `@UNCLAIM` using only what the current chat already knows plus obvious next-turn probes (a fast head-start to save 1-2 warm-up turns, not an upfront deep-dive before splitting); mutating directives are refused, output is suppressed in the handover chat, and the queued probes execute once automatically when the next chat claims the session (works in both auto-shell and manual chat).
- **Unattended / `"I'm going off"` routine & Web UI / HTML CLI polish**:
  - Built-in `[unattended]` layered case (`"I'm going off"` / `"I'm going to sleep"`) front-loads `--trust` and blocking preference decisions before you step away, holds commits/`--trust review` until the end, and logs all gaps/nuances.
  - Web UI / HTML CLI adds single-line right-fade horizontal scroll (replacing `...` truncation), a collapsible Session Tree header bar, an **Initialize project** modal with native OS folder picker (`/api/workspace/pick`, `/api/workspace/init`), and **Copy `@HANDSHAKE`** inside the `"You"` root node sidebar.
- **A project's memory folder is `.terminal-only`** (it was `.llm_harness`, a name another tool could use too). A project is moved once, on its first run with this version; a tracked folder is moved in one commit of its own, and `.gitignore`, `.gitattributes` and `info/exclude` gain a line for the new name beside each old one. The machine's own folder, `~/.llm_harness`, keeps its name:
  - `harness_core::storage` validates Terminal-Only marker files (`git.json`, `tokens.json`, `verdicts.json`, `goal.txt`, `notes.md`, `sessions/*.json`) before migrating legacy `.llm_harness/` directories to `.terminal-only/`, skipping foreign or empty `.llm_harness/` directories untouched.
- **Cached local dev loop & CI releases**:
  - `rust/dev.cmd` / `rust/dev.sh` run fast incremental builds via persistent named Docker volumes (`llm-harness-cargo-registry` + `llm-harness-cargo-target`), `rust/build.cmd` automatically falls back to Docker `x86_64-pc-windows-gnu` cross-compilation when `cargo` is not on Windows `PATH`, and `.github/workflows/rust-release.yml` runs Windows + Linux `cargo test` and publishes tagged `v*` binaries.
- **Team evaluation, `@TEAM` proposals & dropped 2-worker cap** (`docs/plan.md` decision 3):
  - `r2/team.rs` evaluates upfront whether a requirement fits `solo` (handle normally) or `team`, discovers reusable idle existing chats (no held scope, handoff, wait, or pending review), stores proposals in a single `team.json` record, and renders shared text previews for both desk UI and manual terminal (`N031`).
  - `@TEAM [list | show <id> | eval <req> [| <paths>] | propose <id> | <req> [| <paths>] | drop <id> | <member> | swap <id> | <member> | <new|reuse> | approve <id>]` wires the full flow (`approve` routes to the desk tab in auto-shell and `[y/N]` in manual terminals); the `[leader]` role starts new requirements with `@TEAM eval`.
  - The hardcoded `SWARM_CAP = 2` limit in `r2/swarm.rs` is dropped in favor of the approved `team.json` proposal size.
- **Clearer multi-session messaging & coordination**:
  - Every incoming message under `=== MESSAGES FOR THIS SESSION ===` is tagged with its sender's wait requirement (`[BLOCKING -- reply with @MESSAGE ... | re M-xxx <answer>]`, `[REPLY REQUESTED ...]`, `[ACK REQUIRED ...]`, `[ACK REQUESTED ...]`, or `[FYI -- @MSG_ACK only]`).
  - Auto-shell permits non-blocking `@MESSAGE <sibling> | <text> | wait none` check-ins to claimed sibling sessions (paired with a proactive pre-edit sibling check-in rule in `workflow_commands.txt`).
  - Plain `re M-###` replies still create no wait by default (avoiding reply chains), and an explicit `| wait reply|ack|both` now overrides that when a reply asks a follow-up question.
- **Shared files, sandbox caching & Windows/desk reliability**:
  - Shared project-wide files (`shared_files` in `.terminal-only/git.json`, defaulting to `CHANGELOG.md`, `docs/backlog.md`, `docs/trees/tree_*.txt`, `rust/Cargo.lock`) auto-commit when edited cleanly and release bare whole-file scope claims right after (`r2/scopes.rs`).
  - `@GIT_PUSH <branch>` pushes the branch this folder's trust checkpoint started from (`main`, or a swarm integration branch checked out nowhere) after your `y` in the desk tab; asked for from the wrong folder, it names the right one. A git command the harness would refuse anyway (`@DESK --run git push ...`) is refused before you are asked, with the directive to use.
  - A project's worktrees each keep their own sessions, but the same chat under the same session name keeps its role in all of them.
  - `SANDBOX_CACHE_ENV` caches `CARGO_HOME` (`/cache/cargo`) in the shared `llm-harness-cache` volume and sets `CARGO_TARGET_DIR=/tmp/cargo-target` on the container's native Linux filesystem (avoiding slow Windows bind-mount linking and 300s test timeouts), while `SandboxBusyGuard` / `wait_for_sandbox_idle()` wait for active sandbox `@RUN` commands before `sandbox_stop()` so `--trust review` does not kill an in-flight command with exit 137.
  - Reliability fixes: `desk_open()` uses heartbeat-aware `desk_tab_alive()` waits, verifies/opens the tab before queuing items (preventing older tabs from grabbing refused scripts), and reports busy vs. stamp-mismatch tabs; default `LLM_HARNESS_DESK_WAIT` is `900s` (15 min) so slow answers and Docker builds wake automatically; `rust/build.cmd` renames a running `llm_harness.exe` aside (`:cli_aside`) on Windows; `@WAIT_MSG inbox` polls `peer_messages.json` so cross-worktree redirected replies wake listeners immediately; Claude Code PowerShell harness calls and deduplicated hook installs work natively; `@REDO` expands before `WORK MODE`, prune, `desk_send`, and untrusted-edit guards; multiline or `> 4000`-char PowerShell `@RUN` / `@RUN_BLOCK` commands run from a temp UTF-8-BOM `.ps1` file (avoiding `WinError 206`); `r1/checks.rs` skips Windows Store `WindowsApps` `python3` alias stubs and exit `9009`; `verdict_provenance()` formats confirmed dates in local time; and `r4b/mainrun.rs` emits `[CHECKPOINT UPDATED]` when a concurrent review moves the branch mid-run.
- **Manual-chat `@CONFIRM`, `@RELEASE`, role clarity, low-disk guard & Web UI tree polish**:
  - `@CONFIRM <reason> ... @END_CONFIRM` (manual chat only): append follow-up directives (e.g. `@GIT_PUSH`, `@GIT_COMMIT`, `@GIT_TAG`, `@RUN`) with a reason so the user reads the script output and confirms `[y/N]` in the same terminal run without spending an extra AI turn (automatically skipped in auto-shell or when an earlier step fails).
  - `@RELEASE <chat>` (manual terminal `[y/N]` and auto-shell `@DESK --release <chat>`) frees stale or dead session locks without raw CLI handoffs (`N031`).
  - Role clarity: `THIS SESSION` headers display effective write permissions (e.g. `advisor (docs/** only)`), `@ROLE` runs before `@SCOPE` in the same script, and role refusals print actionable recovery commands.
  - `=== LOW DISK SPACE ===` footer warning fires whenever workspace or home disk free space drops to `<= 0.8 GB` so chats can react before Docker/Rust fills the disk.
  - Web UI Session Tree polish: native CSS `zoom` keeps zoomed cards and SVG edges crisp, `Role`/`Lens`/`State` (including `working` and `idle`) use compact multi-select dropdowns with exclude toggles, clicking the `Session tree` heading collapses/expands the header bar, and dedicated `Notes`, `Knowledge`, and `Skills` pages are specified in `docs/specs/web-ui-management-pages.md`.
- **Anchor-relative & cross-layer range scopes (`r1/scope.rs`)**:
  - Shared by `@SCOPE`, `@HUNK`, and `@PROBE | Scope`: target a single line or slice relative to any symbol/comment anchor (`Anchor +5`, `Anchor -2`, `Anchor +2..+10`, `Anchor +2..<+10`) or span across any two anchors regardless of nesting layer (`ClassA.method .. # Stage: cleanup` inclusive, `AnchorA ..< AnchorB` exclusive, and combined offsets like `ClassA.foo +2 .. ClassB.bar -1`).
- **Parked-branch & `main`-drift file safeguards (`r1/footer_more.rs`, `r2/guard.rs`)**:
  - Refuses edits touching files modified on an unmerged parked remote branch (surfacing `INSIDE YOUR SCOPE:` in the `PARKED:` footer) or — when working on a non-`main` branch — files modified by newer commits on `main`/`origin/main` (or `master`/`origin/master`), safely skipping active merge/rebase/cherry-pick states, shared merge-driver files, `.llm_harness/`/`.terminal-only/` memory, and branch-only files. Explicit override: `--allow-parked <ref>` (`@DESK --allow-parked <ref>` in auto-shell).
- **LAN device address rediscovery (`N059`, `r1/lan.rs`)**:
  - Diagnoses failed private-IPv4 SSH/network `@RUN` commands (with optional disconnected project-drive hint), remembers device MACs machine-locally from the OS neighbour table on successful runs (never committed), suggests a moved DHCP address from the local neighbour table without network scanning or auto-switching, and names the router DHCP reservation fix once.
- **Standalone `layered-content` & `scoped-edit` crates + provenance-tagged `@XREF` / Graphify**:
  - `rust/crates/layered-content` (layered content engine: layered rules, cases, skills, notes, knowledge + hybrid boolean exits) and `rust/crates/scoped-edit` (multi-language scope resolver, exact/fuzzy/elided hunk matcher, `=== LINE EDITS ===`, `@TEXT_REPLACE`, `copy_range`, CPython-compatible `difflib`, and atomic writes) are stateless, zero-harness-dependency crates (`regex` + `serde_json` only) with `--stream` JSON stdio bridge binaries for Go/Python/TypeScript/C# snap-in, wired directly into `harness-core` as single sources of truth.
  - `@XREF` reports `[DIRECT]` / `[INFERRED]` / `[AMBIGUOUS]` / `[RUNTIME]` / `[TEXT-FALLBACK]` evidence provenance, index freshness/coverage metadata, `@XREF <sym> | tests`, `@XREF status`, and a zero-Python Rust reader for optional local Graphify `graph.json` (`@XREF <topic> | related`).
- **Cross-repo verbatim copy & unified `@ATTACH`/`@PEER` coordination**:
  - Copy files or folders verbatim across projects with `@NEW_FILE /<dst> from <project>:/<src> [| replace]` (accepting both `:` and `::`, skipping `.git`/`target`/`node_modules`, recoverable via `@UNDO`) or snap a scope into an existing file with `=== NEW FROM === '<project>:/<path>#<scope>'` inside `@HUNK`, with automatic warnings if the sibling repo is not on `main`/`master` or has uncommitted changes.
  - `@ATTACH` runs before copy expansion (single-turn attach+copy), `@MESSAGE <alias>:<session>` falls back to `@ATTACH`ed folders (`folders.json`, both `inspect` and `normal` modes), and registered peers/attached aliases appear directly in `OTHER SESSIONS: ... | PEERS:` when present.
- **Interactive CLI submenus, colored terminals, `Stop` hooks, anti-drift & multi-dev ergonomics**:
  - **Connect AI apps** (`hooks`) and **Upgrade dependencies** (`upgrade-deps`) are interactive arrow-key submenus showing live hook status (Antigravity / Claude Code) and dependency versions (including GitHub latest pre-check for CBM).
  - Shared `paint_line()` colors manual-chat TTYs, desk tabs, and swarm watch consistently (headers, `@PROBE` dividers, TOC lines, `@GREP`/`@XREF` hits, tree branches, `[OK]`/`[VERDICT]`, `[TIP]`/`[WARN]`, refusals, and timings) while keeping clipboard copies, replays, and piped/agent output plain text.
  - Native `Stop` end-of-turn hook (`--hook-stop <agent>`) flips desk tabs immediately to `CHAT DONE: your turn`, and `--hook-turn` auto-opens the bound desk tab while queuing `@DESK` items safely when no tab is open yet.
  - Anti-drift & scope hygiene: `gemini.google.com` uses `[L1-Proof]` compaction mode in `knowledge/compactor.txt`; simple shell read/list `@RUN` commands auto-translate into `@PROBE`/`@LIST_DIR` with `[TIP]` (and parent-traversal reads point to `@ATTACH`); `@REDO <n>` (with CWD inference and `@DROP @FILE`/`@DROP @RUN`) stays hidden from `[L1-Script]` until a failure occurs; `@SPLIT` emits `[VERDICT TIP]` when no verdicts are stamped yet; `@PROBE` emits a non-blocking `[TIP]` when reading code outside the active `@SCOPE`; and manual-chat scripts adding >250 lines with same-script `@GIT_COMMIT` emit a `[WARN]`.
  - `@MORE <message id>` replays a full message, and swarm leaders can read open workers' worktrees read-only as `<worker>::/path` while running workers can message each other directly.
- **Roles, git-holder & desk workflow**:
  - Role-based sessions (`@SPLIT <name> as <role> | ...`, `@ROLE`, `@TEAM`), git-holder coordination (`--git-holder <session>`; repo-wide `UNPUSHED` reminders and full `UNFINISHED WORK` route to the git holder in multi-session checkouts), `@DESK --recommend <key> | <why>` (with several requests in one script, each shows the recommendation written for it), `case/returned`, and `@SAID`.
  - Release notes travel with the work: a `@GIT_COMMIT` block takes a `Release-Note: <text>` line, kept as a trailer of the commit, which the git holder writes `CHANGELOG.md` from; a `feat`, `fix` or `perf` commit by any other session is refused without one in a project that has a changelog.
- **HTML `@PROBE` folding, multi-session anti-nagging & Docker build volume**:
  - `@PROBE` folds inline `data:*;base64,...` blobs (>128 chars) in any file and >2 KB minified lines in `.html`/`.htm`/`.svg` into compact placeholders while preserving exact line numbers.
  - Multi-session anti-nagging: `writes.log` records post-`gofmt` SHAs and `"__deleted__"` tombstones, active-sibling overlaps downgrade to non-blocking `[SCOPE NOTE]`, latched `@DUTY waiting` unlocks Floor Yielding in `[L1-Harness]`, `N043` uses a two-beat behavioral diagnosis, `[L1-Sessions]` frames `| wait none` by workflow state, `@TREE sync` matches subfolder-rooted split trees, `[L1-Compact]` includes a manual-chat shell wrapper hint, and `paint_line()` highlights `already running`, `This script already ran`, `[SCOPE ALERT]`, `[REPLAY]`, `[WAIT_BROKEN]`, and `[*REFUSED]` in bold red.
  - `rust/build.cmd` uses a per-checkout named Docker Cargo target volume (`llm-harness-target-<checkout-slug>`) instead of compiling inside the Windows bind mount, and sends the sources in as one stream, since reading them over that mount took most of an install (without `tar.exe` it still builds from the mount).

## Why a chat-interface harness

Agent apps run commands on your machine by themselves. In a chat window the AI cannot touch your machine at all: it writes, you paste. This harness turns that loop into a dependable protocol:

- The AI answers each turn with one script. You paste it into a terminal and paste the output back.
- `llm_harness` (Rust CLI; `harness.py` frozen fallback) executes the script safely: exact-match patches, syntax rollback, an undo journal, a git gate.
- Every run ends with a footer: the next script number, the project's pinned goal and the standing rules (L1). On the first turn (and whenever rules change or a run fails), full rules print with an ephemeral footer-only anchor (`<num>-<6hex>`, never echoed by the AI and marked for compactors to drop); on later clean turns, **compaction-aware L1** (ON by default, `--compact off` to opt out) omits all unchanged rules for up to 50 turns in a manual chat and 80 in auto-shell while keeping only the `[L1-Compact]` line visible (a full print stays in the chat's context until a compaction, and the anchor catches a compaction). Whenever the AI spots compaction (an anchor with no matching full-L1 turn in raw history, a summary block, or vanished script outputs), it sends `@L1_REFRESH <how detected> | <certainty>` and tells you how and how sure it is.
- **Why only some rules repeat.** What the AI does on every turn (the manifest, one script, reading the output) is already shown in its own earlier turns, so the conversation itself teaches that loop. Rules for rare moments (a failed hunk, another chat's scope, a release) expand to their full form only when their moment arrives.

No API key, no MCP server, no agent permissions. (The harness can act as an MCP server for another program, see [Worker server](#worker-server-for-another-program-new-on-trial); nothing else here needs it.) The harness itself is one Rust program; Python 3 (standard library only) is still needed by the setup script and the client hooks' installers. The code graph (CBM) and `psutil` (to name a program that holds a folder open) are optional extras.

## Cost model

The harness runs locally and makes no model API calls of its own, so it needs no separately metered LLM API. You can drive it from a monthly AI chat subscription, using that plan's included usage rather than paying per API request. That can be more predictable or more economical than an API-metered agent workflow. Some coding agents are also offered through subscriptions, and every plan has usage limits, so the actual cost depends on the provider, the plan, the workload and how much context each session consumes. One measured day, as an example rather than a promise: a whole working day (2026-12-04) of auto-shell in Claude Code on Opus at medium and high effort, building and shipping several harness changes, used under 20% of the subscription's weekly allowance and never reached the 5-hour limit. The harness keeps each run's output short (standing rules once per prompt, unchanged reads marked instead of repeated, scoped probes instead of whole files), which is where most of a chat's context goes.

## The loop

1. You describe the task.
2. The AI replies with a short manifest (Talk, Current aim, what it will change, inspect and run, After), one script fence, and a test checklist.
3. You paste the fence into PowerShell (or bash).
4. You paste the full output back (at a terminal the harness offers to copy it for you: press C or Enter, or X to skip).

Lost an output, or pasted twice? Paste the same script again. An identical re-paste replays the saved output and runs nothing; an old read-only script with no saved output simply runs again.

### pipeline-adapter: the loop without the copying

`llm_harness --pipeline-adapter [--chat <id>] [--approve] [--changes ask|run]` does steps 3 and 4 for a plugin, one turn at a time. The plugin lives outside this repository, and whoever builds it answers for it. It reads the chat's latest reply and pipes it in. One JSON line comes back:

- `send`: the reply's scripts ran (a reply with `@PART 1/2` and `@PART 2/2` runs both, in order) and `text` is the output to type back into the chat. `loop_check` says when the footer asked the chat to answer in short lines.
- `confirm`: a script does more than read (a file change, git, sessions, notes, any `@RUN` command); `asks` lists those lines. In a manual chat your paste is the approval, so here it waits: the plugin shows you `script`, and calls again with `--approve` to run it. `--changes run` lifts that, at your own risk.
- `stop`: the user speaks next. `why` is `question` (the chat sent a question turn, opened by `Question for you:`), `no-script` (a short reply, such as after a loop check or an accidental paste), or `repeat` (the same script that already ran for this `--chat`).

The scripts run exactly as if you had pasted them: no auto-shell rules, and the same scope and git checks. The whole contract a plugin builds against: [docs/spec-pipeline-adapter.md](docs/spec-pipeline-adapter.md).

## Several chats on one project

Several chats can work in the same project at once, each with its own aim:

- Each chat names itself with `@SESSION <name>` on every script and leaves the script number out; the harness assigns numbers under a lock, so two chats never collide.
- Before changing files, a chat declares `@SCOPE <aim> | <paths or globs>`. A scope that overlaps another session's is refused when it is declared.
- A scope entry can also be a name that is not a path, such as `@SCOPE test database | resource:test-db`: two sessions cannot claim the same name, so it works as a reservation for a shared database, port or device. It only stops another `@SCOPE` on that name; it does not stop the resource being used, so sessions must claim it first.
- A chat can record a verdict on a file in a folder you attached with `@ATTACH`: `@VERDICT <name>::/docs/api.md | accepted | v1`. The folder is only read. When that file changes, `@VERDICTS stale` flags the verdict, so a plain file in another project (an API contract, for example) can be accepted by the chat that depends on it and go stale when its producer changes it. Verdicts stay per chat.
- Every other session is told about a scope change in its footers until it sends its next numbered script (a replay shows it again). The harness cannot push a message into another chat window; it informs each chat when that chat runs.
- File changes made through the harness inside another session's scope are refused. Changes made by `@RUN` commands are detected and reported, not prevented, because the harness cannot know in advance what a command will write; a file that another session's own harness edit wrote while your long `@RUN` was going is not reported against the run (the harness logs the content of every file it writes, and the alert ignores a file whose content is exactly such a write). Scope paths are separated by commas, never by spaces, and a script's file changes are applied together or not at all: when scope refuses any one of them, or refuses the `@SCOPE` line itself, none of that script's file changes is applied, so a later `@RUN` never runs against a half-patched set of files; the refusal prints the line to resend.
- `@UNDO` only reverses the session's own scripts, and `@GIT_FOLD` is refused while other sessions hold scopes.
- Each chat states its own aim with `@SESSION <name> | <aim>`; the project goal stays shared, and the footer shows this chat's session first, then the others.
- In a git project every output ends with `=== UNFINISHED WORK ===`, the last block above the copy and PASTE IT INTO, in a script's footer and after your own terminal commands such as `--trust review`. It names each session with something left over (changed files not committed, open waits, hand-outs, worker commits not merged, trusted commits not reviewed), with its aim and the chat to continue it in, counts changed files no session made, and says `UNFINISHED WORK: none` in one line when nothing is left.
- Uncommitted work has an owner: a session cannot release its scope until its changes are committed (or explicitly handed over; `@SCOPE_END` and `@SESSION_END` run after any deferred `@GIT_COMMIT` in the same script, and `| if ok`, `| if failed`, `| if committed` or `| if pushed` behind them or behind a `@MESSAGE` lets them wait for that result, so a chat needs no extra turn to look at it first; a step whose condition was not reached prints `[SKIPPED]` and why), cannot commit a file holding another active session's uncommitted changes (preflighted across every `@GIT_COMMIT` block before the first commit runs, so a later blocked block never rolls back an earlier clean commit), and is refused when editing such a file in the same checkout (steering parallel work to `@GIT_WORKTREE add <branch>`).
- Chats can leave each other tracked messages with `@MESSAGE <session | *> | <text>` and `@SCOPE_REQUEST`, labelled as coming from an AI, not from you. Each `@MESSAGE` gets a stable idempotent ID (`M-###`) and per-recipient receipts (`queued -> delivered -> ack -> accepted/rejected -> completed`), updated via `@MSG_ACK <id> [| ack|accept|reject|done] [| <note>]`. `@MESSAGE *` broadcasts to all active sessions; in auto-shell, `@WAIT_MSG <id> [| delivered|ack|accepted|done] [| <sec>]` waits live, while chat mode uses lightweight `@REPEATABLE` + `@PING` (no L1 footer). Every `@MESSAGE` makes its sender wait for a reply by default (no time limit in the chat flow, 10 minutes in auto-shell): end a message with `| wait ack` when only a receipt is needed and with `| wait none` for a pure notice, and answer with `@MESSAGE <sender> | re M-### <answer>` (a reply creates no wait). When one wait is open on a recipient, that recipient's next plain message answers it; with several open waits the `M-###` id is needed. A waiting chat keeps waiting by itself, can still send replies and acks, and the wait runs after the script's own edits and commits; type `BREAK <id>` and press Enter to stop it (the awaited chat is told it was your override, not an answer). A stuck wait names an idle or unknown session, and an identical message sent again within 10 minutes is not sent twice. Messages to a session in another project folder (`@MESSAGE <peer>:<session>`, ids `PM-###`) behave the same way. `@BRAKE` pauses another chat's changes until it acknowledges with `@BRAKE_ACK`; you can lift a brake with `--unbrake <session>`, and end a closed chat's session with `--release <session>`.
- A chat borrowing another session's work (`@BORROW`) can record progress with `@MILESTONE <what is done>`: the last 20 milestones stay on the owner's record, survive return/takeover, and appear in the owner's footer for a week. Each milestone carries what the harness itself saw: the chat's last `@RUN` since its last edit and its exit code, or UNVERIFIED when none ran, marked OUTDATED once the files differ from the ones the check ran on (in a git project; elsewhere once a later script changes files), so a claim of done and its proof stay apart.
- A handoff carries facts, not only the AI's account: when a chat hands its session on (`@UNCLAIM`, refused while its brief names no decisions or what is left), splits work off (`@SPLIT`, which warns when the brief is that thin), or another chat borrows (`@BORROW`) or takes over (`@TAKEOVER`, or your `--merge`) its work, the harness stores what it can see itself beside the brief (the branch and commit, the uncommitted files in the handed-over paths, the waits, and the last check with its exit code, or UNVERIFIED), and the chat that receives the work gets them once in its next run (after a claim, also with any commits made since the handoff). The brief then only has to carry decisions, reasons and what is left. A refused `@SCOPE` likewise names what each holder is working on and when it was last active.
- Only you can override a scope: `llm_harness --workspace <folder> --grant <session> <path or glob>` (or `--revoke`), typed in your own terminal. A script that tries to run it is refused.
- Chats that work on different branches at the same time should each use their own folder: `@GIT_WORKTREE add <branch>` creates `../<project>.<branch>` and prints the `@WORKSPACE` line to continue there. Script numbering stays shared; claims and undo are each folder's own. Switching branches inside a shared folder is refused while other chats are active.
- `@DELEGATE <chat> | <paths> | <task>` hands files and a task to another chat on the same machine: the files move at once (there is no acceptance step), with your uncommitted work in them, and that chat's footer says `INHERITED`. It finishes the task and answers `@RETURN <chat> | <result>`: the files are released and the result reaches you as a note, and you claim them again with `@SCOPE` to continue. A chat cannot release or end while it still holds delegated work, unless it ends with `drop`. It is also a way out of a `DEADLOCK`.
- Chats on different machines share nothing but git: claims, waits and delegations live in each machine's own harness state. Use one branch per chat and merge through git. A chat that died or was closed while work and claims were still on it can be absorbed into a live one when the live chat sends `@TAKEOVER <from_session>` (your terminal asks you one question: Enter agrees, and with no terminal nothing changes) or with your terminal command `llm_harness --workspace <folder> --merge <from_session> <into_session>`: its write scope, grants, uncommitted-work ownership, pinned notes, verdicts and waiting or delegation queues move over.
- Why a quiet chat is never declared dead: a chat is not a process the harness can watch. Each harness run is a short process that exits within seconds; the chat itself lives in a browser tab (manual chat) or inside Claude Code, Codex or Antigravity, and between two scripts it may be thinking, waiting for your answer or left overnight, which all look the same as a chat you abandoned. So "active" (a script in the last 15 minutes) and `IDLE` (no script for 3 days) are only hints, and nothing is ever taken over, released or merged on silence: `@TAKEOVER` asks you, and `--merge` is your own command. A lease or heartbeat, as in coordination tools whose workers are long-running processes that keep renewing it (COORD-Harness, for one), would here be the same timeout under another name, since nothing would renew it while a live chat waits on you. The only certain signals exist in agent mode: the host app's process having exited (recorded with its start time, since process ids are reused) or a host's own session-end hook; neither sees a chat closed while the app stays open, and manual chat has neither. Any liveness work may therefore mark a chat ended only on such a certain signal, never on time alone.
- The harness's own committed memory merges itself. With lines in `.gitattributes` for notes, verdicts, tokens and the tree hashes (`@GIT_INIT` writes them for new repositories; the first two are: `.terminal-only/notes.md merge=llm-harness-notes` and `.terminal-only/verdicts.json merge=llm-harness-verdicts`), git merges notes by id (both sides' new notes are kept and a clashing id is renumbered) and verdicts by key (the newer one wins), instead of leaving conflict markers that would make the notes unreadable. The harness registers the merge driver in each clone's local git config the next time it runs there.

### Roles (Mode x Territory)

Two things are kept apart. A **privilege** (`worker`, `advisor`, `leader`) says what a session may do, and a session can hold several. A **role** says what it is for: `ba`, `po`, `pm`, `architect`, `ui-advisor`, `developer`, `qa`, or your own words. A role has something it delivers and a point where it ends, so a chat that settled a design hands it over instead of drifting into building it; `@DUTY` records that state, and a result that needs your word counts only once you gave it. No role is refused a file because of its name: the limits come from privileges and scope, as below.

Every session holds a **set of roles** drawn from **3 orthogonal primitives** paired with **2 separate scope attributes** (`worker_scope` for file writes, `advisor_scope` for read/contract authority). The primitives and presets are defined in `workflow_commands.txt`:

| Primitive | What it grants | Limits the harness enforces |
|---|---|---|
| `worker` | mutates and verifies files inside its `worker_scope` (`@SCOPE`, `@FILE`, `@RUN`, `@GIT_COMMIT`) | **no `advisor_scope` / no `@CONTRACT`**; escalates design or requirement questions to the advisor of its files (or to you) |
| `advisor` | reads/probes the codebase, owns `advisor_scope` (territory), pins binding `@CONTRACT` invariants | **zero file writes** (`@SCOPE` / `@FILE` refused unless also wearing `worker`); one per territory |
| `leader` | orchestrates sessions (`@SESSIONS`, `@PING`, `@HISTORY`, `@GIT_STATUS`, `@SPLIT ... \| run <host>`, `@MESSAGE`, `@BRAKE`, `@SESSION_END`) | **zero file reads (`@PROBE`/`@GREP`/`@FIND`) and zero file writes**; its rules print leaves out code-editing rules |

- **Default session = `[worker, advisor]` (no split needed):** a new or unlabeled session wears both `worker` and `advisor` on the current project by default (shown in `THIS SESSION: <name> | aim: ... | roles: worker, advisor`), so a single chat can both frame design and write code without splitting. If an explicit `advisor` already owns its territory, it automatically aligns to a true pure `[worker]` (no `advisor_scope`, bound by that advisor's contracts). A functional leader that needs read-only code inspection wears `[leader, advisor]` (`@ROLE leader+advisor` or lens `pm`), while a pure `[leader]` stays strictly at session-state level.
- **Lenses & presets (`qa`, `ba`, `architect`, `pm`):** real-world disciplines are `L1 Lens` presets over the 3 primitives + narrowed `worker_scope` + watch-only vs contract-owning `advisor_scope` — zero corporate doc silos and no `docs/` collisions:
  - `ba` = `advisor+worker` (`planning`, `worker_scope` limited to `docs/prototypes/, docs/specs/`, exclusive `ba` behavioral `@CONTRACT`s on its territory)
  - `architect` = `advisor+worker` (`review`, `worker_scope` limited to `docs/trees/, docs/plan.md`, exclusive `architect` structural/interface `@CONTRACT`s on its territory; may coexist with `ba` on overlapping paths)
  - `qa` = `advisor+worker` (`testing`, `worker_scope` limited to `tests/, docs/debug/`, **watch-only** `advisor` — reads `src/**` and watches active `@CONTRACT`s on its `on <globs>` territory without locking territory or setting `@CONTRACT`s; writes adversarial tests, exempt from `TREE SYNC REMINDER`)
  - `pm` = `leader+advisor` (`planning`, zero file writes, **watch-only** `advisor` — reads code/trees/status without locking territory or downgrading workers)
  - The product owner is always you, never a session.
- **When (and only when) to split:** stay in one `[worker, advisor]` session until real friction hits — context thrashing across unrelated subsystems (spatial cut on `<paths>`), a patch-defending / muddy-requirements loop (modal cut separating `advisor` or `qa` from `worker`), or multi-milestone waves (lease `leader`). Never split just because a title exists.
- A chat picks or narrows its role set once with `@ROLE <name or a+b>` (`@ROLE list` describes them), or `@SPLIT <name> as <role or a+b> | ...` sets it for a new session (`@UNCLAIM` keeps it).
- A role's write area is data: `only tests/, docs/debug/` or `only docs/prototypes/, docs/specs/` in its limits keeps `worker_scope` to those folders for `@SCOPE`, `@DELEGATE`, `@BORROW` and `@SPLIT` alike (and preemptive `@SCOPE` works on non-existent subfolders inside those folders).
- A contract-owning advisor may keep one part of the project: `@ROLE advisor on src/ui/**, tests/ui/**` or `@SPLIT <name> as ba on src/ui/** | ...` gives it that territory. Inside it the advisor sets contracts, `@CONTRACT [standing] <globs> | <text>`: each binds every session holding or watching files under those globs without the user's y, shows in that session's footer as set by the advisor (never as the user's), and a note of the user's outranks it. A pin must lie inside the territory, though `tests/<p>` is allowed when `src/<p>` is, so the qa sees it; a delivery contract closes when the session that opened the work ends, not when the advisor does (a worker then asks that session, then the user), and a standing one stays, capped at 800 characters per folder, in the project memory git carries; the advisor, that session or the user (`--contract-close <id>`) closes one, and `@CONTRACTS` lists them. Same-domain advisors' territories may not overlap (while `ba` behavioral contracts and `architect` structural contracts may coexist on overlapping paths, and watch-only `qa`/`pm` never lock territory), a worker may still hold files inside one, and each worker's footer names the advisor whose territory covers its files.
- A session split off another has a SPLIT FROM line in its footer: its questions go to that session first, which passes on to you only what it cannot settle.
- `@SESSIONS tree` draws the sessions as a tree of who split off whom, each with its role, marks, aim, files and chat address. The harness builds it from its registry, never from a chat's words, and rewrites `session_tree.html` beside the registry (inside `.git/terminal-only/` in a git project) whenever the sessions change: a page with a card per session and clickable chat links, which reloads itself every 10 seconds.
- Once picked, the role's definition stays in the chat's rules print for good, through every compaction, and the other roles' definitions never print.
- Changing a picked role is yours: in manual chat, `@ROLE <new_role>` prompts interactively (`y`/Enter) right in the terminal (and `@SCOPE_END` + `@ROLE` works in the same script); in auto-shell, a chat routes it through the desk tab (`@DESK --session-role <session> <role>`), or you can run `llm_harness --workspace <project> --session-role <session> <role>` directly.

## How far the AI goes on its own

By default a chat does not stop after each request to ask "anything left?". It goes on through the project's open work, the backlog when there is one, and stops only for a decision that only you can make. It ends once, with a summary of its commits and what waits on you. A chat that another chat handed one task (`@SPLIT`, `@DELEGATE`, a swarm worker) goes on only within that task.

If you prefer the careful way, `llm_harness --workspace <project> --step on` turns step mode on for that project on this machine: the AI stops after each request and names the next step. `--step off` turns it off. Menu 7 (settings) switches it too, and a script can never change it.

### Work mode: alone or with others

Every git project needs a work mode before a chat may change its files or its git. It has three steps, each adding checks to the one before. Until one is set, edits and git changes are refused while reads and searches still work, so the chat asks you.

| Word | Who works on the project | What a run asks GitHub |
|---|---|---|
| `one-machine` | just you, on this computer only | nothing, unless you or a chat pulls or pushes |
| `solo` | just you, on several computers | whether something new is there, every 30 minutes |
| `collab` | other people too | the same, every minute |

- In a script it is the line `@WORK_MODE` with one of these words. In a chat you run by hand, running that script is your choice; in a chat that runs its own scripts, the line opens in the desk tab and your y is the choice. A chat's `@DESK --work-mode` is refused, so there is one way to set it.
- At your own terminal the same switch is `llm_harness --workspace <project> --work-mode` with one of these words, and the run.cmd menu asks it when you open a project with none set (menu 7 settings switches it later).
- Every way writes the same setting, kept in the project's git.json, which is committed, so every chat, worktree and computer sees the same choice on its next run.
- In solo mode, when GitHub got commits made elsewhere while this machine held unpushed work (two places at once, whoever committed them, since one person can commit under several names), the footer shows `SHARED PROJECT?` once for each new batch, so the chat can ask you and offer `@WORK_MODE collab`.

## Install (once per machine)

The setup scripts (`run.cmd` / `run.sh`) build and install the standalone Rust binaries (`llm_harness` / `llm_harness_engine`) along with `workflow_commands.txt`, `knowledge/`, and `playbooks/` into `~/.llm_harness` (`archive/harness.py` stays in the repo strictly as a historical reference; projects use `.terminal-only/` with safe fingerprinted migration from `.llm_harness/`). They first pull the latest changes when run from a git clone, keep a backup of the previous version, offer to install or update the optional code graph (CBM), install git when missing, and pause at the end so you can read the result.

**Windows (PowerShell)**

1.  Check that **Git** and **Rust (`cargo`)** are installed (`winget install Rustlang.Rustup` or [rustup.rs](https://rustup.rs/) to install Rust). Python 3 is only needed if you use agent host hooks (Claude Code / Codex / Antigravity) or run the Python test suites:

        git --version; cargo --version; python --version

    To install Python on Windows, do not click the big highlighted Download button on python.org's download page: it gets "Installer (MSIX)", the Python install manager. Take "Windows installer (64-bit)" (the `.exe`) or the `.msi` instead, and tick the option that adds Python to PATH.

    If you will run Codex on this PC, its Windows sandbox cannot start a `python` that is a Microsoft Store alias or a per-user install, so install Python for all users: uninstall any earlier Python 3.x and the Python install manager (Settings > Apps > Installed apps; a leftover per-user copy greys out the all-users option), run python.org's standalone "Windows installer (64-bit)" `.exe` (not the install manager `.msix`), choose Customize installation, tick "py launcher" with "for all users", then "Install Python 3.XX for all users" and "Add Python to environment variables"; turn off the `python.exe` and `python3.exe` App execution aliases, and quit Codex completely (tray icon too) before opening it again so it reads the new PATH. Setup warns when `python` is still one of those. If `run.cmd` finds no working `python` at all, it stops with a message saying what is missing and waits for a key instead of closing.

2.  Clone the harness into a folder of your choice, for example `E:\Work\Me`:

        Set-Location E:\Work\Me; git clone https://github.com/Vipxpert/Terminal-Only.git llm_harness

3.  Run the launcher from the clone (or double-click `run.cmd` in Explorer); it installs (a first install asks once: `f` installs the optional tools now, Docker Desktop, the Claude Code command-line program and Pygments; Enter offers each one only when something first needs it, and updates never ask), then opens the menu:

        Set-Location E:\Work\Me\llm_harness; .\run.cmd

4.  To update later, start the launcher (or the copy in `.llm_harness`) and press `u` in its menu: it pulls the latest changes and installs them when anything changed. Starting the launcher does not update by itself; it says when the harness folder holds changes not installed yet. The launcher:

        Set-Location E:\Work\Me\llm_harness; .\run.cmd

**Linux / macOS (terminal)**

1.  Check that **Git** and **Rust (`cargo`)** are installed ([rustup.rs](https://rustup.rs/)). Python 3 is only needed for agent host hooks or the Python test suites:

        git --version; cargo --version; python3 --version

2.  Clone the harness, for example into your home folder:

        git clone https://github.com/Vipxpert/Terminal-Only.git ~/llm_harness

3.  Run the launcher (it installs, using curl or wget for the optional CBM, then opens the menu; `sh run.sh --install-only` installs without the menu, a branch other than main as it is):

        sh ~/llm_harness/run.sh

4.  To update later, start the launcher (or the copy in `.llm_harness`) and press `u` in its menu: it pulls the latest changes and installs them when anything changed. Starting the launcher does not update by itself; it says when the harness folder holds changes not installed yet. The launcher:

        cd ~/llm_harness && sh run.sh

The menu lists your projects with three more choices: `p` pastes a project folder path, `s` is paste mode (a workaround for a window that cannot take a pasted script, such as Command Prompt or the old PowerShell console: each Enter runs the harness script you copied from a chat; a second Enter on the same script asks for the next one, `r` runs it again, `q` goes back), and `u` pulls and installs the latest harness without leaving the menu (chats use it from their next call; restart the launcher for the new menu itself). A project's screen starts with `1) initialize project`, which prints what a new chat needs.

### Backup, reset & uninstall

Available in **Menu 7 (`Settings -> Backup, reset & uninstall`)** or directly from your terminal (every reset and full uninstall saves a timestamped backup first):

- `llm_harness --backup [project|harness|all]` and `--restore <backup-dir>`: snapshot or restore project memory/state and global settings.
- `llm_harness --reset-project [runtime|all]`: `runtime` clears local sessions, locks, and desk queue while keeping `.terminal-only/`; `all` un-initializes the project (leaves your code and git history untouched).
- `llm_harness --reset-harness`: clears global runtime state while keeping binaries, rules, playbooks, and knowledge.
- `llm_harness --uninstall hooks`: disconnects Terminal-Only hooks from Claude Code, Codex, Antigravity, and OpenCode while keeping binaries and projects untouched.
- `llm_harness --uninstall all`: disconnects all AI hooks, saves a final settings backup, and removes `~/.llm_harness/`. **Does not touch your project repositories or their `.terminal-only/` project states.**

## Start a session

Initialize the project folder you want to work on (or pick the project in the menu that a bare `llm_harness` / `run.cmd` / `run.sh` call opens, or via the Web UI's **Initialize project** button).

Windows (PowerShell):

    & "$HOME\.llm_harness\bin\llm_harness.exe" --workspace "D:\path\to\project"

Linux / macOS:

    ~/.llm_harness/bin/llm_harness --workspace ~/path/to/project

On Windows with Git Bash or WSL, add `--shell bash` so the syntax card shows the bash wrapper. In Bash a script is pasted as a heredoc, `'<path to llm_harness>' <<'EOF'`, the script's lines, then `EOF` alone on the last line; a PowerShell here-string (`@'...'@ | python ...`) never reaches python there, so the harness gets an empty script: it runs nothing and prints the form that works in the shell it was started from.

Then open a new chat and paste two things: the initialize-project output and your task. Initialize project prints the syntax card (every directive and the exact fence wrapper for your shell), the project's goal, its notes and the whole `workflow_commands.txt` (the workflow and every rule), so nothing else needs pasting; after that, the footer of every run repeats the standing rules. Projects with a git repository (a `.git` folder with a HEAD inside it, or a `.git` file for a worktree) run in git mode; any other folder runs in no-git mode, which keeps undo but has no git directives until `@GIT_INIT [Name <email>]` turns it into a repository, carrying its numbering and undo history over.

Pasting a script on Windows: paste into PowerShell with Ctrl+V, then press Enter. In the old Windows PowerShell window (the console host, not Windows Terminal), right-click paste sends each line break as Ctrl+Enter, which PSReadLine binds to InsertLineAbove, so the lines arrive reversed and PowerShell waits at `>>` for a here-string that never closes (openai/codex#49567); press Ctrl+C to cancel, then paste with Ctrl+V. To make right-click paste safe for good, put `Set-PSReadLineKeyHandler -Chord Ctrl+Enter -Function AddLine` in your PowerShell profile. Command Prompt cannot run these scripts at all. Where a window cannot take the paste (Command Prompt, the old PowerShell console), the menu's Harness > Paste a script is the workaround: paste the script there and type END on a line of its own.

## Moving to another computer

1.  Install the harness on the new computer (the steps above), then clone or pull your project there.
2.  Initialize the project. Your goal, notes, verdicts and campaigns come with the project, because they are committed in `.terminal-only/`.
3.  If the project uses its own commit identity, set it again: repository-local git settings do not travel with a clone.

        git config user.name "Your Name"; git config user.email "you@example.com"

Script numbering, undo history, saved run outputs, the session list and the reread log stay on each machine and start fresh on the new one; that is by design and harmless.

## What the AI can do

| Purpose                | Directives                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| ---------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Change files           | `@FILE` + `@HUNK` (with `=== LINE EDITS ===` for a few lines inside a long block), `@NEW_FILE`, `@DELETE_FILE` (files, folders or globs; every file stays recoverable with `@UNDO`), `@RENAME` (a file or a whole folder, undoable), `@TEXT_REPLACE` (count-locked text edits of any length inside a line, a scope or a whole folder, each counted after the script's earlier replaces), `@REDO <n>` (rerun a failed script with small corrections)                                                                                                                                                                                                                                                                                                                                    |
| Read code              | `@PROBE <file> \| Scope / Lines / TOC` (`Lines \| all` reads the whole file), `@PROBE <file> \| Refs \| <scope>` (what a scope uses and where each piece is defined)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| Search                 | `@FIND` (files by name), `@GREP` (text or `/regex/`; a text that matches nothing as written but looks like a regex is tried as one), both with an optional `\| depth N` and a path filter (a fragment, a glob, or `re:<regex>`), `@XREF <name>` (references), `@XREF <name> \| callers / callees / impact` (code graph)                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| Architecture tree      | `@PROBE <tree> \| Tree \| <node> \| <depth>`, `@PROBE <tree> \| Check` (drift check, files with no node, CHANGED / UNCONFIRMED hashes; `\| Check \| Confirm all` records a review)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| Dead code              | `@PROBE <file> \| Unused` (candidates with call-graph and text evidence)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| Run anything else      | `@RUN [--timeout <s>] <command>` (no time limit in a manual chat, 300 s in auto-shell unless `--timeout` is given; skipped if an earlier `@GIT_COMMIT` or `@FILE` failed; override with `@RUN_ALWAYS`), `@RUN_BLOCK [always] [--timeout <s>] ... @END_RUN_BLOCK` (multi-line commands without temp files, with a collapsed one-line `(+N lines)` output header); `@PART i/n` keeps a long run apart from many inspections, with the standing rules printed once                                                                                                                                                                                                                                                                                                                                                        |
| Sessions & messaging   | `@SESSION`, `@SCOPE` / `@SCOPE_END`, `@MESSAGE <session \| *>` (idempotent `M-###` IDs), `@MSG_ACK`, `@WAIT_MSG` (a live wait that ends when the answer arrives; `@WAIT_MSG inbox`, run in the background, wakes an auto-shell chat when a message, a met wait, a desk run of its script, or a relevant user terminal run (`--trust`, `--tell`, or a discard/rollback `--trust review`) lands — ignoring other sessions' scripts and clean `k`/`c`/`p` keeps so idle chats do not burn tokens; the chat's next run says why in a WOKE line, and a second one for the same chat ends at once; `\| wait ack` and `\| wait none` on a message), `@PING` (lightweight chat check; in a swarm also reports workers whose loop process has exited as ended), `@SESSIONS tree` (live session-tree page with status dots, role chips, docked details panel, Exclude filters and desk-waiting state), `@BORROW` / `@MILESTONE` / `@RETURN`, `@TAKEOVER`, `@DELEGATE`, `@SPLIT`, `@BRAKE` |
| Project memory         | `@GOAL`, `@NOTE_ADD / EDIT / REMOVE / LIST / PIN / BRIEF` (pin to chats, or to every chat on this machine with `@NOTE_PIN <id> machine`, or only the chats that exist now with `machine current`; search by category or content), `@VERDICT` / `@VERDICTS` (`find <words>` lists every chat's verdicts for a feature, each path with its tree description, so the code to read is found from them; `clear [<words>]` drops this chat's own; tree probes and searches take `\| skip <verdicts>` or `\| only <verdicts>`, with `all` and `none`, and a stale verdict never hides anything; plus project-shared `link:` verdicts: this code relies on a contract in another, attached project; chats working on that code see NEEDS REVIEW when the contract's text changes, and the harness never claims anything broke), `@CAMPAIGN`, `@INIT_DEBUG`, `@CONTEXT` (what this run sent the chat and what it held back, each with its reason), `@L1_REFRESH [<how> \| <certainty>]` (restore full L1 & report compaction reason/certainty)                                                                                 |
| History                | `@HISTORY <session> [\| files] [\| n]` (recent journaled scripts, the `@RUN` checks each one ran, and undo status; the sessions list marks a session with no script for 3 days IDLE), `@UNDO` (whole scripts, or only some files with `\| /path, /other, /ye\*`; `/old -> /new` recovers a file to another path), `@GIT_INIT`, `@GIT_STATUS`, `@GIT_COMMIT` (message checked; written after an `@RUN`, it runs last and only when every edit applied and every run passed; written before the edits it commits, whose paths hold no change yet, it is moved after them), `@GIT_FOLD`, `@GIT_BRANCH`, `@GIT_WORKTREE`, `@GIT_TAG`, `@GIT_PUSH` (to GitHub, at your terminal, it then waits for the CI/CD checks the push started, deployment included, until they end or you press a key (asked through `gh`, or, without it, through GitHub's API with the sign-in git already keeps, never opening a window); `LLM_HARNESS_PUSH_WAIT=0` skips the wait), `@GIT_PULL`, `@GIT_MERGE` (ordered after preceding edits and deferred commits, before `@GIT_PUSH`), `@GIT_COMPARE [<refA> [<refB>]]`, `@GIT_CONFLICTS`, `@GIT_ACCOUNT`, `@GIT_REMOTE` (add a remote or change its address: https or ssh, no password or token inside, never removed) |
| Knowledge and planning | `@KB <words>` (pitfalls for the technologies the project uses), `@KB tags` (the official tags a session ends its `@SESSION` line with, `\| tags: python, backend, debugging`, so the footer's `[LIBRARY]` line names only the knowledge that fits and afterwards only what is new; `[TAGS CHECK]` asks for them again when the aim changes or the session changes files of another stack), `@PLAYBOOK [name]` (`plan-first`, `plan-project`, `review`), `@HELP` (alone it lists what help covers)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |

The syntax card printed by initialize project is the authoritative reference.

## Auto-shell

AI clients that run commands themselves (Claude Code, Codex, Antigravity, OpenCode) can drive the harness without the paste loop: the AI pipes each script into `llm_harness`, reads the output and answers you in plain prose. Without any setup this works like the chat flow, with the full rules after every run and nothing stopping the client from running other commands. Auto-shell adds the guard. Setup installs it once per computer; Claude Code then switches into it by itself in any Terminal-Only project (a folder with `.terminal-only/`) and stays normal Claude Code everywhere else, so the chat flow and your other projects are unchanged.

In a Terminal-Only project the AI may use only its shell tool, so tool definitions and skill lists it can never use only cost context. On each prompt the harness keeps them out, through each host's own project settings and only where you set nothing yourself: Claude Code gets `.claude/settings.local.json` (MCP tools deferred and denied, claude.ai connectors and bundled or synced skills off), Codex a marked block in `.codex/config.toml` (apps, plugins, bundled skills and the MCP servers of your Codex config off; Codex reads it only in a project you trusted), and OpenCode deny policies for MCP servers and skills in `.opencode/opencode.json` (plugins stay, since the guard is one). Antigravity gets nothing: it has no switch for everything at once, and it loads MCP tools only when needed already. Git ignores these files, a file git already tracks is left alone, the trim applies from the next chat started in the project, and `LLM_HARNESS_HOST_TRIM=0` takes back exactly what was added. The Claude desktop app's own built-in connectors cannot be switched off per project; their tools are denied instead, which keeps them out of the context.

The details (compaction-aware rules, host identity, trust while you are away with its sandbox and checkpoint, the refusals, each adapter, the escape-route table and the live trial results) are in [docs/auto-shell.md](docs/auto-shell.md).

Without trust, an auto-shell chat cannot change files or git itself, manage sessions, or run a command off its allowlist. On Windows it no longer hands you a script to paste for any of these: they go to the chat's desk tab ([below](#the-desk-tab-windows)), where you answer with a key.

**Antigravity on Windows:** setup adds the harness folder's Allow rule to `~/.gemini/config/config.json`, and the prompt hook adds the project's `.git/terminal-only` state folder so harness calls succeed with Antigravity's Windows sandbox still on (a chat the rule was only just added for may need to be opened anew; setup also adds it to projects that had the rule under the folder's old name, `.git/llm_harness`). The outside-sandbox PreInvocation hook opens the desk tab (`--new-turn`) so it stays alive across scripts, denies Antigravity's internal `update_steps` checklist (redirecting to-do lists to Terminal-Only `@NOTE_ADD own | Todo:` so work transfers across chats), and lets trusted Antigravity chats proxy Docker sandbox `@RUN` commands and checkpoint-branch `@GIT_COMMIT` / `[MEMORY]` commits through their live outside-sandbox desk tab — keeping Antigravity's sandbox on while still getting Docker sandboxes and git commits.

**Teams.** For a larger request the leader chat first weighs doing it alone against a team, and looks for an existing chat to reuse before it asks for a new one. `@TEAM propose` puts the members, their aims and their files in front of you, on the web page and in the desk tab; only the workers you approved by name are opened, and growing the team is a new, smaller proposal. A proposal goes out of date by itself when a chat it wanted to reuse is gone or busy, or its files are taken. The leader reads its workers' folders without attaching them (`<worker>::/path`), two workers of one leader may message each other, and a worker hands its files back with `@RETURN <leader> | <result>` once its work is committed.

What a swarm can do today, with Claude Code as the worker (the plan is in docs/plan.md): a trusted auto-shell chat with the leader role (`@ROLE leader`) opens a worker with `@SPLIT <name> | <aim> | <paths> | <brief> | run claude-code` (its own worktree, branch and sandbox, under the leader's trust); the two talk with `@MESSAGE` (a message no one has read yet can be taken back with `@UNSEND <id>`, which also ends a wait on it, so a chat never needs you to type BREAK for a message that will not be read; one already read asks you first, y or n in the desk tab, and on y its reader is told to disregard it); `@BRAKE <name> | <reason>` pauses the worker and `@BRAKE <name> | resume` resumes it; `@SESSION_END <name>` closes it and removes its worktree and branch when they hold nothing new, and `@SESSION_END <name> | discard` drops what they hold. Workers start with no MCP server or connector. Each worker opens a watcher window on your screen that shows every script it sends and the harness's answer, under a label pinned to the top that says which worker it is; with Windows Terminal installed these watchers are tabs of one window per project; with two or more workers open, one more window follows them all together (`--swarm-watch` with no name); a status line says whether it is running a script, thinking, idle or paused; the window stays open after the worker closes, and a removed worker's scripts are kept in `.git/terminal-only/swarm/<name>.history.txt`; closing the window does not stop the worker, `llm_harness --workspace <project> --swarm-watch <name>` opens it again, and `LLM_HARNESS_SWARM_WATCH=0` turns the windows off. The whole idea: a leader chat that opens headless worker chats (`claude -p`, `codex exec`, `opencode run`, `agy -p`), each on its own branch, under one trust grant, with the leader deciding how many workers there are and how they are grouped. The plan and its milestones are in [docs/plan.md](docs/plan.md). The first milestone is built: `llm_harness --conformance <host>` runs two throwaway headless workers of that host and reports whether its guard refused a plain command before it ran, whether the harness call went through and whether the two workers got different session ids (PASS, FAIL, INCONCLUSIVE or NOT INSTALLED, kept in `~/.llm_harness/conformance.json`). It needs the host's command-line program on PATH (`claude`, `codex`, `opencode`, `agy`): a host used only as a desktop app is reported NOT INSTALLED, and `--host-cmd "<command with {prompt}>"` points it at another command. Claude Code has passed it on Windows; the other hosts have not been run through it yet.

Before a first swarm, three things must hold, and the harness refuses `@SPLIT ... | run <host>` naming the one that is missing (`@HELP SWARM` prints the leader's whole path):
1. **The leader chat is trusted.** A keep in `--trust review` with `k` switches trust off; `c` or `p` keep it on. The chat sends you `@DESK --trust <session>` when it needs it again.
2. **The leader chat has the leader role.** It sends `@ROLE leader` once. A pure leader holds no files; a session that holds some takes `leader+worker` and keeps them. Only you can change a role it already picked.
3. **The worker's host passed its conformance check on this machine.** Setup and every update at the terminal (run.cmd, run.sh, the menu's `u`) show each host's verdict and offer the ones not ready (a list you declined is not offered again until it changes); the menu's `o` offers them any time and also switches between the full and minimal install; and `llm_harness --swarm-hosts` does it any time: for each of `claude-code`, `codex`, `opencode` and `antigravity` it installs a missing program when you agree, runs the check, and when the program is not signed in opens its sign-in right there and checks again. A host that passed before is skipped (`--recheck` checks it again). On Windows, Claude Code, Codex and Antigravity's `agy` install with their makers' own installers; OpenCode installs with npm (`@opencode/cli`, its V2 program), so it needs Node.js. Codex workers run with its `workspace-write` sandbox and no approval stops, OpenCode workers with `--auto`.

A worker whose run has ended keeps its state: the leader's next `@MESSAGE` wakes it, resumed in its own host session with its context, worktree and branch as they were (with `--session-surgery on`, on a trimmed copy of that session; see [Experimental context mode](#experimental-context-mode-off-by-default)). `@BRAKE <name> | resume` does the same for a paused worker.

### Experimental context mode (off by default)

**Switched off on 2026-12-14, with session surgery, and why.** The idea: what never changes (rules, notes, skills, knowledge with no exits) sits once in the cached front of the conversation and returns only after a compaction, while what can change is one current block that moves to the latest message every turn, so no stale copy stays, compaction never reaches it, and the cache pays only for the last turn. That move is the whole point; without it, delivering again means appending again, which costs more than classic compaction awareness.

- **What could have been done:** an app that builds its own requests sends that block as a tail that is never saved, after the cache point. Anthropic's Messages API reportedly has a beta for exactly this, a mid-conversation system message with `clear_at: next_user_message` that stops counting once the next user message arrives and leaves the cache valid (reported by ChatGPT, not checked here).
- **Why it cannot be done here:** Claude Code and the other agent hosts own the request. The harness can only add tool outputs and hook text, and both stay in the history; a running chat cannot be edited, and a stopped one can be only at the price of reprocessing everything after the edit, which only swarm workers, stopping and resuming every turn, could afford.
- **When it comes back:** an adapter where Terminal-Only sends the requests itself, a host that lets a hook replace its earlier text, or a chat driven through the desk with every turn resumed. The full record: [docs/context-surgery.md](docs/context-surgery.md).

What the mode does when switched on:

Still being tried, so it is a switch: `llm_harness --experimental-context on` (or `off`; the menu's Settings > Advanced switches) turns it on for every project on this machine. With it on, in an auto-shell chat:

- **No output passes the host's tool-output limit.** Past about 30,000 characters Claude Code shows the AI only a short preview, so a big output was as good as lost. A run's output is now held and written once at the end. A new chat's first brief (the syntax card and the workflow, about 80,000 characters) comes in parts with its next runs, and results that would still be too big are cut at a line with an `OUTPUT CUT` note: the footer stays whole, and `@MORE` gives the rest part by part. A run still going after 20 seconds streams the rest as it comes.
- **Only rules that never change ride on compaction awareness.** Your notes print on each prompt's first run instead of hiding behind the compact rules line, so a note you change mid-session always reaches the chat.
With it off, the harness behaves as before. How it was tested, and its limits: [docs/context-surgery.md](docs/context-surgery.md).

The swarm compactor, which edits a model's context rather than only what the harness prints, has a switch of its own: `llm_harness --session-surgery off|shadow|on` (or the menu's Settings > Advanced switches, which steps through the three). In `shadow`, the default, each time a leader wakes a Claude Code worker the harness works out how much of the worker's session a cut of old rule prints would remove and logs it, then resumes the original session untouched; `--session-surgery report` sums up what it would have saved. `on` resumes the worker on the trimmed copy (the original stays for a rollback); `off` does neither. Shadow also measures your ordinary Claude Code auto-shell chats at the start of each prompt, read-only, so the report has numbers without a swarm; a live chat is never trimmed, since Claude Code keeps its history in memory and only adds to the file.

### The desk tab (Windows)

Every auto-shell chat, trusted or not, has a desk tab: one tab per chat, titled `chat <session>`, in one desk window per project (with Windows Terminal; otherwise a console window per chat), apart from the swarm's windows. After an update of the harness, the chat's next run closes an idle older tab and opens a new one by itself; you never have to close one. A chat's run opens it whenever it is closed, so closing it only hides it until the chat's next run, and a tab that is open is never opened twice. If you would rather it stayed closed, ask the chat: it sends `@DESK --desk-follow off`, and from then on a tab opens only when a script or command needs your answer (`--desk-follow on` brings following back).

- **What waits for you:** without trust, every script that changes files or git, a session operation, and a command off the allowlist (that command alone). With or without trust, a command the chat sends with `@DESK --run <command>` (one that needs your console: ssh or sudo asking for a password, a device on your network, a program outside the sandbox; it runs at the tab's console on y), a script the chat marks `@DESK` because you asked to see it first, and the harness commands a chat used to hand you to paste (`--trust review`, `--trust <session>`, `--agent-allow` and the like), sent as `@DESK <options>`: the tab shows the whole command, in red when it lets the chat do more on its own, and runs it as you at that console, so you answer its own questions there.
- **Views:** a full screen with its guide pinned at the top left. The views go by what a script does, the same whether the chat is trusted or not: `1` changes (file edits, git, session operations, sent for your approval or applied on their own by a trusted chat), `2` the chat's thinking (reads, probes, searches, checks), `3` both in time order, `4` only what waits for your answer now. `o` shows or hides outputs.
- **Scrolling:** arrows, PgUp/PgDn and Home/End; a held arrow or the mouse wheel speeds up the longer it goes, up to half a screen a step. Switching views and toggling outputs keep the line you were on at the top; End follows new scripts again.
- **The preview:** each script placed against the files as they are now, like an editor's diff view: the real file's line numbers, the lines around each change, removed rows on red and added rows on green, lines the edit keeps as plain context, and the code coloured as an editor colours it (with Pygments, a real parser for some 500 languages, comments and strings that span lines included; without it, a simpler built-in colouring for the common languages). It warns when an OLD is no longer in the file or occurs more than once, shows new files in green, marks every `@RUN` as running on your computer outside any sandbox, and shows a push in red; a script whose changes did not apply (a refused, mismatched or malformed change holds the whole script back) or that you cancelled shows its hunks in gray under a NOT APPLIED line, so only changes that landed are red and green.
- **Answering:** a script that arrives comes to the top of the screen. `y` runs it as you once its last line has been on screen, right in the tab: its output is added under it as it comes (a push waiting for a sign-in says so) while the view follows it (scroll away and it stays put; End follows again), and it goes back to the chat whole; the run is a process of its own, so closing the tab or its window does not stop it, and y and n wait while it goes, while `e` stops it (the chat hears it ran with exit "stopped", with what it printed so far; a run whose process died on its own is recorded as "interrupted" the same way, never offered for a second `y`); and only a harness command with questions of its own leaves the screen for them, coming back on Enter; before that, `y` scrolls on into it. `n` cancels it. In the thinking view `y` brings the waiting script up instead. A `--trust review` sent to the tab lists the trusted work right there, reloads automatically whenever new commits land on the checkpoint branch, flushes any dirty `.terminal-only/` project memory before switching branches on keep or discard, and takes its choice as one key, with no `y` first: `k`, `c`, `p` or `d` (`r`, `m` and `x` ask for the number); `y` still opens the whole review at the tab's console. `q` closes the tab. The chat names the answer it recommends for its work under the review's keys and in the tab's bottom bar; you still choose. A key pressed in the first 1.5 seconds after a script or review comes up is ignored, and the tab asks you to press it again, so typing meant for another window cannot answer it.
- **Several things waiting:** requests that touch different things (another folder, another branch) can be answered and run side by side, up to three at once, so a reinstall no longer holds back a merge; the harness decides it from what each one touches, and a script that could touch anything runs alone. The prompt stays at the bottom while you scroll what is above it. `s` shows the next waiting prompt and goes round, so a skipped one always comes back. `e` stops a run.
- **What the chat knows:** every run tells the chat what its tab holds: what runs, what waits for you and what is queued behind what, so it does not ask for a key that is not wanted.
- **Workers:** a worker's window uses the same screen, read-only.
- **Telling the chat:** `t` opens a line at the bottom; what you type (Enter sends it) reaches the chat at its next harness run, the same way as the menu's Message a chat or `--tell`, so it need not stop. Typing starts only after `t`, so `y` and `n` stay single keys. **Waiting:** the chat waits up to 90 seconds for your key (`LLM_HARNESS_DESK_WAIT`); a later answer reaches it in its next run's footer.
- **Updates:** a tab restarts itself on new code after an update, and a chat never sends to a tab still running older code.
- **Off:** `LLM_HARNESS_DESK=0` brings back the old hand-over text, which other systems still use.

### The web page

`llm_harness --ui` (or the menu) opens a page served from your own computer at `127.0.0.1`, behind a token; other devices reach it only when you ask for it with `--lan`.

- **One tree:** each session is a card under the one that split it off, showing its role, its state and its files. You can filter the cards and drag them where you want them.
- **Answers on the card:** what a desk tab waits for shows as rows in that session's card, one per run that can go side by side. The usual answer acts at once; Stop and every other choice ask you once more. "Waiting for you: show next" walks through them.
- **One console per card:** the chat's output, switched on or off per card and kept across reloads. A prompt that waits borrows it to show what it would run, then gives it back.
- **Teams:** open proposals are reviewed and edited there, one after the other, and leave the page once they are answered.
- **Same powers as the terminal:** an answer given on the page and one given in the desk tab are the same answer.

The flows are described in [docs/specs/web-ui.md](docs/specs/web-ui.md).

## Worker server for another program (new, on trial)

Another program can lend its AI the harness's careful editing without giving it a shell. `llm_harness --mcp-http` is a small MCP server (Streamable HTTP) for that: each job is a run with its own folder and its own token, and the AI holding the token sees that folder and nothing else.

    llm_harness --mcp-http --profile worker --listen 127.0.0.1:8931 --state <runs folder>
    llm_harness --mcp-run create --state <runs folder> --ttl 3600 --goal "Revise level 3" --from-page <page.html> --json
    llm_harness --mcp-run end <run_id> --state <runs folder>

- **Tools:** `probe`, `grep` and `view` read; `scoped_edit` and `undo` change files; `layer_triggers`, `layer_open`, `layer_close` and `brief` give the job's rules when they are needed (`--layers <folder>`); `job_start`, `job_status` and `job_stop` run long work in Docker, only from a list you write.
- **Safety:** it listens on this computer only unless you say otherwise, the token is shown once and only its hash is kept, links that lead out of the folder are refused, one run may have 8 calls under way, and ending a run refuses its token and stops its jobs.
- **State:** tested on Linux over HTTP. Not tried yet: a real AI chat as the client, a real Docker job, and the server running on Windows (it is built and installed there). For an AI on another computer, put a private HTTPS front before it.

The steps, with a request to copy, are in [docs/specs/mcp-worker-trial.md](docs/specs/mcp-worker-trial.md); the design is in [docs/specs/mcp-worker.md](docs/specs/mcp-worker.md).

## Reference

The safety model (edits and undo, git, the paste loop and several chats, commits, branches and worktrees), project memory and machine state, languages, the knowledge library, planning and the backlog, the optional code graph (CBM) and the rules (L1) are described in [docs/reference.md](docs/reference.md).

## Repository layout

- `rust/`: the 9-crate Rust workspace (`layered-content`, `scoped-edit`, `harness-core`, `harness-tree`, `harness-rules`, `harness-git`, `harness-desk`, `harness-mcp`, `harness-cli`) — primary runtime; its unit tests run with `cargo test --manifest-path rust/Cargo.toml`.
- `harness.py` / `harness_launcher.py`: frozen Python reference implementation (`LLM_HARNESS_NATIVE=off` fallback only).
- `workflow_commands.txt`: the workflow and rules the AI follows.
- `knowledge/`: the shared library of pitfalls and patterns (including `compactor.txt`), one file per topic, searched with `@KB`; `knowledge/tags.list` holds the official stack, area and workflow tags, each with the other spellings it understands (the plan for the library, Agent Skills included, is `docs/plan-library.md`).
- `playbooks/`: the planning, review and newcomer-introduction procedures printed by `@PLAYBOOK`.
- `run.cmd`, `run.sh`: the launcher. It installs the harness, installs updates from the folder it came from when you press `u` in its menu (not while a chat is trusted there or its trusted work waits for review) and opens the menu; `--install-only` stops before the menu. The install copies it into `.llm_harness`, and that copy does the same.
- `adapters/claude-code/`: the auto-shell hooks, their installer (run by setup) and a guide for Claude Code.
- `adapters/opencode/`: the agent-mode V2 plugin, config sample and setup guide for OpenCode (its refusal checks passed once on OpenCode 2.4.1; not validated yet).
- `docs/trees/tree_master.txt`: this project's architecture tree.
- `docs/backlog.md`: what is known to be missing, deferred, unverified or worth doing.
- `docs/auto-shell.md` and `docs/reference.md`: the auto-shell details and the reference, kept out of this README.
- `.terminal-only/goal.md`, `.terminal-only/notes.md`: this project's memory.
- `tests/`: the test suites; `python tests/run_all.py` runs them all.
- `.github/workflows/tests.yml`: runs the suites on Windows and Linux for every push and pull request, where GitHub Actions is enabled.
- `CHANGELOG.md`: what changed in each release.

## Skills

A skill is a folder with a `SKILL.md` (the Agent Skills format: a `name` and a `description` in its frontmatter, instructions below, optional `references/`, `scripts/` and `assets/`). The harness reads them from the project's `.agents/skills` and `.claude/skills`, then your personal `~/.agents/skills`, then the harness's own `skills` folder; a skill of the same name in a higher folder hides the lower one. Give a skill tags under `metadata:` as `terminal-only-tags: python, debugging` (official names from `@KB tags`), and the footer names it to a session whose tags fit; the AI opens it with `@PLAYBOOK <name>` and runs its scripts through `@RUN` like any other command. A chat opens a skill only after you approve it for that project at your terminal: `~/.llm_harness/bin/llm_harness --skills <project folder> approve <name>` (or `project` for all the project's own skills, `all` for every one), which shows its files and scripts and waits for your y; a change to any of its files asks you again and names what changed, and `revoke <name>` takes the approval back. Approvals stay in your harness home, never in the project. To install skills: `~/.llm_harness/bin/llm_harness --skills <project folder> install <GitHub link or folder>[#<branch, tag or commit>] [<path of a skill or folder of skills>] [--to harness|personal|project]` (a link like `https://github.com/<owner>/<repo>/tree/<ref>/<path>` works too). It shows each skill's source, commit, author, license, files and scripts, and only your y copies them (into the harness's skills folder unless `--to` says otherwise), records them in `skills.lock.json` beside them and approves them for that project; running it again from the same source updates them, and a folder it did not install is never touched. A project skill can hide a global one with `terminal-only-replaces: <name>`. Per project you can switch off a global skill or a whole folder: `~/.llm_harness/bin/llm_harness --skills <project folder> off <name>` (or `off personal`, `off harness`; `on` brings it back; no word after the folder lists what the project sees, with what the quality check found).

### Skill credits

The harness ships no skills of its own yet. Every skill you install is recorded with its source, the commit it was taken from, its author and its license in the `skills.lock.json` of the folder it went to, and `--skills <project folder>` lists them; a skill whose license was not found says so when you install it, so ask its author before you share it.

## Layered content (decided 2026-12-09; rebranded 2026-12-23)

Terminal-Only's layered rules, cases, expandable advice, notes, knowledge, and skills share one mechanism — **layered content** (each kind keeps its own name, so rules remain layered rules) — so the same files can drive other apps' AI features and be edited visually. The format is described in [docs/spec-context-format.md](docs/spec-context-format.md). What works:
- `llm_harness --context-export` prints all of it as layered skills (format `terminal-only-context/2`).
- `llm_harness --context-import <file.json> [--dry-run]`, run in a project folder, checks a file and writes nothing unless all of it holds. New knowledge entries go to the knowledge inbox. A layered skill becomes a project skill folder holding `layers.json` and a `SKILL.md` that other hosts read, and no chat uses it until you approve it with `--skills approve <name>`. Plain `SKILL.md` skills still install with `--skills install`.
- An approved layered skill that fits the session shows in the chat's rules print one layer at a time. The chat reports a condition in words with `@RULE_GO <skill/rule or aspect> <n[, ...]> | <why>`, signals move rules on their own, and the harness makes every move; `--rules` shows you where each session's rules stand.
- **Grouped aspect exits & cross-skill/core fan-out:** word exits may declare one of the closed canonical aspects (`user-intent`, `ui-design`, `code-shape`, `failure-pattern`, `task-stage`); when `>= 2` waiting exits share an aspect, `[L1-Layered]` groups them under `<aspect>: 1) ...; 2) ...`, and `@RULE_GO <aspect> 1, 2 | <why>` resolves all indices against the start-of-script snapshot before moving any cursor. An exit may also carry `"also": ["<rule>#<layer>", "<skill>/<rule>#<layer>", "core/<case>#open"]` for single-hop fan-out across same-skill rules, approved active external skills, and built-in core cases (with two-tier `--context-import` validation, `for`/`requires` role & state preconditions, and non-clobbering cursor preservation).
- **Automatic chat/host mode switching & physical-order `@GIT_COMMIT`:** claiming an `UNCLAIMED` auto-shell session from a manual web chat (or setting `@CHAT_LINK <url>`) automatically clears the prior host metadata so `@L1_REFRESH` and footers switch cleanly to manual chat mode without needing to tell the AI; `@GIT_COMMIT` dispatches by physical position in the script (opening commits before edits never sweep later unverified hunks, post-edit pure doc/tree/CHANGELOG commits run after edits, and post-edit code commits without a preceding `@RUN` are refused).
- One authoring check covers every layered kind: the text a rule shows before anything opens it, which a chat pays for on every turn, is at most 160 characters, and the rest goes behind an exit. A chat's note that breaks it is refused with the template (`<short brief> || <the rest>`, or `(when: <signal>) <text>`, which shows nothing until the signal holds), and an imported skill whose rule breaks it is refused. The template is printed only when a write fails, so the always-on rules stay short. Standing rules (sized by their briefs and compaction) and knowledge (the footer names only an entry's id) are left out.
- The standing rules keep their text in `workflow_commands.txt`, and their short forms are decided by the same engine. Cases keep `@HELP CASE`, and expandable rules keep `@RULE_EXPAND` and `@RULE_DISCARD`.

- Compact mode keeps, for each standing rule, a layer position: whether it is at its brief or its full text, and which rules window it was last printed in full in. So a compact turn leaves out exactly what the current window already showed, and `--rules` lists these positions too.
- A case can name signals (`opens on: ...` in its line), and the harness opens it by itself, once per rules window, when one of them holds. For example, the coordination case opens when another chat hands you work or two chats deadlock, without waiting for the AI to recognise the situation.
- The footer's lines are footer rules on registered signals, including the knowledge lines (`[KNOWLEDGE]`, `[KNOWLEDGE NEW]`), so every footer line has a reason the harness can name.

An exit can also combine conditions with `all`, `any`, `none`, `xor` and `not`, in groups such as `(A or B) and C`, so what the chat reports waits for what the code checks: "the work is ready to close" and no unsaved changes. The harness notes the report, says what is still missing, and moves the rule itself once it holds (see [Combined exits](docs/spec-context-format.md)).

Not built yet: the editor and its test mode (fact 11), and other systems reading the format.

What was decided:

1. **One model.** A rule is a set of layers and exits. Today's rules and their short forms, cases, expandable rules, knowledge entries and skill instructions all become rules of this kind.
2. **Layers.** A layer is text plus `retain`: whether its text stays visible once the rule goes deeper. The default is no: the deeper layer replaces it.
3. **Exits.** An exit belongs to one layer or to the whole rule. It is triggered by a registered signal, which the code detects, or by a condition in words, which the AI judges.
4. **Destinations.** An exit goes to next, back (the layer last visited), first (a full reset), discard (the rule is off for the rest of this session only) or a named layer.
5. **What the AI sees.** The current layer, the retained layers on its path, and the exits written in words. An exit already taken drops out by itself.
6. **Firing.** An exit fires once each time its condition becomes true. A rule moves at most once per turn, and when several exits are true, the first one listed wins.
7. **Signals.** The code publishes the signals it can detect, in pairs where needed (failed, passed again), and import refuses any other. A signal is preferred over words whenever code can detect the event.
8. **Tags stay**, for choosing which packages are relevant; inside a rule they are signals such as `tag:go`.
9. **Layered skills.** A layered skill is a package of related layered rules and supporting files, with its own description, tags and approval. `SKILL.md` skills stay importable for compatibility, and anything from outside still needs approval.
10. **Position.** Where each rule stands is kept per session and shown to the user. A new session starts every rule at its first layer, and a rule changed while in use resets.
11. **Editor.** Import checks the structure before anything is written (unknown signals, exits to missing layers, layers nothing reaches, deep layers with no way out), and an editor gets a test mode that shows what the AI would see for chosen signals and exits.
12. **Optional notes.** A layer may say why it exists and who wrote it.
13. **Terminal-Only first.** Terminal-Only moves to this model first, step by step, keeping today's behaviour at each step, and is the reference for other systems.
14. **The AI only reports.** It follows the text it sees and says when a condition in words has become true. It never picks a destination or sees the rule's structure; the code makes every move.

An example, the debugging rule:

```
rule: debug
  layer 1 "brief"
    text:  Fix directly when the cause is proven.
    exit:  when "the same bug survives 2 fixes" -> next
  layer 2 "ledger"   retain: yes
    text:  Keep a bug ledger of what you observe; write a test and iterate until it passes.
    exit:  when "the test passes but the same code in the system still fails" -> next
  layer 3 "clash"
    text:  Bring the system's surrounding features into the test one at a time until it fails.
    exit:  when "this shows the test itself was wrong" -> back
  whole rule
    exit:  when "the fix works in the system" -> first
```

On layer 3 the AI sees the ledger text (retained), the clash text, and the two exits it can report; the exit into layer 3 is gone, since the rule has left layer 2.

## Your copy of the harness: user or contributor

The folder you cloned Terminal-Only into is where your install comes from, and the harness treats it by role, decided on each machine and never stored in the repository. It is a contributor's copy when its origin is under the GitHub account pinned there (`@GIT_ACCOUNT`), or when the upstream already holds harness memory your git identity committed; any other copy is a user's. In a user's copy the harness keeps its notes and goal for that folder in your harness home (`~/.llm_harness/clones/`), never commits them there, and never shows the owner's notes and goal as yours. Before an update pulls (setup, or the menu's u), a user's copy with commits or edits of its own lists them and asks whether to set them aside on a backup branch `harness-local-<date>` and take the update; knowledge files among them are copied to your knowledge inbox first, so their entries stay searchable, and a no skips that update without touching anything. A contributor's copy pulls as before. Change the role with `~/.llm_harness/bin/llm_harness --role contributor|user|auto <folder>` (auto goes back to detection).

## Developing the harness

Work on this repository through the harness itself, with this folder as the workspace, then rerun setup (`run.cmd --install-only` or `sh run.sh --install-only`), which builds the program and installs it with the rules, knowledge and playbooks. Keep the tree in sync in the same script as each change. After changing the harness, run `python tests/run_all.py` through `@RUN`: it runs every suite in tests/, prints PASS or FAIL per check and one summary, and tests the installed copy (give it the path of a `harness.py` to test that file instead; words after it run only the suites whose file name contains one of them, for example `python tests/run_all.py harness.py wait msg`: run only the suites that cover your change, and the whole run once before a push). The workflow in `.github/workflows/tests.yml` runs it on Windows and Linux for every push and pull request wherever GitHub Actions is enabled.

## Limitations

- In the chat flow you are in the loop for every step: one script per turn, pasted by hand (auto-shell removes the pasting; see Auto-shell).
- Day-to-day use is on Windows PowerShell; Linux is covered by the test suites (the included GitHub Actions workflow runs them on Linux and Windows where Actions is enabled) but exercised less by hand, and macOS is untested.
- Graph searches pay CBM's start-up cost, a few seconds per run.

## Tools evaluated and not used

Coding agents print execution output (tool calls, paths, logs, progress) that is written for the agent itself; chat interfaces already explain things for people. This harness keeps the two layers apart: its own output is compact and written for the AI, and each reply's Talk part and checklist are written for you. That is why the tools below add little here. Their descriptions are as reported, not tested here, except RTK.

- RTK: filters noisy terminal output (tests, git, logs, searches, builds). Tested in this flow: it saved nothing, because the harness output is already compact.
- Headroom: compresses what an agent reads (tool output, files, context). It targets agent apps; here the chat receives only what the harness prints.
- Caveman: shortens what an agent says (answer first, less filler). Replies here follow the Talk and manifest format instead.
- Ponytail: pushes agents to reuse existing capabilities instead of overbuilding. A different problem, which the rules on the current request only and no unrequested refactors address.
- Spec Kit (spec-driven development): a chain of commands writes a constitution, a specification, a plan (with research, data model and contracts) and a task checklist before any code. Its lasting idea, decisions before code and written down so the next chat knows why, is kept here as two short playbooks the AI proposes only when a request leaves several consequential decisions open: `plan-first` for one feature, and `plan-project` for a new project or a big redesign, whose `docs/plan.md` is a decision record, not a specification. Left out on purpose: task checklists and a task lifecycle (agents are reported to forget to tick them, and per-requirement lists push the work into one small change per turn; the active work is a Todo note pinned to the chat doing it, and ownership is the harness's scopes), and a shared active-feature pointer (each chat's session already says what it works on). A plan, Spec Kit's or ours, builds the solution the request names; the step before it, asking whether that solution is the right one (a platform instead of the one app, reuse instead of a rewrite), is in the rules and opens both playbooks.

Execution and judgment are different jobs: `playbooks/review.txt` Step 7 defaults to a cold self-audit in the same chat (never emitting an unasked manual `@SPLIT` review tab during wrap-up) and runs an independent blind-brief `@SPLIT <name>-review` automatically when a trusted swarm leader has `| run <host>` or when you explicitly ask for one.

## Star history

<a href="https://star-history.com/#Vipxpert/Terminal-Only&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=Vipxpert/Terminal-Only&type=Date&theme=dark">
    <img alt="Star history chart" src="https://api.star-history.com/svg?repos=Vipxpert/Terminal-Only&type=Date">
  </picture>
</a>
