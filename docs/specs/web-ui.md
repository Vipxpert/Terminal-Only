# Terminal Only Web UI Specification

Status: Settled with owner (`ui-advisor`, 2026-12-17)
Implementation target: `rust/` (`crates/harness-desk` per `N035`; `harness.py` is frozen reference)
Prototypes:
- Crowded density preview (owner review): [app_preview.html](../prototypes/app_preview.html)
- Minimal 1-2 item grammar reference (`N034`): [app_minimal.html](../prototypes/app_minimal.html)

## 1. Purpose and Architecture Rules
- Terminal Only web UI is the primary modern-CLI interface; the terminal CLI remains the fallback.
- Single persistent DRY SPA shell with zero page reloads across `Projects`, `Sessions`, `Trust`, and `Settings` views.
- Two delivery phases:
  - **Phase 1 (Static data bundle)**: Generated local HTML/CSS/JS reading `projects.json` and `homeData` (plus `@SESSIONS` plain-text tree layout aligned with `goal` + 1 line per session).
  - **Phase 2 (Live server)**: Localhost HTTP+JSON server bound to `127.0.0.1` with bearer token, with opt-in LAN / Tailscale bind toggle in Settings.

## 2. Visual System & Accessibility Contracts
- Calm monochrome light studio palette (`--bg-canvas: #f5f6f8`, `--bg-rail: #fcfcfd`, `--bg-card: #fff`, `--hair: #e6e8ec`, `--line: #a1a1aa`).
- Contrast invariant (carried forward from settled `session_tree_live.html`): all foreground text on white/light surfaces maintains at least 4.5:1 contrast (`--ink-strong: #18181b`, `--ink-body: #27272a`, `--ink-muted: #52525b`, `--ink-faint: #71717a`), and tree edges/borders use crisp `#a1a1aa` / `#d4d4d8` strokes.
- Typography: `Inter` UI sans, `Plus Jakarta Sans` headings/badges, `JetBrains Mono` paths/IDs/console output.
- Status indicators (dots):
  - `running`: `#16a34a` (green, pulse ring on live badge)
  - `waiting`: `#d97706` (amber)
  - `sent`: `#3b82f6` (blue)
  - `idle`: `#a1a1aa` (muted gray)
  - `stale`: `#fff` fill with `#a1a1aa` inner ring (idle > 1d)
- Motion: one shared helper (`play`, with `syncParts` for keyed parts) eases every change, with one duration `--t` that `prefers-reduced-motion` sets to `0s`; a poll rewrites only the parts whose content changed, so nothing flickers.
- No colour strip on a side of any card or row, anywhere (owner, N055); a role's colour may tint its text only.
- Canvas translucency: `.t-node` uses `rgba(255,255,255,0.78)` (`backdrop-filter: blur(2px)`) and `.msg-bubble` uses `rgba(255,255,255,0.80)` so overlapping graph structure remains legible underneath.

## 3. Shell & Navigation Flows
- **Topbar (`54px`)**: Sidebar toggle (`#railBtn`), brand link (`Projects`), centered search pill (`Ctrl+K` / `Cmd+K` opens `#cmdOverlay` command palette), live pulse badge.
- **Collapsible Rail (`244px`)**:
  - Top navigation with animated `#railGlider`: `Projects`, `Sessions`, `Trust`, `Settings` (no separate Desk nav item: every waiting request is answered in its own session card, never in a separate list).
  - Dashed `Waiting` quick-jump list synced live with waiting items; an entry only leads to its session's card (`showCard`), it answers nothing.
  - `Workspaces` accordion listing projects with git state dots (`dirty`, `unpushed`, `unwrapped`).
  - Responsive (`<= 760px`): rail collapses to slide-in drawer with `#scrim`.
- **Command Palette (`Ctrl+K` / `Cmd+K`)**: Instant filter across views, projects, and sessions (`Escape` closes).

## 4. Projects View (`#view-projects`)
- **Filter bar**: Text search + status/flag segment bar (`Waiting`, `Running`, `Stale`, `Dirty`, `Unpushed`, `Unwrapped`), each with an independent **Exclude** checkbox (`.ex`) that flips matches into red strikethrough exclusion mode.
- **Waiting count (`#wait`)**: no approval list and no answer buttons on this page (owner, N055). When anything waits it shows one button, `N waiting for you: show next`, which switches to `Sessions` and brings the asking session's card into view, where the request is answered. There are no page-wide `y`/`n` keys.
- **Projects grid (`.grid`)**:
  - Cards sorted by waiting-first then recency; projects older than `24h` render `.card.stale`.
  - Shows goal, status counts, git-flag pills (`dirty`, `unpushed`, `unwrapped`), session count, and `Open tree ->` (switches SPA to `Sessions`).

## 5. Sessions View (`#view-sessions`)
- **Toolbar (`.tree-head`)**:
  - Layout segmented control: `Horizontal` (default), `Vertical`, `Reset` (recomputes positions and glides nodes/bubbles back).
  - Toggles: `Messages` (`SHOW_MSGS`), `Calm`/`Crowded` demo preset (`setMsgDemo`), `Auto-send` stream toggle, `+ Dispatch` step trigger, `Consoles` batch toggle (turns every card's console on, or all off, through the same kept on/off as a card's own `Console` button), `N waiting for you: show next` (cycles through the cards with a free first step, rings the card and pans it to the centre; disabled as `Nothing waits for you`), `Filters` header collapse (`toggleTreeFilters`).
  - Actions: `+ Session`, `+ Group`, `+ Message` open right-side slide-over drawer forms.
  - Collapsible `.tree-extra-wrap` holds the wrapping **Goal pill** (invariant: goal text wraps across lines and grows the header rather than truncating) and multi-facet filter chips (`Search`, `Status`, `Role`, `Lens`, `Work`, `Group`, `File`, `Hide unmatched` vs dim, each with Exclude `.ex`). `/` focuses tree search.
- **Viewport & Stage (`.tree-vp` / `#treeStage`)**:
  - Mouse wheel / trackpad scrolls zoom (`0.35x` to `1.85x`) anchored at cursor (`.n-con pre` and hovered `.msg-bubble .m-txt` scroll internally before yielding wheel zoom at scroll limits); `+` / `-` / `%` `.zoom-pill` resets `100%` + pan.
  - Dragging empty canvas pans; dragging nodes/groups/bubbles auto-pans near viewport edges (`edgeVel`).
  - **Unbounded leftward/upward drag (`shiftStageSpace`)**: Dragging any node, group, or bubble past minimum left/top bounds dynamically expands positive stage coordinates and shifts `PAN_X`/`PAN_Y` identically so screen position never jumps or clamps.
  - Any manually dragged node or bubble exposes `Re-align` (`resetOneNode` / `resetOneMsg`) to glide smoothly back to its layout slot (`glideCoords` / `startMsgDispLerp`).
- **Layouts (`calcLayout`)**:
  - `Horizontal`: Bottom-up subtree widths (`GX=36`, `GY=128`), centered under `Goal`.
  - `Vertical`: Indented DFS (`x = 28 + depth * 42`), vertical trunk at `pL + 16`, reserving extra vertical headroom before each group's first visible member (`+34px` for its `-31px` `.tg-head` pill), after `.fold` pills (`34px` vs `24px`), and on group exit (`+14px`) so group pills and contours never collide with preceding cards.
- **Node Cards (`.t-node`)**:
  - Root card (`.t-node.root`): Goal card alone (`330px`).
  - Session card (`204px`, `372px` when `.has-con`, `540px` when `.con-exp`): status dot + name + `@CONTRACT` badge (`C1`), role chips + dashed `lens:` chip, fixed 2-line `.n-now` summary, steady monochrome footer message counter (`.n-mc-slot`: `N in, M out` or `0 msgs`), `.fold` child toggle (`+N` / `-`), its desk channel rows (`.chs`), and one inline console `.n-con`. Clicking the card's head (role line, name line) opens the drawer; clicking anywhere else that is not a control toggles its console; a drag does neither.
- **Desk channels in the card (`.chs`, prototype `tree_channels.html`, owner N055)**:
  - The engine decides the channels: `--desk-web state` gives each live entry `row` (the id its row starts with), `step` (0 for that head), `behind`, `why` and `on` (what it touches), from `deskchannel::desk_channels`, the same code as the desk tab. The page places entries by those numbers and sorts nothing itself.
  - One row per channel: a dot (running or waiting), the head's title, a chip of what it touches (folder paths shortened on the page), and below it the later steps as `then: <title>`. There is no separate list anywhere.
  - Answer buttons sit only on a row's first step, and only while it is free: waiting, not running, not already answered on the page, and with no `why` (a step held by another run or by the chat's uncommitted edits shows `waits: <why>` instead). A running head offers `Stop`.
  - The default acts at once: `Approve` for a script, or the choice the chat recommends for a review. `Stop`, `Deny`/`Drop` and every other choice ask first in one shared dialog. The dialog lives outside the cards, so a poll never removes it; it is about one step in one state and closes, doing nothing, when that step starts, ends or stops being first.
  - Every answer goes through `/api/desk/answer`, which is the desk's own `desk_web_answer` with its checks (still waiting, not already answered or running, first in its row, not a console-only request).
  - A card is polled while it has a waiting request, a row, or an open console.
- **One console per card (`.n-con`)**:
  - It shows either the whole feed (`All`, the `Console` button) or one row's prompt (a click on the row). Showing another row keeps the frame and changes only its text: the whole feed opens at its end, one prompt at its top.
  - Only `Console`, `All`, `Close` (and the toolbar `Consoles`) turn it on or off. A row only borrows it: when that row is closed or ends, the console follows it to its next step, or returns to what it was, on or off.
  - A new prompt opens its own output by itself, as a click on its row would, but never takes the console from another open prompt.
  - Typed keys (`y`, `n`, `k`, `c`, `p`, `d`, `r|m|x <n>`, `stop`) answer the row shown, or the only free one; with several free rows in the whole feed they answer none (`answers nothing here: pick a row first`). They follow the same default and confirm rule as the buttons. Other lines go to the chat (`/api/desk/tell`).
  - Kept across reloads, in the browser's `localStorage` (`harness_con_view`, one entry per `<workspace>|<session>`): on or off, `Expand`, and the dragged height. A new port is a new origin, so it starts empty there.
  - A poll rebuild keeps an open console, the text being typed, its focus, its scroll position and its dragged height.
- **Team proposal on the page (owner N046, N050)**:
  - The page shows a proposal only while it is open (`proposed`) and has members; once answered, withdrawn or emptied it leaves the page.
  - Every open proposal is reachable, newest first, one shown at a time: `N open: next` in the team bar shows the next one (each poll names the one shown, so the server lays out its preview cards; one no longer open falls back to the newest). Approve, Reject and a member save name the proposal they answer, and one no longer open is refused, never swapped for another; a new proposal from the page takes a free id and never writes over an answered one.
  - Outdated (owner N046): the engine (`--desk-web team`, `team::proposal_outdated`) marks an open proposal outdated, with the reason, when a reused member is gone, can no longer be woken or is busy since it was proposed, or when a session other than its leader and the member holds a member's files. An outdated proposal takes no approval anywhere (page, desk tab, terminal, menu) and says its leader proposes it again. Whether its work is already on main is the leader's call and is not checked.
  - One answer clears it everywhere: an approval or rejection on the page, an approval in the desk tab, or the leader's `@TEAM withdraw <id>` closes it in the shared team record, so the page drops it at its next poll, and cancels the leader's other waiting desk requests that would approve it. The owner's y stays the only approval.
  - The member form opens with the member's own role and reuse chat, kept among the choices (`(as proposed)` when that chat is not idle now), so `Save member` never changes them unasked.
  - A proposed member's card shows `Prefetch: N reads`, which opens to list them. The form edits them one per line; the server keeps only lines the engine's read-only `@PREFETCH` filter (`is_readonly_prefetch_line`) accepts and refuses the save, naming the line, otherwise.
- **Groups & Drag-to-Join (`.tree-groups`)**:
  - Contours (`groupContourPath`):
    - 1 member: analytical rounded rectangle (`smoothClosedPolyD`).
    - 2 members: analytical rounded convex hull (`pairBridgeHull(u, v, 0)` + `smoothClosedPolyD`) so horizontal, vertical, and diagonal pairs have zero waist pinch and zero grid spikes.
    - 3+ members: MST pairwise convex hulls (`groupBridgeHulls` + `sdConvexPoly` + `smin`) sampled and smoothed so L-shapes keep their inner corner bend.
  - **Drag-to-Join (`findJoinGroup`)**: Dragging any non-root node within `22px` of another group's bounding box, MST spine, or `.tg-head` pill highlights `.drop` + `+ drop` badge live and assigns membership on release.
  - **Group Header Pill (`.tg-head`)**: Drag moves all members together; clicking opens the Group Drawer with `Chat` (one-way group broadcasts targeting all non-muted members, mute chips, reply toggle) and `Manage` (rename, member checkboxes, `Ungroup all`).
- **Canvas Message Bubbles & Edge Routing (`.msg-bubble` / `.msg-edge`)**:
  - One canvas line/bubble per root thread (`from !== 'you' && to !== 'you'`, non-group, active or fading handled); replies increment `+N` thread badge instead of spawning duplicate lines. `you -> node` and `toGroup` broadcasts live in the drawer only to prevent canvas clutter.
  - `.msg-bubble` (`214px`, expands in-place to `288px` on hover) shows route, status (`queued`/`unread`/`handled`), 2-line `.m-txt` (full text on hover), `Mark handled`, `Open thread`, ID, and `Re-align` when moved.
  - Handled (`ack`) messages linger `7s` (paused on hover via `pauseMsgFade`) and dissolve smoothly (`2.4s` `.ghost-out` fade).
  - `placeBubble()` avoids nodes (`+gp` halo), sibling bubbles, and `treeChords` parent-child segments.
  - `drawEdges()` clips each message into two `<path class="msg-edge">` legs (`data-leg="in"` sender->bubble border; `data-leg="out"` bubble border->receiver border with `#msgArr`/`#msgArrHot` arrow) so no line runs behind translucent bubbles. Overlapped endpoint legs (`rectHit(nodeBox, bubbleRect, 4)`) are omitted.
  - `clearWaypoints()` + `shortcutPoly()` route both tree edges and message legs around unrelated obstacles: `msg-edge` paths add `+14px` group-border clearance (`gp: 14`) outside foreign groups so lines stay clearly separated from dashed group contours, while `treeEdges` use tight card clearance (`gp: 0`) and endpoint clamping so tight parent-child branches never reverse behind the parent card.
- **Docked Drawer (`.drawer`)**:
  - Docks beside `#treeVp` and pushes the canvas narrower (fixed CSS invariant from `session_tree_live.html`; overlays full screen `<= 760px`).
  - Modes: `node` (details, inline rename, scope files, group selector, message history + `@SPLIT` child link + one-shot reply composer), `thread` (root + indented replies + `Mark handled` / `Delete` when `queued`/`sent` + reply composer; handled cards appear grayed/disabled because Terminal-Only dispatches are one-shot and may no longer sit in AI context), `edit-group` (`Chat`/`Manage`), and `add` / `group` / `msg` creation forms.

### Context of a chat

Owner, 2026-12-27: "A feature to show what is the content expected to be inside a chat's context session before compaction according to probe scripts. Organize code pieces saved, the docker run outputs saved, test output,... To both html and terminl". BUILT 2026-12-27 (engine `r3/ctxview.rs`, `tests/context_view_test.py`, `tests/web_page_steps.js`).

- Where: the `Context` button in a session's drawer (mode `context`); the terminal menu's "What a chat remembers"; `--context-view [<session>] [<kind> | <piece> | before | <n>] [--json]`; and `@CONTEXT held` in a script, for the chat itself.
- From what: the chat's saved runs (the newest 200 of a project folder), never the host's transcript, so every host and a manual chat are shown alike. Each run's file says which chat and which compaction it falls under, and how much of its results the chat was given: what an OUTPUT CUT kept back does not count until `@MORE` brings it.
- A context begins at a compaction (the host's hook, or the chat's `@L1_REFRESH` where no hook reported it), at another host chat, or at `@HANDSHAKE`. The earlier ones stay selectable.
- Kinds: code read, code written, test and build output, command output, files read through commands, searches and listings, git results, the rest of its scripts, other harness results, and rules, notes and session state (size only). A command is judged by the programs it starts, not by words in its arguments.
- Code is listed by file and line. A piece says when its file changed since, or when a later run read it again.
- Always said with it: the user's messages, the chat's answers and thinking, the host's system text and other tools' results are not in it. Tokens are characters divided by four, an estimate.
- Not in it: runs outside the numbering (`@SIDE`, `@REPEATABLE`), and runs refused before they started.

## 6. Trust & Review (`#view-trust`) and Settings (`#view-settings`)
- **Trust & Review**: Two-column layout with Checkpoint review (`Keep (k)`, `Keep & trust (c)`, `Keep & push (p)`, `Discard (d)`, `Rollback (r)`, `Trust off (o)`) and Grant card (`Trust` per session + sandbox spec).
- **Settings**: Below the notes, goal and workflow switches, `#toolsGrid` holds knowledge search, the architecture tree check, the advanced switches (rule compaction, AUTO line, step mode, experimental context, 3-state `Session surgery: off / shadow / on`) and the allowlist (`Programs chats may run`: add, clear). It is drawn only when its own data changes, never by the state poll. `Unfinished work` in the Sessions toolbar opens its list in the drawer + Opt-in LAN / Tailscale bind toggle (`Off = 127.0.0.1 + token`).

## 7. Legacy Prototype Retirement Notes
- Replaced legacy split prototypes (`web_home.html`, `session_tree_live.html`, `web_desk.html`, `web_trust.html`, `web_settings.html`) with the unified SPA (`app_preview.html` + `app_minimal.html`).
- Note for Rust Phase 1 worker (`msg-visibility`): frozen Python reference `harness.py` (`harness.py:8045`) and Python test `tests/session_tree_page_test.py` still mention `session_tree_live.html`; new web UI generation and tests go in `rust/crates/harness-desk` (`N035`) against this spec.
