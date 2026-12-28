# Launchers without Python

Survey for PM-425 (msg-redirect, 2026-12-24). Goal: archive harness.py once nothing needs it (N035: it is frozen; the Rust program is the default whenever it is installed). Survey only: nothing here is changed yet. Line numbers are those at commit 15b3c5b.

## 1. Where harness.py (or Python) is still needed

### 1a. run.cmd (27 mentions) and run.sh (27, the same flow)

| run.cmd line | What it is for | What Rust already does | What breaks without harness.py |
|---|---|---|---|
| 12-24 | Finds bin\llm_harness.exe and hands over (--menu or the arguments) | Everything after this point | Nothing: this path needs no Python |
| 25-31 | Stops when Python is missing or is the Store stub | Not needed by the Rust path | An install from a machine without Python stops here, even with a built exe |
| 35-36 | Copy in the install folder hands over with `python harness.py --launch` | `--launch` (r4b/install.rs launch_cli) | Launch from the install folder with no exe |
| 40 | install_refusal: no install while a chat is trusted or its work waits for review | `--install-step refusal <src>` | The trust guard on install |
| 83-86 | `--update-guard` before the pull | `--update-guard` (r4/guard.rs update_guard_cli) | Leftover-branch switch back to main |
| 113 | Merges tokens.json across a pull | `--install-step merge-tokens <base> <ours> <theirs>` | Token counts lost on pull |
| 137, 149 | Checks the shipped files exist | install_shipped (r4b/install.rs) knows the list | Nothing once the list drops harness.py |
| 156-157, 304, 346-351 | Reads VERSION from harness.py / harness_core.py (`:getver`, via python -c) | No equivalent step; the engine knows its own version and commit (`same-source`) | Before/after version line of the installer |
| 160 | install_changes: is anything new to install | `--install-step changes <src> <target>` | The up-to-date shortcut |
| 164, 224 | setup_extras (Docker and the like) | `--install-step setup-extras` | Extras setup |
| 168 | Timestamp via python | none needed (cmd %date%/%time% or the engine) | Backup folder name |
| 187-192, 210, 229, 242-246, 321 | Copies harness.py (or harness_launcher.py as harness.py plus harness.py as harness_core.py), backs it up and restores it | Rust already runs with no harness.py: delegate.rs rust_program L232 ("an install without harness.py ... has only the Rust program"), consts.rs installed_beside L55 | Nothing, once the steps below are done |
| 222 | ensure_git warning | `--install-step ensure-git` | The warning |
| 267, 272, 277 | Installs the host hooks with install_hooks.py, install_codex_hooks.py, install_antigravity_hooks.py | `--install-hooks [--workspace] [--bin]` (harness-cli main.rs L360, harness_desk::hooks::install_host_hooks); default agent antigravity; Claude Code and Codex coverage NOT verified in this survey | Hook install for Claude Code and Codex |
| 338-341 | Opens the menu: the exe, else `python harness.py --menu` | `--menu` | Menu on an install with no exe (the fallback only) |
| 371-379 | Is the installed engine stale: file times via python -c, then `--install-step same-source` | `same-source` | Only the file-time part needs Python |

run.sh lines 5, 27-36, 66, 112-132, 153-195, 305-349 are the same steps (sh syntax, `$PY`).

### 1b. Host hooks (adapters/)

- Claude Code: settings name `cmd /d /q /c auto_shell_hook.cmd <mode>` (install_hooks.py L38). The cmd front walks up to find a project without Python, then runs auto_shell_hook.ps1, which runs a PYTHON hook per mode (ps1 L78-79): new_turn_hook.py, compact_hook.py, turn_end_hook.py, pretooluse_hook.py (with host_payload.py, harness_project.py, python_check.py). Those call `python <install>\harness.py --workspace <root> --new-turn` and the like (new_turn_hook.py L22, L33), and harness.py there is the launcher that starts the Rust engine.
  - Rust has `--new-turn`, `--turn-end`, `--compacted` (r4b/mainrun.rs L164-167) and `--hook-turn <agent>` / `--hook-pretool <agent>` that read the host's JSON on stdin (harness-cli main.rs L521, L587). Whether these produce Claude Code's exact JSON answers (additionalContext, deny reasons, the PowerShell pipe check) is not verified here; the Python hooks are the tested path.
  - auto_shell_hook.cmd L10 and ps1 L18 tell the install folder from a project memory folder by `.llm_harness\harness.py`. Without harness.py the next check (DIR equals USERPROFILE) still catches the usual case; a test is needed for an install folder elsewhere (LLM_HARNESS_HOME).
- OpenCode: adapters/opencode/terminal-only/index.ts L10 anchors on `~/.llm_harness/harness.py`, L80 uses harness.py to tell the install folder from a memory folder, and L112 already allows the Rust program with --engine as the call.
- Codex and Antigravity: only their Python installers (install_codex_hooks.py, install_antigravity_hooks.py).
- The allowed harness call: harness-desk hooks.rs L148-154 and pretooluse_hook.py L48 accept two forms, `<exe> --engine` and `python <path>\harness.py`. The second can go once nothing hands it out; delegate.rs harness_runner already names the exe when it is installed.

### 1c. Install code in Rust (r4b/install.rs, 15 mentions)

- install_shipped L101-106 still ships harness.py (or harness_launcher.py + harness_core.py); is_harness_folder L23 already accepts a folder without harness.py (rules + rust/Cargo.toml).
- installed_command L27-38 falls back to `python harness.py` when no exe; launch_cli L673 compares SELF_PATH with `<target>\harness.py` to decide whether it is the installed harness.
- tools/engine_install.cmd copies harness_launcher.py over the installed harness.py and switches with `python harness.py --engine` (L19-25): a developer tool, replaced by installing the exe.

### 1d. Tests that read harness.py

- Parity tests in the Rust crates run `python3 -c` against harness.py, all inside `#[cfg(test)]` (common.rs, r1/ci.rs, fileops.rs, footer_more.rs, git.rs, git_accounts.rs, git_ops.rs, graph.rs, payload.rs, refs.rs, run.rs, scope.rs, search.rs, tree.rs, tree_check.rs).
- tools/rust_suite.sh sets `LLM_RUST_REF=$ROOT/harness.py` and tools/rust_harness_shim.py names it 9 times; tests/harness_source.py loads it.
- Archiving moves the file, so these need a fixed path to the archived copy (for example archive/harness.py), or they are dropped once the Rust behaviour is the reference.

## 2. What harness.py can do that the Rust program cannot yet (from the code)

1. Install the Claude Code, Codex and Antigravity hooks the tested way: the installers are Python, and Rust's `--install-hooks` defaults to antigravity (main.rs L362); its other agents are not verified.
2. Run the Claude Code hooks themselves: the four hook scripts are Python; Rust has entry points (`--hook-turn`, `--hook-pretool`, `--new-turn`, `--turn-end`, `--compacted`) but the hook chain does not call them.
3. Read an install's version for the installer's before/after line (run.cmd `:getver` reads the VERSION line of a .py file).
4. Decide staleness by file times across the source tree (run.cmd L375).
5. Syntax colouring with Pygments (the one deferred verdict: harness.py#pyg_color; Rust takes the no-Pygments path).
6. Start without a built exe: a fresh clone with Python and no Rust toolchain runs harness.py; without it, a user needs a prebuilt rust/dist exe (run.cmd L14 already looks there).

The port campaign marks 362 areas ported, 801 partial, 1 deferred; the partial notes read "translated, untested" for nearly all of them, so they are gaps in tests, not in features. No `todo!` or `unimplemented!` is left in the crates; r2/stubs.rs L91 and r4/stubs.rs L103 still carry "pending" comments over code that is already re-exported.

## 3. Order of small steps, each leaving a working install

W = can only be tested on the owner's Windows machine.

1. Rust: add `--install-step version <file|install>` and `--install-step stale <src> <bin...>` (the file-time check). Unit tests. Nothing calls them yet.
2. run.cmd and run.sh: call the engine for refusal, update-guard, merge-tokens, changes, setup-extras, ensure-git, version and stale when an exe is found (bin, the install's bin, or rust/dist), and keep the python -c calls only as the fallback. Move the Python check (run.cmd L25-31) below that choice so a machine with an exe needs no Python. W (run.cmd); run.sh in the sandbox.
3. Hooks: verify and finish `--hook-turn` / `--hook-pretool` (and a compact entry) for claude-code against the Python hooks' answers on recorded JSON samples; then auto_shell_hook.ps1 runs `<install>\bin\llm_harness.exe --hook-... claude-code` when the exe is there, the Python hook otherwise. W (cmd/ps1 chain, the desk), plus unit tests on the samples.
4. Hook installers: `--install-hooks --agent claude-code|codex|antigravity` writes the same settings as the three Python installers (tests compare the written JSON); run.cmd/run.sh call it when the exe is there. W for Claude Code and Antigravity paths.
5. OpenCode plugin: anchor on `~/.llm_harness/bin/llm_harness(.exe)` and on workflow_commands.txt to tell the install folder, not harness.py. W for the Windows path.
6. Stop shipping harness.py: install_shipped drops harness.py, harness_launcher.py and harness_core.py when the source has a built exe; run.cmd/run.sh copy and back up only what is shipped; a leftover harness.py in the install folder is moved to the backup. The menu fallback `python harness.py --menu` goes. Rust already runs without harness.py (delegate.rs L232, consts.rs L55). W.
7. Hook checks: remove the `python ...harness.py` form from the allowed call (hooks.rs L148-154, pretooluse_hook.py L48) once no live chat is handed it; cmd/ps1/index.ts stop using `harness.py` to recognise the install folder. W.
8. Tests: move harness.py to archive/harness.py; LLM_RUST_REF, rust_harness_shim.py, harness_source.py and the parity tests read it there (or the parity tests are retired one by one).
9. Retire tools/engine_install.cmd, harness_launcher.py and the Python hook scripts once steps 3-7 have run on the owner's machine for a while.

Open question for the owner: a fresh clone on a machine without a Rust toolchain needs a prebuilt exe in rust/dist (or a release download); until one is published, step 6 is only safe where an exe was built.
