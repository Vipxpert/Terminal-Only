# Web UI: Dedicated Notes, Knowledge, and Skills Management Pages

Status: Draft (`rust-infra`, 2026-12-22; coordinated with `cli-redesign` via `PM-033` / `PM-035`)
Contract: `C004` (`rust/crates/harness-desk/**`, `docs/specs/web-ui.md`)
Implementation target: `rust/crates/harness-desk/src/web.rs` and `ui.html` (after `cli-redesign` merges to `main`, per `N035`)

## 1. Goal & Navigation Split
Today Notes live inside `Settings`, while Knowledge (`@KB`) and Skills (`N021` layered skills/rules) have no dedicated Web UI views. Promoting each into its own first-class page keeps `Settings` focused on workspace config, server bind, and CLI switches, while giving each knowledge artifact a clean, scannable management view.

### Rail Navigation Order
1. **Projects** (`#view-projects`)
2. **Sessions** (`#view-sessions`)
3. **Trust** (`#view-trust`)
4. **Notes** (`#view-notes`) — new
5. **Knowledge** (`#view-knowledge`) — new
6. **Skills** (`#view-skills`) — new
7. **Settings** (`#view-settings`) — workspace config, server connection / LAN bind, CLI switches only

- `Ctrl+K` / `Cmd+K` command palette adds top-level jumps for `Notes`, `Knowledge`, and `Skills`.
- Visual system inherits [web-ui.md](web-ui.md): calm monochrome light studio palette, >= 4.5:1 foreground contrast, `Inter` / `Plus Jakarta Sans` / `JetBrains Mono`, and read-only static fallback when `LIVE` is false.

## 2. Page 1: Notes (`#view-notes`)
Purpose: Manage the project goal and all workspace + session-owned notes without leaving the browser.

### Layout & Controls
- **Header bar**: Page title `Notes`, search input (matches ID, brief, body, owner), filter dropdown/chips (`All`, `User notes`, `Session own`, `Pinned`), and primary `+ Add note` button.
- **Project Goal card**: Pinned at the top showing current goal text with inline Edit (when `LIVE`).
- **Note list / cards**:
  - Metadata row: Note ID (`N004`), owner badge (`User` vs `own: <session>`), pin scope badge (`Everyone` vs `Pinned: <session>`), brief vs detail indicator.
  - Body: Shows the short brief (`before ||`) by default with an inline expand toggle for full detail (`after ||`), or full text when no `||` split exists.
  - Row actions (disabled with tooltip in static mode): `Edit`, `Set brief`, `Pin / Unpin`, `Remove` (confirmation required for user notes).
- **Parity (`N031`)**: Maps directly to `@NOTE_ADD`, `@NOTE_EDIT`, `@NOTE_BRIEF`, `@NOTE_PIN`, and `@NOTE_REMOVE`.

## 3. Page 2: Knowledge (`#view-knowledge`)
Purpose: Browse and search the shared knowledge library (`knowledge/*.txt`, `@KB`) and manage workspace KB proposals (`@KB add`).

### Layout & Controls
- **Header bar**: Page title `Knowledge`, search input (matches ID, tags, symptom, trap, fix), multi-select `Technology` / `Confidence` (`high-confidence`, `medium-confidence`, `low-confidence`) filter dropdown, and `+ Propose entry` button.
- **Two sections / tabs**:
  1. **Shared Library (`knowledge/*.txt`)**: Read-only cards grouped or filtered by technology/tag, showing `## <id>`, confidence pill, tags, `Symptom`, `Trap`, `Fix`, and collapsible `Observed` / `Variables` / `Verified` metadata.
  2. **Workspace Proposals (pending fold)**: Shows local `@KB add` entries staged in this project waiting to be folded into the harness repo's shared library, with copy/inspect and remove actions.
- **Tag browser**: Compact tag cloud / filter list sourced from `@KB tags` so users can see official stack/area/workflow tags at a glance.
- **Parity (`N031`)**: Maps directly to `@KB <query>`, `@KB tags`, and `@KB add <technology>`.

## 4. Page 3: Skills (`#view-skills`)
Purpose: Inspect, approve, and manage layered skills and layered rules (`N021`) across installed global skills and project-local skills.

### Layout & Controls
- **Header bar**: Page title `Skills`, search input (name, ID, layer text, exit condition), filter dropdown (`All`, `Approved`, `Pending approval`, `Layered rules`, `Legacy`).
- **Skill / Rule cards**:
  - Header: Skill/rule name, scope badge (`Global` vs `Workspace`), approval status pill (`Approved` green / `Needs approval` amber), and layer count.
  - Expandable layer inspector: Lists each layer in order with `retain` flag, layer body text, and exit rules clearly distinguishing **harness code signals** (objective) vs **AI word conditions** (`@RULE_GO`) and target transitions (`next`, `back`, `first`, `discard`, named layer).
  - Actions (when `LIVE`): `Approve` (for unapproved skills, mirroring `--skills approve`), `Enable / Disable` toggle where supported, and read-only view for built-in core rules.
- **Parity (`N031`)**: Maps directly to `@RULES`, `@RULE_GO`, and `--skills approve`.

## 5. Backend API Surface (`rust/crates/harness-desk/src/web.rs`)
All mutating endpoints remain bound to `127.0.0.1` + bearer token (`C004`) and return JSON:
- **Notes**:
  - Existing: `POST /api/notes/add`, `POST /api/notes/edit`, `POST /api/notes/remove`
  - Add: `POST /api/notes/pin` (`{ id, who }`), `POST /api/notes/brief` (`{ id, brief }`), `POST /api/goal/set` (`{ goal }`)
- **Knowledge**:
  - Add: `GET /api/kb` (returns `{ entries, proposals, tags }` parsed from `knowledge/*.txt` + workspace proposals)
  - Add: `POST /api/kb/propose` (validates and appends a structured workspace KB proposal)
- **Skills**:
  - Add: `GET /api/skills` (returns `{ skills, layered_rules, approval_state }`)
  - Add: `POST /api/skills/approve` (runs the same approval check/write path as `--skills approve`)

## 6. Rollout Order
1. Wait for `cli-redesign` (and `page-ui-dev`) to merge `web.rs` and `ui.html` to `main`.
2. Slice 1: Extract Notes out of `Settings` into `#view-notes` + add `/api/notes/pin` and `/api/notes/brief`.
3. Slice 2: Add `#view-knowledge` + `GET /api/kb` / `POST /api/kb/propose`.
4. Slice 3: Add `#view-skills` + `GET /api/skills` / `POST /api/skills/approve`.
