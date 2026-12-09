# /llm_harness/docs/plan-isolation.md
# Plan: users and contributors of the harness each keep their own space

## Outcome
Someone who only uses the harness (installs it from a clone of Terminal-Only and runs it on their own projects) never has their pull or update blocked or overwritten by what the owner and contributors keep in the repository, and nothing they add (knowledge, notes, skills, installs) rides into that repository. The owner and contributors keep today's behaviour in their own clones. When a pull would collide with a local change to a shared file, the person is asked whether to set their change aside (backup branch) and take the update, never told to run git reset --hard.

## The failure this starts from
1. A user clones Terminal-Only and runs run.cmd; the clone is the harness folder their install comes from.
2. Any harness run with that clone as the workspace writes project memory (.llm_harness/notes.md, goal.md, verdicts.json, tree_hashes.json, tokens.json) and the harness commits it onto main ([MEMORY COMMITTED]).
3. The next update (run.cmd, run.sh, or the menu's u) runs git pull --ff-only, which fails on the diverged branch; setup then installs the old files and suggests git reset --hard origin/main, which throws the user's work away.
4. The same clone also shows the owner's notes and goal to the user's chats, labelled "the user's".

## Decisions
1. Role of a clone: contributor or user, decided per clone on this machine and stored outside the repository (the harness home), so no tracked file ever ships a role. An existing clone that already has memory commits by this machine, or whose origin owner is this machine's pinned GitHub account, is a contributor; a fresh clone of someone else's repository is a user. OPEN: whether that detection is the default, or the person is asked once at the first run (default proposed: detection, with --role contributor|user to change it).
2. User mode in the harness folder: project memory is read from and written to an untracked per-machine folder (the harness home, keyed by the clone), never committed; the tracked owner memory in the clone is not shown as the user's notes or goal.
3. Update path (run.cmd, run.sh, update_install): before the pull, list local commits and changes to shipped paths (harness.py, the launchers, knowledge/, playbooks/, adapters/, tracked .llm_harness files). Contributors: unchanged (pull --ff-only, and a failed pull says why). Users: asked at the terminal to set them aside; yes moves them to a backup branch harness-local-<date> and resets to the upstream, then pulls; no skips the update and says so. Knowledge entries found among the changes are copied to the knowledge inbox first, so they stay searchable. The bare reset --hard hint goes.
4. Knowledge and skills of a user live in the harness home only (kb_inbox today; the skills layer of plan-library.md milestone 2 later); the install never deletes them (install_changes and the launchers' mirror of knowledge/ and playbooks/ are checked for that).
5. Nothing broader: other projects' own .llm_harness memory is untouched; this is only about the harness's own repository and its install.

## Milestones
1. A test that reproduces the failure (a clone of a bare origin, a memory commit, an update) and the role store with detection; user-mode clones stop committing memory and keep it in the home.
2. The update path in update_install, run.cmd and run.sh: the list, the question, the backup branch, the inbox copy; the reset --hard hint replaced.
3. The owner's tracked memory hidden from user-mode chats; README section for users and contributors.

## Progress
- Plan written (2026-12-09); decision 1: detection is the default, with --role to change it (the owner's "Ok", 2026-12-09).
- Milestone 1 done: roles (clone_role, --role), a user's clone keeps its memory in the harness home and commits none of it, and its chats see none of the owner's goal and notes (so milestone 3's hiding is done too); tests/clone_role_test.py.
- Milestone 2 done: harness.py --update-guard, called by run.cmd and run.sh before the pull (update_install and the menu's u go through them), asks a user's clone to set its own commits and edits aside on a harness-local-<date> branch, copies knowledge files to the inbox, and skips the update on a no; the reset --hard hints are gone; tests/update_guard_test.py. README section "Your copy of the harness: user or contributor".
- Left: run.cmd's guard is not run by any test (Windows only); a live update in a user's clone on Windows is its first check.
