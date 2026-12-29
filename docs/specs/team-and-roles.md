# Teams, roles and reuse

Status: requirements from the owner's review of the first real team preview (2026-12-22). Items marked PROPOSED are the leader's suggestion and wait for the owner. The page itself follows [web-ui.md](web-ui.md).

Each part below carries its own `State:` line (docs/specs/layered-writing.md, "A description says how far it is"). A part without one has not been checked against the code since 2026-12-24.

## 1. Privilege, role and name are three things

- **Privilege** (leader, worker, advisor) is what a session may do. A session holds any mix, and the harness enforces it.
- **Role** is a session's prominent function, and it can have several at once (owner, 2026-12-23): BA, PO, PM, architect, UI advisor, developer, QA, docs, leader, or the owner's own wording. Each role keeps its own delivery, state and end. Roles are shown first on the card; privileges are small chips below them. A privilege is never recorded as a role: `worker` is refused with a hint to `developer`, and `leader` becomes a role with a delivery and an end of its own.
- Today's lenses (ba, architect, qa, pm) become roles that also bring default privileges and folder limits. There is no separate "lens" word for the user.
- **Name** (owner, 2026-12-23): `<area>-<role>`. Either side takes several parts joined with `+`: `ui+backend-developer`, `pbac+ux-advisor`, `cli-leader+developer`. The harness suggests one and refuses a duplicate. See 1c.
- A member with no stated privileges gets worker+advisor, the same default as any session.

## 1b. A role is what it delivers and how it ends

State: built, not on main (59ebb8f, 3941181). Seen live: refused without a role, the right description after @ROLE. Open: the gate on the desk path, and the test for every way a role arrives.

Owner, 2026-12-24, on their earlier words "what is important is the roles that exit correctly on the role received": "Ok RULE that exit correctly on role received is the correct wording here. The responsibility description appears correctly on the role received."

- What that means: "exit" is the exit of a layered rule. Receiving a role is the signal, and the rule exits to that role's own layer, so the description of its responsibility appears at that moment, the right one, in full, and no other role's. It holds for every way to receive a role: picked with @ROLE, given by an approved team, set by the owner on the page or in the desk tab, taken over with a session, and again after a compaction. When the role changes, the old description leaves and the new one appears.
- What was misread: until 2026-12-24 this section took the words to mean that every role has an end. The "Ends when" column and the hand-over below are the chat's own addition; they stay unless the owner takes them out, and they never stand in for the owner's point above.
- Done when: a test for each of those ways shows the right description at once, and none of another role.

Owner, 2026-12-22: no session is a pure advisor, worker or leader, and an advisor may draft a prototype. What matters is that a session ends correctly on the role it received. The case behind it: a layered-guide advisor settled its design, then "keep going" carried it into writing the Go, Python and Vue code, because nothing told it that its role was finished.

| Role | Delivers | Ends when |
|---|---|---|
| UI advisor | design, prototype, contract | the owner accepted it and the builder has it |
| BA | requirements | open questions are answered and the owner accepted them |
| PO | priorities, and what counts as done | the next work is chosen by the owner and handed over |
| PM | plan and progress | every part is finished or has an owner |
| Architect | structure and interface contracts | the owner accepted them and the builders have them |
| Developer | working code | its tests pass and it is merged |
| QA | findings and tests | every finding is fixed or accepted by the owner |

- **Writing is not the boundary.** A role writes whatever serves its delivery. No role is refused a file because of its name; limits come from privileges and scope, as today.
- **States**: working, waiting for the owner, delivered, handed over (to whom), ended early (blocked, no longer needed, or a different job).
- **Ending is a combined exit.** The chat reports what only it can judge (the owner accepted the design), and the harness checks what it can (nothing uncommitted, a contract or hand-over exists, tests recorded). Both must hold. A chat's own report never counts as the owner's acceptance unless it names the owner's message.
- **At the end** the session hands its result to whoever does the next part and stops. When nobody has that part, it asks the owner who should.
- **"Keep going"** ([L1-Pace]) covers only work inside the role. Taking on the next role's work is a change of role: said openly, and confirmed by the owner.
- **The PO session prepares** priorities; the owner decides them.
- **Every session has a role** (owner, 2026-12-24): a "no role yet" label was not enough, since no session ever picked one, so none was given its duties and they stayed passive. Until a session has picked, claiming files, edits, commits, merges and opening or handing work to others are refused; reading, messages and picking still work. The refusal names a suggestion from its name and aim and the line that picks it.
- The chat picks by its aim, in the open: the output and the footer say what it picked. Changing a role it already has stays the owner's. This holds for sessions that exist today, for auto-shell and manual chats, and for workers, which get the role the approved team names.
- `leader` is a role with its own duties, beside the privilege of the same name.
- **Why this matters** (owner, 2026-12-23, in their words): "You are having 3 functional privileges but role only allowing only one FULL ROLE responsibility to be taken and it seems like you're taking the responsibility of a worker only. While you have 3 functional privileges, you have 2 prominent roles which is a leader and a worker at the same time, advisor is a small part of it only. A leader should evaluate the requirement according to the rule and I suspect that the prominent role set to you left that rule out?" The worker role was renamed developer the same day. The missing role is the cause and the skipped duty the effect: a session acts only on the duties of the roles it has recorded.
- A session that leads and also builds has both roles, `leader` first and `developer` second, and owes both. It is no advisor unless it guides others on a scope or a technology of its own.
- **The leader weighs solo or team before each new requirement and each next backlog item**, not once per request. "Take the next item" never means doing it alone unweighed.
- A privilege given as a role is refused everywhere a role can be given, a team proposal included.
- A role that no longer fits the work is caught too: when the files a session changes no longer fit its recorded role or area, the harness says so and asks for the role change first; the name follows from it (1c). How the fit is judged is open.

### 1c. The name follows the work

State: building. The check and the record of a rename are built, not on main (be385be). Open: the question to the owner, and a rename that keeps trust, chat link and desk tab.

Owner, 2026-12-23: the fear is drift, a session whose name no longer says what it does. So the harness checks it, not the AI's memory.

- **Check**: on each run the harness compares the name with the recorded roles and area. When they differ, or the name has another form, the footer carries a rule that tells the chat to propose a new name, with one suggested. It stays until the owner answered.
- **Presets cover most work, not all** (owner, 2026-12-23): the listed roles are the common ones, and `+` combines them. Work that fits none takes a role in the owner's own words, such as `translator`, and is as valid as a preset. It must say what it delivers and when it ends, since no preset says it. Areas are free words, never a fixed list.
- **What the check may insist on**: the form `<area>-<role>`, and that the name matches what is recorded. It never refuses a role or an area for being unknown, and never bends one into the nearest preset; it may offer that preset. A role of the owner's that keeps coming back is worth adding to the list, and the harness only suggests it.
- **Approval**: only the owner's y applies a name: in the desk tab for an auto-shell chat, as a [y/N] at the terminal in manual chat. An n keeps the name and silences the rule until the roles or the area change again.
- **Roles and area change first**: the rule compares with what is recorded, so a change of role is recorded when it happens, and the solo-or-team check runs again with it.
- **What a rename carries**: files held, messages both ways, contracts, notes, waits, trust, role and its state, the listener and the desk tab. The old name stays as an alias that leads to the new one, and is never given to another session. Branches and worktree folders keep their names; the record points at them.
- **Sessions that exist today** get the rule like any other, so they move one by one, each with the owner's y. While a session has unmerged work or a run in progress, the rule waits.
- Today `+` in a name is turned into `-`, by a pattern copied to about ten places: one function has to name a session first.

Done when a developer session that takes on QA is told to propose the new name, the owner's y applies it in the desk tab and in manual chat, and a message sent to the old name still arrives.

On the page:

- The card's headline and colour come from the role, followed by what it owes and its state. Privileges are small chips.
- Filters: role first, then state ("waiting for me" in one click), then privilege as a smaller one.
- A hand-over draws a line from the role that finished to the one that took over.
- The owner sets or changes a session's role on its card.

### 1e. A role acts by itself

State: wanted, not built. The chat's reading of the owner's words, not confirmed by them.

Owner, 2026-12-24: the sessions are too passive. The case behind it: a leader had open work, an idle worker and parts that touch different files, and still waited until the owner said that two workers are not enough.

- **Every role has a next step the harness can see**, and names it before the session's turn ends: one footer line per role, `ROLE DUE: <role> | <what is due> | <the command that does it>`. It stays until the step is done or the owner's answer is what it waits for. It never lists what is merely possible.
- **Leader**: a worker is idle while approved work is open -> give it the next part. Open parts touch different files and nobody holds them -> propose the team now. A worker reported -> merge, test, hand on. Two or three parts are ready -> land the round.
- **Git holder**: work is reviewed but not on the base branch, or files belong to nobody -> settle it. Lines since the last tag make a release -> offer it.
- **Developer**: tests pass and the work is committed -> report it and end, or take the next part of the same role.
- **QA**: a part was delivered and not tested -> test it.
- **UI advisor, BA, architect**: the owner accepted -> hand over to the builder and end. No builder has the part -> ask the leader, or the owner when there is none.
- **PO, PM**: the open list changed -> put it in order and bring the owner the one choice that is theirs.
- A role of the owner's own wording gives its next step when it is defined; without one it has no line.
- What needs the owner's y is prepared completely and sent with a recommendation; everything else is done in the same turn.

### 1f. What is stored (contract for engine and page)

- `jobs`: a list, one entry per role: `{role, owes, state, to, why, accepted, due, at}`; `state` as below, `due` is the line of 1e or empty. An older record with `job` and `duty` reads as a list of one. The first entry is the role that gives the card its headline and colour.
- `area`: free words, the left side of the name. `aliases`: older names that lead to this session.
- `git_holder` in the project's shared state: `{session, since, by}`; `by` is `first`, `owner` or `handed`.

First slice: the UI advisor, end to end, with the case above replayed as its test. Done when that session, told to keep going after its design was accepted, hands over instead of building.

### 1d. The git holder

State: built, not on main (50bb3fb to 60ba930). Open: its commands in the script reader, and the desk option that moves it.

Owner, 2026-12-23: the git duty is essential in every git project and has to begin somewhere, until it is split off. It must reach the same quality in a project of many manual chats as under one leader. The case behind it: a project with many chats, where a git chat opened late had to rebuild from the code what was pushed, whose files were left over and what belonged in the changelog. Only the session that did the work knows what changed; only one session may do the shared git work.

**Who holds it**

- A git project always has exactly one git holder. It is a duty beside a role, not a role that needs its own chat.
- The first session of the project holds it unasked. A leader who holds it does so for its workers. A later session does not get it.
- **It moves with the owner's y**: when another session asks for it, or runs an action only the holder may run while the holder is IDLE. One question, in the desk tab for auto-shell and as a [y/N] at the terminal in manual chat. A quiet chat is never declared dead: IDLE only allows the question. While the holder is active, the action is refused and names it; the owner can still move the duty.
- A holder that ends or is unclaimed hands it to the session it names. With none named, the next session that opens takes it and is told so.
- **Split**: a session opened with the role `release` takes the duty along, by the same y that opens it. The harness may suggest a split when several sessions are active and unpushed or ownerless work piles up.

**Who does what**

- Every session commits its own files, on its own branch. It may bring the base branch into its own branch, push its own branch, and restore its own files.
- Only the holder merges into the base branch, pushes it, tags, and writes the changelog and the readme's release parts. It alone restores or discards files that belong to no session. The owner's approvals for push, tag and merge stay as they are.
- `release` is a role like the others: it delivers a release, and ends when the tag is on the remote and changelog and readme match it. Its files by default are the changelog, the readme, the ignore and attribute files and the version manifests; the owner can widen them.

**The release line**

- A `feat`, `fix` or `perf` commit by a session that is not the holder carries `Release-Note: <what changed for the user, and why>`, and `Docs-Impact: readme` when the readme is affected. The commit is refused without the note. These are git trailers, so they travel with merges and pushes and need no file of their own. They become public with a push and hold nothing private.
- A holder's own commit writes the changelog line directly, as today. No other session edits the changelog, so [L1-Git Gate] and the reminder after a commit say what fits the session.
- Folding or re-slicing commits keeps every note.
- Commits made before this have no note. For those the holder reads the subject and the change, and asks the session that made it; it marks what stays unknown and never guesses.

**What each one sees**

- The holder's footer: what is not pushed, files of no session, open reviews, branches not merged, what blocks the tag, and the number of release lines since the last tag. The lines themselves print on request, grouped by session.
- Any other terminal chat: its own unfinished work, whatever touches files it holds or waits for, and one line that names the holder with the counts. `@SESSIONS` still prints everything.
- The page shows all sessions, and a small badge on the holder.

**A release, in order.** This is what one leader does today, written down so that any holder does the same:

1. Every session's work is merged, or named as left out.
2. The merged result is tested as a whole before it reaches the base branch.
3. The changelog is written from the lines since the last tag, and every line is used or named as left out.
4. The readme is compared with each line marked `readme`.
5. The owner approves, the holder pushes, and checks that the remote has it.
6. The owner approves the tag, and the holder checks it on the remote.

Slices: (1) the holder is recorded, moved and shown, with the shorter footer; (2) release lines and who writes the changelog; (3) the limits on merge, push, tag and restore; (4) the `release` role and its playbook; (5) the badge on the page.

Done when three manual chats work in one project, a fourth takes the duty with one y, and its changelog names every change of the other three without reading their code; and when a project with one session notices nothing new.

### What the engine records and the page reads

- Role definitions are data in `workflow_commands.txt`: name, default privileges, what it delivers, when it ends. The page takes the list from the engine and keeps no copy of its own.
- The session record keeps `roles` (the privileges) as today. `job` holds the role: a defined name such as `ui-advisor`, or the owner's own wording. No `job` means "no role yet".
- `duty` is an object beside it: `owes` (one line), `state`, `to` (the session it was handed to, or empty), `why` (for an early end), `accepted` (the owner's words the chat relied on), `at` (time of the last change).
- `state` is one of `working`, `waiting`, `delivered`, `handed`, `ended`. A session with a `job` and no `duty` counts as `working`.
- `job_hint` is the harness's suggestion for a session without a `job`. It is never treated as the role.
- After `handed` or `ended`, a new claim of files by that session is refused, naming the way on: the owner gives it a role again. Before that, claiming files never depends on the role.

## 1f. The chats the owner talks to are the first layer

State: built 2026-12-29, not yet seen by the owner on the page.

Owner, 2026-12-29: "So the chat that has a chat interface would always be the one that connect direct to me in the tree node right? So probably a work offload must always be started from that layer because that layer is what mainly handle the request before passing down any further". To the reading below: "Yes, use that as the rule. Quite sensible."

- A chat the owner talks to stands directly under them in the session tree, whoever set it up; the tree still says who did.
- A background worker stands under the chat that opened it. A session no chat has taken up yet stays under the one that set it up.
- Work is handed out from the first layer. A background worker opens no workers and proposes no team: it tells its leader with @MESSAGE.
- Chats of the first layer may ask each other for help. The one that got the owner's request stays responsible for it.

## 2. Reuse comes before new

- Before a proposal, the harness lists every session that could take each part: the ordinary sessions of the main folder and of every worktree, and closed workers from the swarm list. Today's check reads only its own checkout: from a worktree on 2026-12-22 it offered 1 session, while the main folder held 13 and two closed workers were on the swarm list.
- Sessions that are the same chat (the same host session id) count as one candidate.
- Every candidate is evaluated by the same five questions, by default and without the owner asking. The answers show on the page and in the desk tab's approval:
  1. **What is it?** The app (Claude Code, Antigravity, Codex, OpenCode, a web chat) and whether it is auto-shell or a manual chat.
  2. **Where is it?** For auto-shell, the machine its chat lives on. A manual chat needs none, since its web page opens from anywhere.
  3. **Can it be woken now?** Yes, only by the owner (a manual chat, or an auto-shell chat on another machine), or no, with the reason.
  4. **Is it free?** Nothing uncommitted, unmerged, waiting or in review, and its aim is finished.
  5. **Is its work relevant?** Its last work, the files in common with the new part, its age and the size of its history.
- An answer that could not be checked shows as unknown, never as yes.
- A candidate is excluded while it has uncommitted or unmerged work, a pending review or an open wait. Files still listed on a closed worker do not exclude it.
- A `new` member needs a short reason when a candidate shares its files. The harness refuses the proposal without one, so neither the owner nor a rule has to remind the leader.
- Reusing a closed worker reopens its own chat in its worktree, brought up to the leader's commit first. If the chat cannot be resumed, the leader returns to the owner; it never opens a new one silently.

## 3. What the proposal carries

- For each member: new or reuse, name, role, privileges, host, aim, files, what it reads first (prefetch), and the reason for new or reuse.
- The prefetch in the approved proposal is what the worker receives. A later change to it is shown to the owner.
- The desk tab's approval shows the same fields as the page. A team has no size limit, but every change to it is the owner's (owner, 2026-12-22): a worker opens only when the owner approved it by name, and proposing an approved team's id again saves only the added or changed members as a review of their own (`<id>-2`), while the approved team stays valid. The leader cannot drop or swap a member of an approved team.

## 4. The preview on the page

- **Reuse** (owner, 2026-12-22): the existing card stays as it is, the preview card beside or below it carries a REUSE badge with the new aim and files, and an arrow labelled "reuse" runs from the existing card to the preview. A reused session that has no card on the page (a closed worker, a session of another checkout) gets one first, so the arrow always has a start.
- **Every session card**, not only previews, shows the app, auto-shell or manual, and the machine for auto-shell.
- **Knowledge tags and skills**: the card shows the session's tags and the number of skills it holds; opening the card lists the tags, the knowledge entries that match them, and the skills. The engine already saves the tags with the session; the page does not read them yet. Which skills a session holds is not recorded per session today, so the engine part starts there.
- **Aim** is edited in a box of several lines that scrolls.
- **Right sidebar** (owner, 2026-12-22): dragging its left edge resizes it, between a smallest width that keeps the forms usable and a largest one that leaves the tree visible. The width is kept across reloads, a double-click on the edge restores the default, and the tree uses the space that is left.
- **New**: a dashed card with a NEW badge.
- **Prefetch**: the card shows how many reads it starts with; opening it lists them, and the owner can add or remove one.
- **Placement**: preview cards go through the same layout as real ones. Today the page puts them in a separate row under everything, so lines run through other cards.
- **Desk view**: compare the page's waiting list and card consoles with app_preview.html in a real browser, and list what differs before changing anything.

## 4c. Fallback prefetch

Owner, 2026-12-27: a session taken up by surprise, with no prefetch prepared for it, gets one made automatically, mostly from its recent probes and with what its recent scripts were for. BUILT 2026-12-27 (engine r3/fallback.rs, tests/fallback_prefetch_test.py).

- When: a chat claims an unclaimed session that carries no `@PREFETCH` (an empty block is a choice and is kept), another host chat runs a session's name (in a manual chat: its `@HANDSHAKE`), or a take-over; then the taker's next run gets it.
- From what: each run leaves a short entry on the session's record: what it was for in its own words (script title, else commit subjects and hunk notes, else the aim), its read-only lines, the files it changed, and whether it landed. The entries stay on this computer.
- Where it stops: at the last run that left nothing open, that is, one that committed or released its scope and after which the session holds no scope and no uncommitted change. What was read before that belonged to finished work. A compaction is no border: it says how full a chat was, not where its work began.
- With nothing open, no read runs, since the next task is unknown; only the words of the last three runs are shown.
- Scope orders the reads and never filters them: changed files first, then files the session holds, then the rest, newest first in each. A read outside the scope is often why the change was made.
- Room: 8 reads and about 14,000 characters; what does not fit is named. A changed or held file with no read of its own is shown by its outline.
- Limit: what a chat read through `@RUN` commands is not run again, since a command may change something.

## 4b. Passing reads to a running session

Owner, 2026-12-22: one session can pass prefetch to another, with claimed files taken into account. BUILT 2026-12-22 (engine r3/passreads.rs, tests/pass_reads_test.py): '@PREFETCH <session> | <why>', the read-only lines, @END_PREFETCH. Taking the message up means acknowledging it (@MSG_ACK, not as rejected) or answering it ('re <id>').

- Today a prefetch travels only with a session being split off or unclaimed. New: any session can attach one to a @MESSAGE or a @DELEGATE to a running session, or send it alone. The reads run once, when the receiver takes up that message, never in the middle of its current step.
- Reading needs no claim, so a pass never grants, moves or widens one. Only read-only lines are accepted, checked again when they run.
- Each read says which session holds the file, on which branch, and warns when that session has changes the receiver's folder does not have (uncommitted, or on an unmerged branch): what is shown is the receiver's own, older copy.
- The receiver sees who sent the reads and why. A read it already has unchanged becomes one short line, by the same record that prints [REVISIT]; reads from before its last compaction do not count, since their text is gone from its context. At most about 10 KB prints at once, the rest through @MORE.

## 4c. Groups

Owner, 2026-12-22: groups, as in the prototype (docs/specs/web-ui.md, Groups), and possibly a representative. The owner agreed to the rules below, with chats making and joining groups themselves. The engine has them since 2026-12-23 (`@GROUP`, r3/groups.rs, `@HELP GROUP`), and the page lists them above the tree with the user's own changes (`/api/groups`, `--group`); contours, drag to join and the group's chat are not built.

- A chat makes, joins and leaves a group itself and tells the user each time. Only the user pins the representative, adds or removes another chat, or deletes a group.

- **A team and a group are two things** (the owner asked, 2026-12-22, which fits what). A team says who works for whom: exactly one leader, a session works in one team at a time, and it ends when its work is merged; it serves to split work, claim, merge and review. A group says who shares a topic: no leader, a session may be in many, and it lasts until the owner removes it. Work to hand out and merge needs a team; several sessions to reach or ask together need a group.
- A leader may join any group, as an ordinary member: leading a team gives no authority there.
- A group is a named set of sessions. It gives no privilege and holds no files. It serves to message all members at once, to filter and move them together, and to ask one question and get one answer.
- A question to a group asks one member for the answer: the one whose claimed files or contracts cover the paths the question names; with none, or several, the representative. The engine goes by named paths only and never guesses a topic. The others get a copy that asks for nothing and must not wake a listening chat (today any message does); they answer only when they disagree, with a reason.
- A poll, asked for by name, requests every member's answer; the representative then sums up the agreement and lists who disagreed or did not answer.
- **Representative**: a label for the default answer when nobody clearly owns the question, members disagree, or an answer is needed at once. It gives no extra weight: evidence beats the default, and the answer names who gave it and which members disagreed.
- It never decides what is the owner's, gives no approval, and settles only what can be undone.
- The owner may pin one at any time, and is never stopped to do it. With none pinned, or the pinned one closed or idle, the engine takes the member that is an advisor and set the contracts on the group's files, else the live member active last. The answer says who was chosen and why, so a changing fallback is visible.

## 5. Done when

- A closed, merged worker that shares files with a new part is offered for reuse, and can be reopened.
- A proposal that ignores such a candidate without a reason is refused.
- With several workers open, no preview card or line crosses another card in either layout.
- What the owner approved is exactly what each worker receives, prefetch included.
