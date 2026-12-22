# Teams, roles and reuse

Status: requirements from the owner's review of the first real team preview (2026-12-22). Items marked PROPOSED are the leader's suggestion and wait for the owner. The page itself follows [web-ui.md](web-ui.md).

## 1. Privilege, role and name are three things

- **Privilege** (leader, worker, advisor) is what a session may do. A session holds any mix, and the harness enforces it.
- **Role** is the session's one prominent function: BA, PO, PM, architect, UI advisor, UI developer, engine developer, QA, docs, or the owner's own wording. It is shown first on the card; privileges are small chips below it.
- Today's lenses (ba, architect, qa, pm) become roles that also bring default privileges and folder limits. There is no separate "lens" word for the user.
- **Name** (PROPOSED): it does not replace the role, since two sessions may share one. New names follow `<area>-<role>`, such as `page-ui-dev`; the harness suggests one and refuses a duplicate. Existing names stay, because messages, contracts and branches point at them.
- A member with no stated privileges gets worker+advisor, the same default as any session.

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
- The desk tab's approval shows the same fields as the page.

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

## 5. Done when

- A closed, merged worker that shares files with a new part is offered for reuse, and can be reopened.
- A proposal that ignores such a candidate without a reason is refused.
- With several workers open, no preview card or line crosses another card in either layout.
- What the owner approved is exactly what each worker receives, prefetch included.
