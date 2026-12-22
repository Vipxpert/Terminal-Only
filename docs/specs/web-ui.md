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
- Canvas translucency: `.t-node` uses `rgba(255,255,255,0.78)` (`backdrop-filter: blur(2px)`) and `.msg-bubble` uses `rgba(255,255,255,0.80)` so overlapping graph structure remains legible underneath.

## 3. Shell & Navigation Flows
- **Topbar (`54px`)**: Sidebar toggle (`#railBtn`), brand link (`Projects`), centered search pill (`Ctrl+K` / `Cmd+K` opens `#cmdOverlay` command palette), live pulse badge.
- **Collapsible Rail (`244px`)**:
  - Top navigation with animated `#railGlider`: `Projects`, `Sessions`, `Trust`, `Settings` (no separate Desk nav item; waiting approvals live in Projects and inline session consoles live in Sessions).
  - Dashed `Waiting` quick-jump list synced live with waiting items.
  - `Workspaces` accordion listing projects with git state dots (`dirty`, `unpushed`, `unwrapped`).
  - Responsive (`<= 760px`): rail collapses to slide-in drawer with `#scrim`.
- **Command Palette (`Ctrl+K` / `Cmd+K`)**: Instant filter across views, projects, and sessions (`Escape` closes).

## 4. Projects View (`#view-projects`)
- **Filter bar**: Text search + status/flag segment bar (`Waiting`, `Running`, `Stale`, `Dirty`, `Unpushed`, `Unwrapped`), each with an independent **Exclude** checkbox (`.ex`) that flips matches into red strikethrough exclusion mode.
- **Waiting approval queue (`.wait-box`)**:
  - Lists every pending `@RUN` / prompt gate (`shop / ui-qa`, command summary, age, `Approve y`, `Deny n`, `Console`).
  - Hovering or clicking `Console` expands the inline dark script preview (`.w-con` -> `.con`) showing syntax-colored harness script lines and prompt.
  - Clicking `Approve y` or `Deny n` transitions `.w-item` through `.done` -> `.leaving`, logs outcome into that session's inline console (`CON_LOGS`), updates session state to `running`/`idle`, and syncs Projects + rail Waiting list together.
- **Projects grid (`.grid`)**:
  - Cards sorted by waiting-first then recency; projects older than `24h` render `.card.stale`.
  - Shows goal, status counts, git-flag pills (`dirty`, `unpushed`, `unwrapped`), session count, and `Open tree ->` (switches SPA to `Sessions`).

## 5. Sessions View (`#view-sessions`)
- **Toolbar (`.tree-head`)**:
  - Layout segmented control: `Horizontal` (default), `Vertical`, `Reset` (recomputes positions and glides nodes/bubbles back).
  - Toggles: `Messages` (`SHOW_MSGS`), `Calm`/`Crowded` demo preset (`setMsgDemo`), `Auto-send` stream toggle, `+ Dispatch` step trigger, `Consoles` batch toggle (`toggleAllConsoles` for running/waiting nodes), `Filters` header collapse (`toggleTreeFilters`).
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
  - Session card (`204px`, `372px` when `.has-con`, `540px` when `.con-exp`): status dot + name + `@CONTRACT` badge (`C1`), role chips + dashed `lens:` chip, fixed 2-line `.n-now` summary, steady monochrome footer message counter (`.n-mc-slot`: `N in, M out` or `0 msgs`), `.fold` child toggle (`+N` / `-`), and inline console `.n-con`.
- **Inline Node Consoles (`.n-con`)**:
  - Toggled from card header `Console` button or toolbar `Consoles`.
  - Dark terminal (`120`-line scrollback via `appendConLog`) with `Approve y` / `Deny n` gates when `waiting`, `Wrap` toggle, `Expand`/`Compact` width+height toggle, vertically resizable `<pre>` (`resize: vertical` preserved across log updates via in-place DOM writes), and interactive CLI prompt (`y`, `n`, `approve`, `deny`, `dense`, `reply <id> <msg>`, `help`, arbitrary commands).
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

## 6. Trust & Review (`#view-trust`) and Settings (`#view-settings`)
- **Trust & Review**: Two-column layout with Checkpoint review (`Keep (k)`, `Keep & trust (c)`, `Keep & push (p)`, `Discard (d)`, `Rollback (r)`, `Trust off (o)`) and Grant card (`Trust` per session + sandbox spec).
- **Settings**: Below the notes, goal and workflow switches, `#toolsGrid` holds knowledge search, the architecture tree check, the advanced switches (rule compaction, AUTO line, step mode, experimental context, 3-state `Session surgery: off / shadow / on`) and the allowlist (`Programs chats may run`: add, clear). It is drawn only when its own data changes, never by the state poll. `Unfinished work` in the Sessions toolbar opens its list in the drawer + Opt-in LAN / Tailscale bind toggle (`Off = 127.0.0.1 + token`).

## 7. Legacy Prototype Retirement Notes
- Replaced legacy split prototypes (`web_home.html`, `session_tree_live.html`, `web_desk.html`, `web_trust.html`, `web_settings.html`) with the unified SPA (`app_preview.html` + `app_minimal.html`).
- Note for Rust Phase 1 worker (`msg-visibility`): frozen Python reference `harness.py` (`harness.py:8045`) and Python test `tests/session_tree_page_test.py` still mention `session_tree_live.html`; new web UI generation and tests go in `rust/crates/harness-desk` (`N035`) against this spec.
