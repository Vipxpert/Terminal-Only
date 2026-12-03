# Backlog

What is known to be missing, deferred, unverified or worth doing, so that nothing lives only in a chat. The AI adds a line in the same script that leaves something undone; whoever finishes an item removes it in the commit that finishes it. The owner reorders, rewrites or deletes lines at will. Kinds: unverified (built but never proven where it matters), question (waiting on someone), gap (a known shortcoming), friction (the same manual step, workaround or reminder more than once), deferred (decided to do later), idea (speculative: no evidence yet).

## Unverified
- Making a project note machine-wide (@NOTE_PIN N### machine) asks at the terminal, which subprocess tests cannot answer; the move from notes.md to ~/.llm_harness/machine_notes.md is untested. Try it once with N015. (2026-12-03)
- Agent mode in Claude Code itself: the settings sample (adapters/claude-code/settings.local.json.example) and the bypass trial in adapters/claude-code/README.md have not run in Claude Code yet; only the hook and the harness side are tested. Setup does not install new_turn_hook.py yet (copied by hand). (2026-11-24)
- setup.cmd's failed-pull message (PULL_FAILED) has not run on a checkout whose pull really fails; only :getver is tested. Try it on the next diverged checkout. (2026-11-23)
- The gh provider for @GIT_ACCOUNT (JSON list, switch, setup-git hint) has been tested only against a fake gh, built from ChatGPT's reading of GitHub's docs; try it once with the real gh on a machine with two accounts. SSH-key selection per account stays unsupported by design. (2026-11-23)
- The setup.cmd version lines (the :getver subroutine, a PowerShell call inside a batch file) have not run on Windows; setup.sh's are tested. Run setup.cmd once and read the "Harness version" and "Installed version now" lines. (2026-11-22)
- The intro playbook and its [L1-Notes] trigger have not met a real newcomer; check that a chat told "I'm new to this tool" opens @PLAYBOOK intro and stays short. (2026-11-22)
- An own note ([own: <session>]) through the two-machine notes.md merge: the merge's own parser was not read, so the mark is inferred to survive as part of the note's text; memory_merge_test runs at the next full run, and a merge case with an own note would prove it. (2026-11-22)
- The framing step ([L1-Notes] clause, and "Frame first" in plan-first and plan-project) has not been seen in a real chat. Owner's case to recheck it against: a request to code Geometry Dash into a codebase whose broader aim was a platform that installs apps; the AI should ask about the platform before planning the game. Watch for the opposite failure too: challenging small, clear requests. (2026-11-22)
- The new [L1-Notes] exception (the AI writes its own notes, but only for what has no better home) has not been seen followed in a real chat; check the notes after the next multi-step task (they should be pinned, short, about work state, user decisions or cross-chat intent, never a code fact or a workaround for a stale tree, and removed when done) and shorten [L1-Notes] if it is ignored or overused. (2026-11-22)
- The @TAKEOVER question has not been seen at a real terminal (the test replaced the console with a fake one, as the @STEWARD test did before the owner pressed Enter); try it once when a second chat exists. (2026-11-22)
- The accidental-paste wording ("one or two short lines, no manifest, remind what is pending") has not been seen working in a real chat: the owner reported that the old sample reply ("beep boop") was not followed. The harness cannot see a paste into the chat, so only the wording can help; check on the next accidental paste, and shorten [L1-Harness], the longest rule, if it still fails. Seen once (2026-11-22): the rule counted "[REPLAY] in it" as already answered, though a replay can be the first sight of an output that never reached the chat; that clause is reworded. (2026-11-22)

- A session that ends (@SESSION_END) or is released while messages for it are unread may lose them silently, because a message can only be sent to a session still in the registry; not tested. (2026-11-22)

- setup.cmd copying knowledge/ and playbooks/ has never run on Windows; they were copied by hand. Run setup.cmd once and look in ~/.llm_harness. (2026-11-22)
- The planning trigger and the three playbooks have never met a real request; the first big task is the trial. (2026-11-22)
- The Unity sql false positive fix (a .csproj counts only PackageReference lines) is proven only on a Unity-like sample; run @KB in Big&Small to confirm. (2026-11-22)
- macOS has never been tested, and CI on GitHub is off (Actions disabled until billing is sorted). (2026-11-22)

## Questions

- ChatGPT shortlist, still open: fencing epochs for ownership transfer (low value so far: all session state goes through one lock and handovers are explicit; revisit if a race is ever seen); risk-based review (vague, kept). Built: the stale-read warning, the README adapter table, the per-script checks in @HISTORY and the IDLE mark on sessions with no script for 3 days. Removed as already covered: cross-machine coordination, continuation capsules, investigation campaigns, atomic messages, event history. Not wanted: a mandatory task lifecycle, a supervisor hierarchy, a background daemon, automatic scope release on timeout. (2026-12-02)

- Gemini (another project, script ids not visible here) reported a message that never appeared in the recipient's footers. Ask it for the sender's [SENT] line and the recipient's exact @SESSION name; the loss paths found so far are listed under Gaps. (2026-11-22)

- MongoDB entries for the knowledge library: what Motor's AsyncIOMotorGridFSBucket.find() yields, and the documented fix for $$ROOT memory use inside $group. Ask ChatGPT. (2026-11-22)
- The halagames knowledge file says a synchronous def /health route keeps answering while the ASGI event loop is frozen; that looks wrong, since the loop still receives the request. Owner to confirm what was observed. (2026-11-22)

## Gaps
- README: several Safety-model bullets pack six to eight mechanics into one paragraph (upstream fetching with accounts, the paste loop with clipboard and loop detection); split them under short sub-headings. Raised by Gemini, confirmed by reading. (2026-11-23)

- The other "once only" marks may share the weakness (code unread; the README says once): [CHANGED] and [NEW] on rules, the knowledge hint, the git greeting, the first look at other sessions' scopes and [WAKE]. (2026-11-22)

- A pitfall proven in another project has no path into the shared knowledge library: the AI there cannot write to the harness repository. Needs a proposal file or a ready-to-paste entry. (2026-11-22)
- halagames-tools' own docs/knowledge.txt still holds the contradictory Split-Brain and headless-API entries that the shared library merged into one. (2026-11-22)
- [L1-Notes] is printed in full on every footer and keeps growing; give it a short form once the planning and backlog clauses have proven themselves. (2026-11-22)

## Friction
- The owner had to remember and type --steward on, and said so: the AI is the harness's main user. A user-only command should be a directive the AI sends, with the terminal asking the owner one key (as @CHAT_LINK does), never a command to type; @STEWARD is done; --check, --grant, --merge and the others remain where it fits. (2026-11-22)
- A script that installs a new harness.py and then probes with it runs the probes with the old code, because the harness running the script was loaded before the install; only subprocess tests see the new code. Hit twice: @HELP LANGUAGES right after its install, and the tree drift check right after the anchor fix. The probe has to go in the next script, or the harness could say so when a script installs it. (2026-11-22)
- Checks in a second project need a second pasted script: the Unity @KB check was skipped three times in one session. A read-only probe of another workspace from the same script would remove the second paste. (2026-11-22)

## Deferred
- Adapter regression checklist (from ChatGPT): a repeatable trial per host and version covering each native tool, direct Edit/NotebookEdit, shell bypasses, chained commands, subagents and a failed briefing; needs the real Claude Code and OpenCode, so it is a manual run on the owner's machines. (2026-12-03)
- Cross-project dependencies (from ChatGPT): projects declaring what they produce (an API contract) and what they depend on, so a change names the projects to review; builds on @ATTACH, @PEER and @VERDICT, needs @PLAYBOOK plan-first before any code. (2026-12-03)
- Idea (from ChatGPT, vague): campaign disagreement consolidation and decision provenance tracking. (2026-12-03)
- tests/agent_restrict_test.py now uses python or python3, whichever exists, and its shell run falls back to python3; confirm 6/6 on the work desktop, where @RUN uses WSL bash, without the python link. (2026-12-02)
- N015 remaining: @HELP cards for @INSPECT and @AGENT_ALLOW; the confirmed path of @PEER, @ATTACH and @INSPECT is untested because tests have no terminal. (2026-11-30)
- Edits in a normal attached folder can be undone with '@UNDO <n> | name::' (built) (the journal is kept under ~/.llm_harness/inspect/<name>-<id>/history with the pre-edit snapshots); still open: @DELETE_FILE, @RENAME and @TEXT_REPLACE there, and attached_context duplicates the state redirect of attached_read (merge them once both are tested). (2026-11-30)
- @ATTACH reads are built (name:: on @GREP, @FIND, @LIST_DIR, @LIST_RECURSIVE and @PROBE; @XREF is not covered); still to build: edits across folders checked against each folder's own mode and scope, an @HELP card for @ATTACH, and an in-script way to confirm a mode change. (2026-11-30)
- Two machines on one repo should be guarded by the harness, not by a note: UPSTREAM (behind), UNPUSHED (ahead over a day) and setup's marker check exist; built: the INSTALL STALE footer line when the installed harness.py differs from the checkout's (harness project only), (edits to files GitHub has changed are now refused until pulled). Plain to-do: the laptop needs a pull and setup, and tests/setup_sh_markers_test.py has to run there (the desktop has no sh). (2026-11-30)
- setup.sh's conflict-marker check (grep at the start of a line) and tests/setup_sh_markers_test.py have not run: the work desktop has no sh, so the test skipped; run it on the laptop. (2026-11-30)
- The marker check in @GIT_PULL --continue and @GIT_MERGE --continue now matches only markers at the start of a line (it used to flag any file containing the marker text, including harness.py itself); add a test with a marker inside a string. Setup should also refuse to install a harness.py or rules file that has real markers or an unfinished merge. (2026-11-30)
- Inspect mode (first slice built): --inspect is not yet in the user-only list that @RUN refuses in chat mode, so an AI could run --inspect off from another workspace; the code-graph cache is not redirected outside the project; project git hooks or config may still write, so the guarantee covers what the harness does. (2026-11-29)
- A MODE: chat line in the chat flow's handshake waits for the desktop's P-323 merge, which adds its states line at the same place in the handshake. The hook-without-shell mismatch warning is dropped: inside Claude Code the harness now switches to auto-shell by itself. Code comments still say agent mode; the AGENT TURN marker stays because the hooks read it. (2026-11-24)
- OpenCode adapter (adapters/opencode, V2 plugin for 2.4.1) has project detection, the tool guard and a global install from setup, but none of it has run in OpenCode: run the trial in its README (main agent, subagent, Code Mode, Batch, ordinary project); to confirm there: where the session's subpath sits, that @opencode/plugin resolves from the global plugin folder, and that the here-string pipeline matches the exact-command check. (2026-11-24)

- Desktop: run setup.cmd (many commits behind), send @STEWARD on for this repository (one question at its terminal), end its old harness-dev session, decide what to do with its local-only v3.10.0 tag. (2026-11-22)
- halagames-tools: pin the HalaGames account with @GIT_ACCOUNT; add !.llm_harness/git.json to .gitignore with the git.json branch policy; add the .gitattributes merge lines. (2026-11-22)
- Laptop: point origin at the Terminal-Only repository on GitHub instead of the old llm_harness name. (2026-11-22)
- Unity project Big&Small: no goal pinned, and the checkout is 9 commits behind its remote. (2026-11-22)

## Ideas
- Milestones cannot be cleared by the owner and only the last three show for a week; if the footer line gets noisy, add a way to acknowledge them. @MILESTONE has no card line on purpose (the card is printed to everyone). (2026-11-23)
- The AUTO status line and @ASK_USER are built but off and hidden: switch on with harness.py --workspace <folder> --auto on (off to hide again). Not built: a desktop notification on PAUSE (could ride the same switch) and any runner. A runner for the chat websites (Playwright) is declined: the services generally forbid bots on consumer accounts; use a provider API, or an agent product, if a loop is ever wanted. @HELP COMMANDS may still list @ASK_USER. (2026-11-23)
- Gemini's RunContext idea: group the module-level run state (CURRENT_SESSION, CURRENT_SCRIPT and the like) in one object; declined for now, since no failure comes from it. (2026-11-23)


- A manual step the user must do BEFORE the script (an authentication, say) belongs in the first line of Talk, never only in the checklist after the script: reported by Gemini, where it was run in the wrong order. One short clause in [L1-Harness]. (2026-11-22)
- Speculative: the harness could count its own repeated refusals, mismatches and failed commands from saved runs and hand them to the review, so friction is measured rather than remembered. (2026-11-22)
- When an @RUN command fails, search the knowledge library with its error text and print the matching entries automatically. (2026-11-22)
- Parked earlier: campaign progress counts, a [MALFORMED] hint, --grant with several paths, a [GONE] notice, ready-to-paste user commands in refusals, a switch for automatic delegation, relaxed claims for a solo session, shared claims through a git ref, a warning when a stored account disappears. (2026-11-22)
