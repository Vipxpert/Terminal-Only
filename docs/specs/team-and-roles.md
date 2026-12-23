# Teams, roles and reuse

Status: requirements from the owner's review of the first real team preview (2026-12-22). Items marked PROPOSED are the leader's suggestion and wait for the owner. The page itself follows [web-ui.md](web-ui.md).

## 1. Privilege, role and name are three things

- **Privilege** (leader, worker, advisor) is what a session may do. A session holds any mix, and the harness enforces it.
- **Role** is the session's one prominent function: BA, PO, PM, architect, UI advisor, UI developer, engine developer, QA, docs, or the owner's own wording. It is shown first on the card; privileges are small chips below it.
- Today's lenses (ba, architect, qa, pm) become roles that also bring default privileges and folder limits. There is no separate "lens" word for the user.
- **Name** (PROPOSED): it does not replace the role, since two sessions may share one. New names follow `<area>-<role>`, such as `page-ui-dev`; the harness suggests one and refuses a duplicate. Existing names stay, because messages, contracts and branches point at them.
- A member with no stated privileges gets worker+advisor, the same default as any session.

## 1b. A role is what it delivers and how it ends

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
- **A session with no role** shows "no role yet" with a suggestion from its name and aim. Nothing is assigned silently.

On the page:

- The card's headline and colour come from the role, followed by what it owes and its state. Privileges are small chips.
- Filters: role first, then state ("waiting for me" in one click), then privilege as a smaller one.
- A hand-over draws a line from the role that finished to the one that took over.
- The owner sets or changes a session's role on its card.

First slice: the UI advisor, end to end, with the case above replayed as its test. Done when that session, told to keep going after its design was accepted, hands over instead of building.

### What the engine records and the page reads

- Role definitions are data in `workflow_commands.txt`: name, default privileges, what it delivers, when it ends. The page takes the list from the engine and keeps no copy of its own.
- The session record keeps `roles` (the privileges) as today. `job` holds the role: a defined name such as `ui-advisor`, or the owner's own wording. No `job` means "no role yet".
- `duty` is an object beside it: `owes` (one line), `state`, `to` (the session it was handed to, or empty), `why` (for an early end), `accepted` (the owner's words the chat relied on), `at` (time of the last change).
- `state` is one of `working`, `waiting`, `delivered`, `handed`, `ended`. A session with a `job` and no `duty` counts as `working`.
- `job_hint` is the harness's suggestion for a session without a `job`. It is never treated as the role.
- After `handed` or `ended`, a new claim of files by that session is refused, naming the way on: the owner gives it a role again. Before that, claiming files never depends on the role.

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
