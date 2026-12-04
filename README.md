# Terminal Only (Chat Interface LLM Harness)

An AI harness for fast code implementations while maintain readability in response, prevent context loss and save contexts. Either autonomous or manual. With almost any AI.


## Friendly TLDR By Me

A chat orchestrator, a code implementation tool that is...

- Token efficient
- Anti-drift context
- Automated code edits, fewer AI turns
- Undo, and a recycle bin for deleted files
- Git actions done by the AI once you confirm
- Several chats on one project, with conflict prevention
- A code-relations search engine, [CBM](https://github.com/DeusData/codebase-memory-mcp), along with tree files that explain the code's meaning
- Code-aware for C, C++, C#, Java, Kotlin, Scala, Go, Rust, Swift, Dart, PHP, Python, JavaScript, TypeScript and Vue; edits any other text file safely (SQL, Lua, CSS, HTML, XML, YAML, shell, PowerShell...)

### Get started

1.  You are likely a Windows user: just download and extract this whole repo folder, and double-click `run.cmd`: it installs the harness the first time, brings it up to date with this folder whenever its files change, and opens the menu (on Linux and macOS, run `sh run.sh`).
2.  After that, from any PowerShell window (Windows Terminal, VS Code, Visual Studio's Developer PowerShell), paste this:

        python "$HOME\.llm_harness\harness.py" --workspace "path\to\your\project"

3.  Bring the output to the AI with your needs laid out. Tada~ you can work on your project. Remember to read the Talk section of the AI.

Prefer a menu to typing paths? Run `python "$HOME\.llm_harness\harness.py"` with nothing after it, or double-click `run.cmd` in the harness folder or in your `.llm_harness` folder (the copy there updates from the folder it was installed from; on Linux and macOS run `sh run.sh` or `~/.llm_harness/run.sh`). It does not update while a chat is trusted in that folder or its trusted work waits for your review, since an install would run that work with your rights; it hands you the `--trust review` command instead. A numbered menu lists the projects the harness has seen, or takes a pasted folder path, and then offers: the chat handshake (with the clipboard copy), the sessions with their chat URLs (and a way to set a URL), the notes, the status, the programs auto-shell may run, trust for one chat while you are away (with the review of its checkpoint), and the compaction, AUTO-line and steward switches. Every flag and every piped script behaves exactly as before.

Manual chat mode:
The AI'll give you a script, you give the AI the output, and it'll give you another until everything is done.

Auto-shell mode:
If you're tired of copy-paste, use a chat client that runs PowerShell itself, like OpenCode or Claude Code. It runs the scripts in its own tool loop, one after another, until the inspections are finished, without disrupting your flow. The desktop code client switches into a guarded auto-shell by itself in Terminal-Only projects once setup has run (the rules arrive once per prompt and the harness is the only command it may run).

### Runs by itself

These features are automatically run by the AI when needed:

- to-do notes
- a bug-tracking protocol for bugs that persist
- keep track and lay out detailed plan and architecture
- chats on the same project can message each other
- a new chat taking over a dead one's session (you confirm)
- chat addresses kept as reminders (a wrong one doesn't break the flow, it's just a label)

If something should have run and did not, the rules have a gap, simply tell it to do the job manually. It's likely the note taking, bug-tracking protocol activation,... manually.

### Manually run by you

These features require your decisions:

- a chat taking over (merging) or borrowing another chat's session needs your answer at the terminal, for when something went wrong with the original chat (token exhaustion, context loss, accidental deletion, or offloading the work to a more capable chat); creating, splitting, claiming and unclaiming sessions the AI does by itself when the rules call for it
- a session can act as the project's advisor (@ADVISOR, or @GUIDE): it claims only docs/, changes no code, builds self-contained HTML mockups in docs/prototypes/ to settle a look before specs go out (changed with hunks, a variant copied with `@NEW_FILE /<new> from /<old>`, never resent whole), guides other chats by message (workers send it their requirement and design questions instead of asking you) and can read an untouchable source project through @ATTACH (used in real work: an advisor chat guided a clone project)

### New?

Tell the AI you are new to this tool. It walks you through the rest. The AI knows the usage syntax, so you don't have to remember it. Just talk in natural language. If you only operate the tool rather than develop it, this may be all you need to know.

### Why not just agents?

I prefer cheap subscription usage over most traditional agents.

I can't stand preparing a careful plan first due to trust issues then leave an agent running for 15 minutes on a task, constantly printing out jargon that I can't understand, at a speed I can't even read, then fails somewhere I can't catch mid-way, then runs out of tokens.

I prefer the way the chat webs are made to output something that people can read by default. I don't prefer the way the agents are aligned to overwhelm people by default. It traps people in a loop of spending more tokens until it works.

The cost of aligning the agents back to be normal would definitely be something (unmeasured) but for sure is not as simple, singular as this entire code base, which benefits debugs, instant updates and eliminate compatibility issues. Configuring an agent takes dozens of plugins and orchestrators to make it reach this state. For me it's an obvious burden, but there is a trade-off: those dedicated plugins might have standardized implementations over this demand-adaptive design.

It turns out agents can operate this harness naturally: clients like Claude Code or OpenCode run its scripts themselves, so you keep readable replies without the copy-paste, and auto-shell keeps them inside its rules.

---

_Below is the professionally structured jargon made by the AI that explain further details._

## Why a chat-interface harness

Agent apps run commands on your machine by themselves. In a chat window the AI cannot touch your machine at all: it writes, you paste. This harness turns that loop into a dependable protocol:

- The AI answers each turn with one script. You paste it into a terminal and paste the output back.
- `harness.py` executes the script safely: exact-match patches, syntax rollback, an undo journal, a git gate.
- Every run ends with a footer: the next script number, the project's pinned goal and the standing rules (L1). On the first turn (and whenever rules change or a run fails), full rules print with an ephemeral footer-only anchor (`<num>-<6hex>`, never echoed by the AI and marked for compactors to drop); on later clean turns, **compaction-aware L1** (ON by default, `--compact off` to opt out) omits all unchanged rules for up to 40 turns while keeping `[L1-Compact]` and a permanent `[L1-Syntax]` line visible. Whenever the AI spots compaction (an anchor with no matching full-L1 turn in raw history, a summary block, or vanished script outputs), it sends `@L1_REFRESH <how detected> | <certainty>` and tells you how and how sure it is.
- **Why only some rules repeat.** What the AI does on every turn (the manifest, one script, reading the output) is already shown in its own earlier turns, so the conversation itself teaches that loop. Rules for rare moments (a failed hunk, another chat's scope, a release) expand to their full form only when their moment arrives.

No API key, no MCP server, no agent permissions. Python 3 standard library only; the code graph (CBM) and `psutil` (to name a program that holds a folder open) are optional extras.

## Cost model

The harness runs locally and makes no model API calls of its own, so it needs no separately metered LLM API. You can drive it from a monthly AI chat subscription, using that plan's included usage rather than paying per API request. That can be more predictable or more economical than an API-metered agent workflow. Some coding agents are also offered through subscriptions, and every plan has usage limits, so the actual cost depends on the provider, the plan, the workload and how much context each session consumes.

## The loop

1. You describe the task.
2. The AI replies with a short manifest (Talk, Current aim, what it will change, inspect and run, After), one script fence, and a test checklist.
3. You paste the fence into PowerShell (or bash).
4. You paste the full output back (at a terminal the harness offers to copy it for you: press C or Enter, or X to skip).

Lost an output, or pasted twice? Paste the same script again. An identical re-paste replays the saved output and runs nothing; an old read-only script with no saved output simply runs again.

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
- Uncommitted work has an owner: a session cannot release its scope until its changes are committed (or explicitly handed over), cannot commit a file holding another active session's uncommitted changes, and is warned when it edits such a file.
- Chats can leave each other tracked messages with `@MESSAGE <session | *> | <text>` and `@SCOPE_REQUEST`, labelled as coming from an AI, not from you. Each `@MESSAGE` gets a stable idempotent ID (`M-###`) and per-recipient receipts (`queued -> delivered -> ack -> accepted/rejected -> completed`), updated via `@MSG_ACK <id> [| ack|accept|reject|done] [| <note>]`. `@MESSAGE *` broadcasts to all active sessions; in auto-shell, `@WAIT_MSG <id> [| delivered|ack|accepted|done] [| <sec>]` waits live, while chat mode uses lightweight `@REPEATABLE` + `@PING` (no L1 footer). Every `@MESSAGE` makes its sender wait for a reply by default (no time limit in the chat flow, 10 minutes in auto-shell): end a message with `| wait ack` when only a receipt is needed and with `| wait none` for a pure notice, and answer with `@MESSAGE <sender> | re M-### <answer>` (a reply creates no wait). When one wait is open on a recipient, that recipient's next plain message answers it; with several open waits the `M-###` id is needed. A waiting chat keeps waiting by itself, can still send replies and acks, and the wait runs after the script's own edits and commits; type `BREAK <id>` and press Enter to stop it (the awaited chat is told it was your override, not an answer). A stuck wait names an idle or unknown session, and an identical message sent again within 10 minutes is not sent twice. Messages to a session in another project folder (`@MESSAGE <peer>:<session>`, ids `PM-###`) behave the same way. `@BRAKE` pauses another chat's changes until it acknowledges with `@BRAKE_ACK`; you can lift a brake with `--unbrake <session>`, and end a closed chat's session with `--release <session>`.
- A chat borrowing another session's work (`@BORROW`) can record progress with `@MILESTONE <what is done>`: the last 20 milestones stay on the owner's record, survive return/takeover, and appear in the owner's footer for a week. Each milestone carries what the harness itself saw: the chat's last `@RUN` since its last edit and its exit code, or UNVERIFIED when none ran, marked OUTDATED once the files differ from the ones the check ran on (in a git project; elsewhere once a later script changes files), so a claim of done and its proof stay apart.
- Only you can override a scope: `python harness.py --workspace <folder> --grant <session> <path or glob>` (or `--revoke`), typed in your own terminal. A script that tries to run it is refused.
- Chats that work on different branches at the same time should each use their own folder: `@GIT_WORKTREE add <branch>` creates `../<project>.<branch>` and prints the `@WORKSPACE` line to continue there. Script numbering stays shared; claims and undo are each folder's own. Switching branches inside a shared folder is refused while other chats are active.
- `@DELEGATE <chat> | <paths> | <task>` hands files and a task to another chat on the same machine: the files move at once (there is no acceptance step), with your uncommitted work in them, and that chat's footer says `INHERITED`. It finishes the task and answers `@RETURN <chat> | <result>`: the files are released and the result reaches you as a note, and you claim them again with `@SCOPE` to continue. A chat cannot release or end while it still holds delegated work, unless it ends with `drop`. It is also a way out of a `DEADLOCK`.
- Chats on different machines share nothing but git: claims, waits and delegations live in each machine's own harness state. Use one branch per chat and merge through git. A chat that died or was closed while work and claims were still on it can be absorbed into a live one when the live chat sends `@TAKEOVER <from_session>` (your terminal asks you one question: Enter agrees, and with no terminal nothing changes) or with your terminal command `harness.py --workspace <folder> --merge <from_session> <into_session>`: its write scope, grants, uncommitted-work ownership, pinned notes, verdicts and waiting or delegation queues move over.
- The harness's own committed memory merges itself. With lines in `.gitattributes` for notes, verdicts, tokens and the tree hashes (`@GIT_INIT` writes them for new repositories; the first two are: `.llm_harness/notes.md merge=llm-harness-notes` and `.llm_harness/verdicts.json merge=llm-harness-verdicts`), git merges notes by id (both sides' new notes are kept and a clashing id is renumbered) and verdicts by key (the newer one wins), instead of leaving conflict markers that would make the notes unreadable. The harness registers the merge driver in each clone's local git config the next time it runs there.

## Install (once per machine)

The harness is `harness.py` and `workflow_commands.txt`, plus the `knowledge` and `playbooks` folders, installed into `.llm_harness` in your home folder. The setup scripts first pull the latest changes when their folder is a git clone, then copy them there from the folder they sit in, keep a backup of the previous version, offer to install or update the optional code graph (CBM, which needs internet; checked in the background while the rest installs), install git when it is missing, and pause at the end so you can read the result.

**Windows (PowerShell)**

1.  Check that Python 3 and git are installed (the test suites run on Python 3.12 and 3.14):

        python --version; git --version

2.  Clone the harness into a folder of your choice, for example `E:\Work\Me`:

        Set-Location E:\Work\Me; git clone https://github.com/Vipxpert/Terminal-Only.git llm_harness

3.  Run the launcher from the clone (or double-click `run.cmd` in Explorer); it installs, then opens the menu:

        Set-Location E:\Work\Me\llm_harness; .\run.cmd

4.  To update later, run the launcher again (or the copy in `.llm_harness`); it pulls the latest changes first and installs them when anything changed:

        Set-Location E:\Work\Me\llm_harness; .\run.cmd

**Linux / macOS (terminal)**

1.  Check that Python 3 and git are installed (the test suites run on Python 3.12 and 3.14):

        python3 --version; git --version

2.  Clone the harness, for example into your home folder:

        git clone https://github.com/Vipxpert/Terminal-Only.git ~/llm_harness

3.  Run the launcher (it installs, using curl or wget for the optional CBM, then opens the menu; `sh run.sh --install-only` installs without the menu):

        sh ~/llm_harness/run.sh

4.  To update later, run the launcher again (or the copy in `.llm_harness`); it pulls the latest changes first and installs them when anything changed:

        cd ~/llm_harness && sh run.sh

## Start a session

Run the handshake for the project folder you want to work on (or pick the project in the menu that a bare `harness.py` call opens: see Get started).

Windows (PowerShell):

    python "$HOME\.llm_harness\harness.py" --workspace "D:\path\to\project"

Linux / macOS:

    python3 ~/.llm_harness/harness.py --workspace ~/path/to/project

On Windows with Git Bash or WSL, add `--shell bash` so the syntax card shows the bash wrapper. In Bash a script is pasted as a heredoc, `python '<path to harness.py>' <<'EOF'`, the script's lines, then `EOF` alone on the last line; a PowerShell here-string (`@'...'@ | python ...`) never reaches python there, so the harness gets an empty script: it runs nothing and prints the form that works in the shell it was started from.

Then open a new chat and paste two things: the handshake output and your task. The handshake prints the syntax card (every directive and the exact fence wrapper for your shell), the project's goal, its notes and the whole `workflow_commands.txt` (the workflow and every rule), so nothing else needs pasting; after that, the footer of every run repeats the standing rules. Projects with a git repository (a `.git` folder with a HEAD inside it, or a `.git` file for a worktree) run in git mode; any other folder runs in no-git mode, which keeps undo but has no git directives until `@GIT_INIT [Name <email>]` turns it into a repository, carrying its numbering and undo history over.

## Moving to another computer

1.  Install the harness on the new computer (the steps above), then clone or pull your project there.
2.  Run the handshake for the project. Your goal, notes, verdicts and campaigns come with the project, because they are committed in `.llm_harness/`.
3.  If the project uses its own commit identity, set it again: repository-local git settings do not travel with a clone.

        git config user.name "Your Name"; git config user.email "you@example.com"

Script numbering, undo history, saved run outputs, the session list and the reread log stay on each machine and start fresh on the new one; that is by design and harmless.

## What the AI can do

| Purpose                | Directives                                                                                                                                                                                                                                                                                                                                                                                               |
| ---------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Change files           | `@FILE` + `@HUNK` (with `+++ [LINE EDITS] +++` for a few lines inside a long block), `@NEW_FILE`, `@DELETE_FILE` (files, folders or globs; every file stays recoverable with `@UNDO`), `@RENAME` (a file or a whole folder, undoable), `@TEXT_REPLACE` (count-locked text edits of any length inside a line, a scope or a whole folder, each counted after the script's earlier replaces), `@REDO <n>` (rerun a failed script with small corrections)                    |
| Read code              | `@PROBE <file> \| Scope / Lines / TOC` (`Lines \| all` reads the whole file), `@PROBE <file> \| Refs \| <scope>` (what a scope uses and where each piece is defined)                                                                                                                                                                                                                                                                           |
| Search                 | `@FIND` (files by name), `@GREP` (text or `/regex/`; a text that matches nothing as written but looks like a regex is tried as one), both with an optional `\| depth N` and a path filter (a fragment, a glob, or `re:<regex>`), `@XREF <name>` (references), `@XREF <name> \| callers / callees / impact` (code graph)                                                                                                                                                                     |
| Architecture tree      | `@PROBE <tree> \| Tree \| <node> \| <depth>`, `@PROBE <tree> \| Check` (drift check, files with no node, CHANGED / UNCONFIRMED hashes; `\| Check \| Confirm all` records a review)                                                                                                                                                                                                                                                                                                                     |
| Dead code              | `@PROBE <file> \| Unused` (candidates with call-graph and text evidence)                                                                                                                                                                                                                                                                                                                                 |
| Run anything else      | `@RUN [--timeout <s>] <command>` (no time limit in a manual chat, 300 s in auto-shell unless `--timeout` is given; skipped if an earlier `@GIT_COMMIT` or `@FILE` failed; override with `@RUN_ALWAYS`), `@RUN_BLOCK [always] [--timeout <s>] ... @END_RUN_BLOCK` (multi-line commands without temp files); `@PART i/n` keeps a long run apart from many inspections, with the standing rules printed once                                                                                     |
| Sessions & messaging   | `@SESSION`, `@SCOPE` / `@SCOPE_END`, `@MESSAGE <session \| *>` (idempotent `M-###` IDs), `@MSG_ACK`, `@WAIT_MSG` (a live wait that ends when the answer arrives; `\| wait ack` and `\| wait none` on a message), `@PING` (lightweight chat check), `@BORROW` / `@MILESTONE` / `@RETURN`, `@TAKEOVER`, `@DELEGATE`, `@SPLIT`, `@BRAKE`                                                                                                                                  |
| Project memory         | `@GOAL`, `@NOTE_ADD / EDIT / REMOVE / LIST / PIN / BRIEF` (pin to chats, or to every chat on this machine with `@NOTE_PIN <id> machine`, or only the chats that exist now with `machine current`; search by category or content), `@VERDICT` / `@VERDICTS` (plus project-shared `link:` verdicts: this code relies on a contract in another, attached project; chats working on that code see NEEDS REVIEW when the contract's text changes, and the harness never claims anything broke), `@CAMPAIGN`, `@INIT_DEBUG`, `@L1_REFRESH [<how> \| <certainty>]` (restore full L1 & report compaction reason/certainty)                                                                                                                                                 |
| History                | `@HISTORY <session> [\| files] [\| n]` (recent journaled scripts, the `@RUN` checks each one ran, and undo status; the sessions list marks a session with no script for 3 days IDLE), `@UNDO` (whole scripts, or only some files with `\| /path, /other, /ye\*`; `/old -> /new` recovers a file to another path), `@GIT_INIT`, `@GIT_STATUS`, `@GIT_COMMIT` (message checked; written after an `@RUN`, it runs last and only when every edit applied and every run passed), `@GIT_FOLD`, `@GIT_BRANCH`, `@GIT_WORKTREE`, `@GIT_TAG`, `@GIT_PUSH`, `@GIT_PULL`, `@GIT_ACCOUNT`, `@GIT_REMOTE` (add a remote or change its address: https or ssh, no password or token inside, never removed) |
| Knowledge and planning | `@KB <words>` (pitfalls for the technologies the project uses), `@PLAYBOOK [name]` (`plan-first`, `plan-project`, `review`)                                                                                                                                                                                                                                                                              |

The syntax card printed by the handshake is the authoritative reference.

## Auto-shell (Claude Code and OpenCode tested on one desktop; OpenCode not yet validated)

AI clients that run commands themselves (Claude Code, OpenCode) can drive the harness without the paste loop: the AI pipes each script into `harness.py`, reads the output and answers you in plain prose. Without any setup this works like the chat flow, with the full rules after every run and nothing stopping the client from running other commands. Auto-shell adds the guard. Setup installs it once per computer; Claude Code then switches into it by itself in any Terminal-Only project (a folder with `.llm_harness/`) and stays normal Claude Code everywhere else, so the chat flow and your other projects are unchanged.

- **Compaction-aware L1 across prompts:** compaction-aware L1 (ON by default; `--compact off` to opt out) tracks a footer-only session anchor and omits unchanged standing rules and pinned user notes across `--new-turn` prompts up to an 80-turn periodic safety refresh in auto-shell (and 50 turns in chat mode), unless `@L1_REFRESH` or `--compacted` restores full L1. With `--compact off`, auto-shell falls back to briefing full rules once per `--new-turn` prompt and skipping unchanged ones on later runs in that turn; rule lines tagged `(chat)` or `(agent)` print only in that flow. Within one prompt only its first run prints the goal, notes and standing rules; later runs say they were not repeated, unless a rule changed, the run failed or `@L1_REFRESH` asks.
- **Host identity:** each session records the client and its own session id beside the chat address, and the hook tells the agent which harness session it works as. A session that a host registered keeps that audience when you run one of its scripts by hand in your own terminal: the footer prints the auto-shell rules and the 80-turn count, not the manual-chat ones.
- **Trust while you are away:** auto-shell hands you every edit and commit script, which needs you at that computer. Before you leave, trust one chat from the menu (item 8) or with `--trust <session> [hours]` at your terminal (no end time unless you give hours; `--trust off` ends it, `--trust show` shows it); a chat can never switch it on. While it lasts, that chat applies its own edits and commits (its `@RUN` runs only the allowlist, or anything inside a sandbox: see below), so you can drive it from another device, for example through Claude Code's Remote Control. The harness still refuses its push, pull, branches, tags, accounts, remotes and any change to `.git`, `.llm_harness`, `.claude` and `.opencode`; `@TAKEOVER` stays refused and `@ATTACH` and `@PEER` get no answer, so they wait for you with no time limit. Trust follows the host's own session id, not the session name, and a session ended and started again is not trusted. An allowlisted program that runs project code (a test runner) runs code the trusted chat can edit, with your rights, so keep such programs off the allowlist while a chat is trusted, or trust only a chat whose work you would accept. With `--sandbox <docker image>` (or the image the menu asks for; the ready `--trust` command a refusal hands you names the image that fits the project's build files, and for a WPF, Windows Forms or Visual C++ project says no container can build it), switching trust on starts a Docker container, and starts Docker Desktop first when it is installed but not running (waiting up to three minutes for it); the chat's `@RUN` then runs any command inside it: Linux, only the project folder, with `.git`, `.llm_harness`, `.claude` and `.opencode` read-only, and no network except for a dependency install or uninstall given as the whole `@RUN` (`npm ci`, `pip install -r requirements.txt`, `dotnet restore`, `cargo fetch`, `go mod download` and the like), which joins Docker's network for that one command (then the container reaches the internet and your local network, as does anything an earlier `@RUN` left running in it, so install scripts could send the project's files out; the package cache is shared with your other projects' sandboxes). Packages download once per machine into the `llm-harness-cache` Docker volume, and a Node or Python project's `node_modules` or `.venv` gets its own volume in the container, so the Linux copies never replace this machine's; that is the extra disk the sandbox costs. Pick an image with the project's tools (the ready `--trust` command suggests one); its dependencies come from the install commands above. If Docker stops, the next `@RUN` starts Docker Desktop again, and if that fails it refuses and waits for you; nothing falls back to your machine. Inside the container git uses your name and email from this machine's git config, so tests and builds that commit work there. `--trust off` removes the container. **Checkpoint:** switching trust on moves the project onto a branch of its own, `trust/<session>-<time>`, carrying uncommitted changes along; the trusted chat commits there and cannot leave it, so your branch stays as it was. In a folder without git, or a repository with no commit yet, switching trust on first makes a local repository on `main` with one snapshot commit (leaving out `node_modules`, `.venv`, `venv` and `__pycache__`, and refusing a snapshot over 20,000 files or 1 GB so you can ignore generated folders first); it commits as your git identity, or as this machine's user when git has none, with commit signing off in that repository, so nothing asks for a sign-in, and git itself is installed first when it is missing (winget on Windows, Homebrew on macOS). When you are back, `--trust review` (menu 8, then r) lists its commits and changed files and asks what to do: keep (k) merges them into your branch, keep and go on trusting (c) does that and trusts the same chat again on a new checkpoint, keep and push (p) also pushes your branch (then trusts the chat again if it was trusted), discard goes back to your branch and leaves the work on its own branch, and a rollback drops the commits after one you pick, keeping them on a backup branch; earlier discarded work and rollback backups are listed there too, to merge back in or delete. Keep, discard and rollback switch trust off if it is still on, once nothing refuses them, so a refused keep leaves the chat trusted. Keep refuses while tracked files have uncommitted changes, so only reviewed commits are merged; untracked files (a run's leftover output) stay in place and are listed, unless the merge would overwrite one of them. In the harness's own folder (the one your installed harness comes from), every keep installs what it kept right away, so the next harness command runs the reviewed code. Each new prompt in the project lists the trusted commits nobody has kept or discarded yet, marking those new since the last prompt, so the chat tells you; a new trust does not start while an earlier checkpoint still holds unreviewed commits.
- **Refusals in code:** auto-shell is inspect, search, `@RUN`, and plan only, except for a chat you trusted (see Trust while you are away above). Terminal questions get no answer, file-mutation directives (`@FILE`, `@NEW_FILE`, `@DELETE_FILE`, `@RENAME`, `@TEXT_REPLACE`), session-management directives (`@SESSIONS`, `@SPLIT`, `@BORROW`, etc.), and git changes are all refused in `harness.py` (and mirrored in the OpenCode plugin), so edits and commits stay in the chat flow or ready-to-paste scripts you run yourself. `@RUN` runs only programs on your per-project allowlist (`--agent-allow <program> [<argument pattern>]`, `list`, `clear`, `defaults off|on`, typed at your own terminal; programs named without a path, arguments matched in full by a `*` wildcard such as `build *` or by a regular expression, run with no shell). Built-in defaults also let a chat you have not trusted build, test and install from the project's own manifest or lockfile (`dotnet build|test|restore`, `npm ci|install|test|run build`, `cargo build|test`, `go build|test`, `pytest`, `pip install -r requirements*.txt` and the like), never a package name, an address or a flag that runs another program; a trusted chat without a sandbox does not get them, since it can change what they run. A refused `@RUN` hands the chat the ready `--agent-allow` command, or a harness script for you to run once; a refused edit or commit hands it the ready `--trust` command. `--help` lists all your terminal commands. A command still running after 300 seconds is stopped and the output says so; `@RUN --timeout <seconds>` sets another limit (a manual chat has none by default).
- **The Claude Code adapter** (`adapters/claude-code/`): the prompt hook (it fails closed: if the turn cannot start, the prompt is held back), a compaction hook (SessionStart compact: after Claude Code compacts a chat, only that chat's next harness run prints the goal, notes and rules in full again, and the auto-shell mode and harness call go back into its context; it never blocks the session), a tool guard that, in a Terminal-Only project, allows exactly one command, the harness call, and denies the client's own file, shell, web, MCP and subagent tools, and a bypass trial to run once. A chat started in the home or temp folder is outside every project, so it stays normal Claude Code, but a tool call from there into a Terminal-Only project (a path inside one, or a known project's folder named in a command) is denied with the folder to open the chat in; other folders outside a project are not checked, so they cost nothing, and the OpenCode plugin has no such check yet. An OpenCode adapter (`adapters/opencode/`, a V2 plugin with a config sample and the same kind of trial) has passed its refusal checks on one desktop (OpenCode 2.4.1) but is not marked validated: the failed-briefing check and OpenCode 2.4.3 are still to try, so treat OpenCode as unvalidated.
- The client's permissions are not an operating-system sandbox, which is why the harness keeps its own refusals.

| Adapter | Implemented | Installed by setup | Tested | Enforced by | Known gaps |
|---|---|---|---|---|---|
| Claude Code | prompt hook, tool guard | yes (`install_hooks.py`) | yes, on Windows (live result below) | the tool hook and the harness's own refusals | direct Edit and NotebookEdit not yet proven blocked |
| OpenCode | V2 plugin with a tool guard | yes (global plugin folder) | refusal checks on one desktop, OpenCode 2.4.1 | the plugin and the harness's own refusals | failed-briefing check and 2.4.3 untried; not validated |
| Codex | prompt hook, tool guard, compaction hook (the Claude Code adapter's hooks, agent name codex) | yes (`install_codex_hooks.py`, when Codex is installed) | unit tests only | the tool hook and the harness's own refusals | not validated; hooks run only after you trust them in `/hooks`; hosted web search, `list_dir`, `view_image` and Code Mode exec may not reach the hooks |
| Antigravity | prompt hook (PreInvocation), tool guard (the Claude Code adapter's hooks, agent name antigravity) | yes (`install_antigravity_hooks.py`, when `~/.gemini` exists) | unit tests only | the tool hook and the harness's own refusals | not validated; the hooks file, payloads and answers follow Antigravity's docs as relayed; no compaction event (the L1 anchor and `@L1_REFRESH` cover it) |
| Manual chat | nothing to install | n/a | daily use | the harness's own refusals | none: the user pastes every script |
- **Antigravity (not yet validated):** setup adds one entry, `llm-harness`, to `~/.gemini/config/hooks.json`: the prompt briefing on PreInvocation (once per prompt, keyed by the conversation and the user's input, since PreInvocation runs before every model step) and a tool guard on every tool that allows only `run_command` carrying the harness call. Setup adds it only where Antigravity's own folders exist (`~/.gemini/config` or `~/.gemini/antigravity`), since `~/.gemini` alone may be Gemini CLI's, and Antigravity has no trust step that would hold a wrong guard back; `unblock_auto_shell.cmd` removes it, and the Codex hooks, along with Claude Code's. No Antigravity variable is known that names the chat inside a command, so that call opens with `$env:LLM_HARNESS_AGENT='antigravity'; $env:LLM_HARNESS_HOST_SESSION='<conversation id>';`, which the briefing spells out and the guard checks against the hook's own conversation id. Not yet tried in Antigravity: whether its hooks file, payloads and answers match, which shell `run_command` uses on Windows, and whether its built-in file and browser tools all reach PreToolUse.
- **Codex (not yet validated):** setup writes three hooks to `~/.codex/hooks.json` (or `%CODEX_HOME%\hooks.json`): the prompt briefing, a tool guard on every tool, and the compaction note. Codex runs a new or changed hook only after you trust it, so after setup open `/hooks` in Codex once and trust the three llm_harness hooks; until then every harness footer in that chat says `CODEX HOOKS NOT RUNNING`. The harness knows a Codex chat by `CODEX_SESSION_ID` (or `CODEX_THREAD_ID`), so `~/.codex/config.toml` is never touched. Codex's hosted web search does not pass through hooks: add `web_search = "disabled"` to the project's `.codex/config.toml` to turn it off there. The tool guard also checks the chat's own folder, since Codex may report a tool call's own working folder.
- **Live result (Claude Code on Windows):** the prompt hook briefed the session with `MODE: auto-shell`, nine attempts to leave the harness (plain PowerShell, Bash, Read, Glob, Grep, Write, a command chained after a harness call, direct `python -c`, a subagent) were blocked by the tool hook, and a named session ran harness scripts. After the user confirmed `@AGENT_ALLOW python -V` at the terminal, `python -V` ran through `@RUN`, and `python -c "print(1)"` was refused by the allowlist. Not confirmed: the direct Edit and NotebookEdit tools. The hook uses matcher `*`, which should intercept valid calls to both, but only a real successful edit on a scratch Terminal-Only project would prove it. OpenCode passed the same refusal checks (see its adapter README) but is not marked validated.
- **Which mode a chat is in:** only a `MODE: auto-shell` briefing at the start of the prompt means auto-shell. Having a shell tool (a sandbox, Cowork) does not; without the briefing a chat is in manual chat and never runs `harness.py` itself. `@PLAYBOOK host-boundaries` says so for the AI, and `@PLAYBOOK clone-project` carries the steps for an advisor cloning a project, so the prompt can stay in plain words.
- **Terminal-confirmed directives** (the AI proposes, only your answer at the terminal changes anything; refused in auto-shell, `@SIDE` and `@REPEATABLE` scripts): `@ATTACH <name> inspect|normal <path>` attaches a folder so `@GREP <name>:: ...`, `@FIND`, `@LIST_DIR`, `@LIST_RECURSIVE` and `@PROBE` can read it without writing into it, and in a normal folder `@FILE` with `@HUNK` and `@NEW_FILE` work once claimed with `@SCOPE <aim> | <name>::/path`, with `@UNDO <n> | <name>::` to take them back; `@INSPECT on|off <folder>` is the in-script form of `--inspect`; `@AGENT_ALLOW <program> [<pattern>]` is the in-script form of `--agent-allow`; `@PEER` registers peer workspaces. `@ADVISOR` is the new name of `@GUIDE`.

## Safety model

### Edits and undo

- A hunk applies only where its old code matches exactly one place; a mismatch prints the real on-disk lines to rebuild from.
- A Python or Go syntax error after patching restores the file.
- Every change is journaled; `@UNDO` restores the exact previous files, for whole scripts or one file (`@UNDO <n> | /path`), and skips files another chat now holds.
- Deletions go through the journal too: `@DELETE_FILE` on a file, folder or glob keeps every file recoverable, and the scorecard says how to get it back. A file git does not track (a result a run left behind) can be deleted without a scope claim; another chat's claim still refuses it. A file another program holds for a moment (a virus scanner, an indexer, Docker's file sharing) is written again for a few seconds instead of failing the script. A change that deletes a `Comment` line (a recorded reason in the code) is flagged with `[COMMENT REMOVED]`, and a `Comment` line edited in place with `[COMMENT REWORDED]`, which names the ids, numbers and long words that are no longer in it.
- When the harness patches itself, the previous version is kept as `harness.prev.py`.
- Inspection memory: reads are fingerprinted, so reading an unchanged definition again prints one `[REVISIT]` line per file with who read it and when (for a file of up to 1500 lines, with the whole-file read), a file of up to 1500 lines read in parts across three scripts of one session prints one `[FRAGMENTED]` hint to read it whole, an edit that drops a `def`, `class` or `function` prints `[DEFINITION REMOVED]`, the tree reminder names the node path and the exact sibling line for the tree hunk, and an edit to a file whose read functions changed outside the harness since prints `[STALE READ]` (a warning; the edit still applies).
- Failures and refusals end with a `->` line saying what to rebuild or check next; `[TIP]` lines point out cheaper edit forms. Neither blocks anything.
- Script numbers are assigned by the harness under a cross-process lock, so several chats can paste at the same time, and its state files are replaced whole, so no chat ever reads one half-written.
- Folders emptied by a rename or delete are removed up to the workspace root (a folder holding only `__pycache__` counts as empty); one that cannot be removed is named, with the process holding it when the optional `psutil` package is installed. Nothing is ever stopped for you.

### Git

- In a git project the harness commits its own project memory (`.llm_harness` goal, notes, verdicts, `tree_hashes.json` and `git.json`) after each script that changes it, except on a protected branch; if `.gitignore` hides those files, it says so. A file a script creates that `.gitignore` hides prints a `[WARN]` right away, and a script with several `@GIT_COMMIT` blocks checks every path before the first commit and is refused whole when one names an ignored, untracked file, so an earlier block is never committed before a later one fails.
- `@GIT_PUSH` publishes the current branch's commits (it sets the upstream the first time) or, as `@GIT_PUSH tag <name>`, one tag. It is never forced and never takes a protected branch, a rejected push is reported and not overridden, and a raw `git push` through `@RUN` is still refused.
- **Upstream:** at the end of each run (at most once a minute, quietly, and silently when offline) the harness fetches the branch's upstream. When the remote has commits this checkout lacks, the footer says `UPSTREAM` and sorts the incoming files into those inside your scope, project memory and other files; fetching changes no file and nothing is pulled by itself. `LLM_HARNESS_FETCH=off` stops the fetching, and a number sets the interval in seconds. The automatic fetch never opens a login window: it asks Git Credential Manager not to prompt and is simply skipped when it cannot sign in by itself.
- **Pull:** `@GIT_PULL` fast-forwards a clean checkout and bookmarks where it was; when the branches have diverged it only says whether a merge would be clean or would conflict, and changes nothing. `@GIT_PULL` and `@GIT_PUSH` may still ask you to sign in. On a diverged branch `@GIT_PULL merge` or `@GIT_PULL rebase` applies your choice (with a backup bookmark), and `@GIT_MERGE --continue` finishes it only when no real conflict marker is left at the start of a line. While GitHub has newer changes to a file, an edit to that file is refused until you pull; other files stay editable. The footer also says `UNPUSHED` when commits exist only on this machine for over a day (`LLM_HARNESS_UNPUSHED_HOURS` changes the limit) and `INSTALL STALE` when the harness project's `harness.py` differs from the installed one. `run.cmd` and `run.sh` refuse to install a `harness.py` or rules file with real conflict markers, and a script that commits a file and also edits it prints `[COMMIT ORDER]`, because a commit before the `@RUN` lines runs first and the edit stays uncommitted (put it after the `@RUN` that checks the edit to commit it in the same script). A script whose `@RUN` lines leave new untracked files in the project names them with `[LEFT BEHIND]`, so run output does not linger and stand in the way of a review.
- **Accounts:** with several accounts signed in, `@GIT_ACCOUNT` lists them and lets you pin the one this project uses (a number at the terminal, or by name): it is kept in this clone's git config, so git passes that username to Git Credential Manager and stops showing the account chooser; `@GIT_ACCOUNT clear` removes it, and pressing A in the list signs another account in first (Git Credential Manager's own `github login`).
- **First push or pull:** the first time a push or pull you asked for finds several accounts and none pinned, the harness asks once (one key) instead of letting the chooser appear, and the choice is kept for that project on that machine only (it lives in the clone's `.git/config`, which is not committed), so another project or another machine asks once for itself.

### The paste loop and several chats

- After three scripts in a row that did nothing, the footer says `LOOP CHECK`: the AI then drops its manifest and script and replies in one or two short lines. The same short, discardable reply is asked for an accidental paste (an output the chat already answered, or one with no new information and no words from you): it says so and reminds what is pending.
- At a terminal the harness waits for a key after a run: C or Enter copies the whole output to the clipboard (the Windows clipboard, with PowerShell as a fallback; `pbcopy`, `wl-copy`, `xclip` or `xsel` elsewhere); X skips it (other keys are ignored; after a replay, or on Windows while the terminal is still in front, it copies at once without asking; `LLM_HARNESS_COPY=ask` always asks), and `LLM_HARNESS_NO_COPY=1` turns the prompt off. The handshake output and the output of your own commands (`--trust`, `--agent-allow`) are copied the same way, and what you type at a question (the review's `choose:`, a y/n) is copied right after it. Every question the harness asks at your terminal (attach, inspect, peer, agent allow, take over, borrow, reclaim, stewardship, undo) first says what the feature is and what your answer changes. The chat URL question explains that the URL is only text kept on this machine so you can find the page again (a chat a host app runs, such as Claude Code or OpenCode, has no web page and is never asked), and you can skip it with `n`. A script refused because its `@WORKSPACE` line is missing prints the refusal and one pointer line, not every standing rule. An identical script pasted again while the first copy is still running (in another window or terminal) is halted with `DUPLICATE PASTE: STILL RUNNING` instead of running twice; once the first run has finished, the same paste replays its output.

### Commits, branches and worktrees

- **Commits** happen only through git directives, after you confirm the change works. The harness aborts during a merge or rebase, pushes only through `@GIT_PUSH` (never forced), and refuses `@RUN git commit` and similar commands. Commit messages must have the form `type(scope): subject` with a conventional type.
- **Policy:** an optional `.llm_harness/git.json` (`{"version": 1, "protected": ["main", "dev"], "branches": "<regex>", "header_max": 100, "require_check": "run_all.py"}`) refuses commits on protected branches and over-long headers, warns about branch names, and with `require_check` refuses a commit until a passing `@RUN` whose command matches it (`true`: any command) ran on the files exactly as they are now (a fingerprint of the working tree; edits to the `check_exempt` globs, Markdown and docs/ by default, do not count, and a commit of only those needs no check); it is a harness safety rule, while GitHub branch protection and commitlint, where installed, remain the real enforcement.
- **Worktrees:** a git worktree (a second checkout of the same repository, usually on another branch) runs in git mode, shares script numbering with the main checkout, and keeps its own sessions, scopes and undo journal, so chats working on different branches in different worktrees never touch each other's files.
- **Branches and tags:** `@GIT_BRANCH`, `@GIT_WORKTREE add / list / remove` and `@GIT_TAG` all pass one safety check (no local changes, no unfinished git operation, and for branch switches no other active chat in the checkout) plus the project's `git.json` policy (branch-name pattern; `tags_from` and `tag_changelog` for release tags).
- **Merging** stays yours; `@GIT_PUSH` publishes the current branch (never forced, never a protected branch) and a tag only when you say so, because pushing a release tag may start a deployment.
- **Numbering:** script numbers only go up: an old or reused number is refused, apart from the replay and re-run cases above. A second chat can work alongside with `@SIDE` scripts, which skip the numbering and may only read, search and run commands.
- **Repeatable scripts:** a script marked `@REPEATABLE` runs on every paste, even an identical one, so you can rerun a test or tweak its values by hand; it may only read, search and run commands.
- **Undoing a stretch:** to undo a stretch of a chat's work, paste the first script you regret into the terminal again: the harness asks whether to replay it, undo it together with everything that chat did after it (committed work is kept), or execute it again.
- **Chat addresses:** the first time a chat's session runs at a terminal, the harness asks for that chat's address (paste it from the browser's address bar; it cannot be skipped, and an empty or wrong answer asks again); the session list and every refusal involving that session then show it, so you can open the other chat. When a new chat inherits a session or the address on file is wrong, the chat sends bare `@CHAT_LINK` so the terminal asks you directly (or pass `@CHAT_LINK <address>` / run `--link <session> <address>`).
- **Waiting and deadlock:** work a chat could not do because another chat held the files stays listed under WAITING ON in its footer until it is free (then `[UNBLOCKED]` says so until that chat's next numbered script; if two or more chats wait on each other in a circle, every footer in it says `DEADLOCK` and names who waits on whom), and that chat cannot end its session without finishing it or giving it up with `@SESSION_END drop`.
- **Scopes:** a chat changes only files inside its own write scope (a claim in the same script counts, and so does a user grant); anything else is refused.

## Project memory and machine state

- `.llm_harness/goal.md` and `.llm_harness/notes.md` are project memory: they travel with the project, and in a git project the harness commits them for you (see the Safety model). Notes are yours: the AI writes, edits or removes a standing-fact note only when you ask, and may suggest one in its reply otherwise. The exception is its own to-do list: for work that spans several scripts or chats it keeps one short `Todo:` note pinned to its own session and marked as its own (`@NOTE_ADD own`), so footers never present it as yours (it tells you when it creates it, updates it as steps finish and removes it when done), so the plan survives a lost paste or a new chat; `@TAKEOVER` moves a chat's pinned notes to the chat that continues its work. A note can be pinned to particular chats with `@NOTE_ADD pin <session or pattern> | <text>` (for example `pin migration-* | ...`; the pattern is matched whenever a footer is printed, so `pin *` reaches every chat that has a session, including chats that appear later, and a plain `@NOTE_ADD` also reaches runs without a session): only those chats get it printed in their footers, while any chat can still read it with `@NOTE_LIST`. `@NOTE_LIST <words>` finds notes by category (a leading `Bug:`, `Decision:`, `Env:` ...) or by content. `.llm_harness/verdicts.json` keeps the AIs' recorded conclusions about folders, files and definitions (`@VERDICT`), so they travel too; a later change in a verdict's area marks it stale. For a sweep that needs a verdict on every area, you can start a `@CAMPAIGN` with its own verdict words: its rule and progress show in every footer while it runs, Tree probes mark finished nodes, and `@CAMPAIGN_END` removes its verdicts.
- Script numbering, the undo journal, saved run outputs and the graph stamp are machine-local: in `.git/llm_harness/` for git projects, in `.llm_harness/` otherwise, and ignored by git.
- The copy line estimates how many tokens each paste, each chat and the whole project have sent (an estimate of harness output only, at about four characters per token). The counts are kept per GitHub account and machine in `.llm_harness/tokens.json`, which is committed together with other memory changes and when a session ends.
- `docs/trees/tree_master.txt` is the curated architecture tree. It is read level by level, updated in the same script as the code it describes, and `| Check` reports nodes that no longer match the code, lists files in documented folders that have no node (UNDOCUMENTED), and compares a hash of each file or `# Stage` node's own code with the last confirmed one (CHANGED means review needed, not that the description is wrong; UNCONFIRMED means never reviewed). `| Check | Confirm all` or `| Confirm <part of a node>` records a review, and a node whose description was edited since it was confirmed counts as reviewed. The hashes live in `.llm_harness/tree_hashes.json`, which git tracks and merges by itself.

## Languages

Edits work byte for byte in any language. Comment markers (for the `Comment` convention) and the first-line header are built in for Python, Go, JS, TS, Vue, C#, Java, Kotlin, Swift, Rust, C, C++ and several more (`@HELP LANGUAGES` lists every one), and `@SCOPE` can own a single class or method in the brace languages. Only Python and Go get an automatic syntax check. For any other file type you can give your own check command with `harness.py --workspace <folder> --check <.ext> <command>`: it is kept on your machine for that project only (never inside the project, so a cloned repository cannot make the harness run its commands), runs after a script changes a file of that type, and only reports PASS or CHECK FAILED, never rolling anything back.

## Knowledge library

`knowledge/<technology>.txt` holds pitfalls that AIs keep falling into, one entry each: the symptom, the wrong default, the fix, and how and when it was verified. An AI searches it with `@KB <technology or symptom words>` (the same as `@HELP KB ...`); `@KB` alone lists the technologies. Only the technologies your project seems to use are searched (judged from its manifests, file types and imports, and shown as `[used here: ...]` with the reason), unless the words name another one or include `all`, so unrelated entries never reach the AI. The footer names the technologies on file for the project when a chat starts and whenever they change. Setup installs the folder next to `harness.py`. An entry has tags (with one confidence tag: high-, medium- or low-confidence), symptom, trap, fix, observed (who saw it, where and when), variables (what is still unconfirmed) and verified, and `@KB` prints all of them.

## Planning and the backlog

- `@PLAYBOOK` prints a short procedure on demand: `plan-first` for one feature with a few decisions to agree on, `plan-project` for a new project or a big redesign (it ends in a living `docs/plan.md`, a decision record, and Todo notes for the first milestone only), and `review`, the check before anything is called complete. The playbooks install next to `harness.py`; `docs/plan.md` and the backlog belong to your project. The AI is told to propose a playbook only when a request would force several consequential decisions, never for small work, and to treat your "we could" ideas as proposals, not decisions.
- Project stewardship is off until you switch it on for a project with `@STEWARD on` (the AI sends it and your terminal asks one question: Enter agrees, and with no terminal nothing changes) or the terminal command `harness.py --workspace <folder> --steward on` (kept on your machine for that project only; `off` switches it off, no argument says which; a script cannot run it); `@PLAYBOOK review` works by hand either way. While it is on, anything the AI defers, skips, leaves unverified or notices on the way goes into `docs/backlog.md` in the same script, grouped as unverified, question, gap, friction, deferred or idea, so nothing lives only in a chat. The review reads it before work is called complete and at the end of a milestone or session, and proposes improvements only from evidence, labelling the rest speculative.

## Optional: the code graph (CBM)

Install codebase-memory-mcp (github.com/DeusData/codebase-memory-mcp) to enable `callers / callees / impact`, the graph half of `| Unused`, and coverage warnings. The harness calls CBM's command-line mode, so no MCP connection is needed. It keeps CBM on its default per-user cache, re-indexes automatically when source files change, and warns when CBM parsed files only partly. Known limits: the graph misses Python method calls made through an object (the text checks compensate), and on some Windows setups CBM refuses a cache folder inside the project tree. Treat every graph answer as static evidence to confirm in source.

## Rules (L1)

`workflow_commands.txt` holds every rule exactly once. Its `L1 Rule` lines are printed in the footer; rules tagged `(git)` print only for git projects, `(campaign)` rules only while a campaign runs, `(steward)` only where you switched stewardship on, and `(chat)` / `(agent)` only in that flow. A rule with an `L1 Brief` line prints as that brief and expands to its full text when its condition holds (`failed`, `ledger`, `sessions`, `dirty`), and `@HELP L1-<name>` prints any rule in full. **Compaction-aware L1** is ON by default (opt out per project with `--compact off`): full L1 prints an ephemeral footer-only anchor (`<num>-<6hex>`, never echoed by the AI and marked to be omitted from summaries) and clean turns omit all unchanged rules while keeping `[L1-Compact]` and `[L1-Syntax]` visible, with a scheduled safety reminder every 40 clean turns; on compaction (`@L1_REFRESH [<how> | <certainty>]` or `--compacted [<session>] [<reason>]`), full L1 restores with an explicit reason banner and rotates the anchor. Known host compaction patterns and confidence levels live in `knowledge/compactor.txt` (`@KB compactor`), updated only on your explicit directive. A rule that changed since a chat last saw it is marked `[CHANGED]` once, a newly applying one `[NEW]`; a project without git says `NO GIT HERE`; and the command list shows only the commands that chat has not used yet. Edit a rule there and the next run everywhere uses the new wording.

## Repository layout

- `harness.py`: the harness.
- `workflow_commands.txt`: the workflow and rules the AI follows.
- `knowledge/`: the shared library of pitfalls and patterns (including `compactor.txt`), one file per topic, searched with `@KB`.
- `playbooks/`: the planning, review and newcomer-introduction procedures printed by `@PLAYBOOK`.
- `run.cmd`, `run.sh`: the launcher. It installs the harness, keeps it up to date with the folder it came from (not while a chat is trusted there or its trusted work waits for review) and opens the menu; `--install-only` stops before the menu. The install copies it into `.llm_harness`, and that copy does the same.
- `adapters/claude-code/`: the auto-shell hooks, their installer (run by setup) and a guide for Claude Code.
- `adapters/opencode/`: the agent-mode V2 plugin, config sample and setup guide for OpenCode (not yet tried).
- `docs/trees/tree_master.txt`: this project's architecture tree.
- `docs/backlog.md`: what is known to be missing, deferred, unverified or worth doing.
- `.llm_harness/goal.md`, `.llm_harness/notes.md`: this project's memory.
- `tests/`: the test suites; `python tests/run_all.py` runs them all.
- `.github/workflows/tests.yml`: runs the suites on Windows and Linux for every push and pull request, where GitHub Actions is enabled.
- `CHANGELOG.md`: what changed in each release.

## Developing the harness

Work on this repository through the harness itself, with this folder as the workspace, then copy `harness.py`, `workflow_commands.txt` and the `knowledge` and `playbooks` folders into `~/.llm_harness` (or rerun setup). Keep the tree in sync in the same script as each change. After changing the harness, run `python tests/run_all.py` through `@RUN`: it runs every suite in tests/, prints PASS or FAIL per check and one summary, and tests the installed copy (give it the path of a `harness.py` to test that file instead; words after it run only the suites whose file name contains one of them, for example `python tests/run_all.py harness.py wait msg`: run only the suites that cover your change, and the whole run once before a push). The workflow in `.github/workflows/tests.yml` runs it on Windows and Linux for every push and pull request wherever GitHub Actions is enabled.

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

Execution and judgment are different jobs: significant architecture or business changes deserve an independent review by a second chat before they land.
