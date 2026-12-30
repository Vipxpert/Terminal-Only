# Duty Split: Adaptive Please-Do / Don't-Do Rules

State: DRAFT, waits for the owner's review. Nothing of it is built before the owner's yes.

Owner, 2026-12-29 (as quoted in PM-617):
> "once a session splitted responsibility, one role should get a don't do and another should get a please do. Because if one role has no restriction, it covers everything. If you split without telling the original role to not overlap, it'll do everything itself again. ... A vague leader will not try to ask it's children for anything and that's bad. ... The rules themselves? Sure they needs to exit differently now."
> "I wonder if it can rather be a rule reuse though. So an existing role rule can be inverted into a please do or don't do adapdtively. The name of the roles taking responsible would be listed and what it covers."
> "This could also mean layered content needs a variable injection."

Marks: `[read]` = verified in this checkout's code; `[assumed]` = inferred or unread here.

## 1. Where a duty's two views live in `workflow_commands.txt`

- `[read]` `workflow_commands.txt:191-199` defines one `L1 Duty` line per role, parsed by `l1_duties()` (`r3/duty.rs:24-31`) into `DutyDef { name, accepted, text }`; `docs/specs/team-and-roles.md:148` makes `workflow_commands.txt` the single source for engine and UI.
- **One rule, two views (rule reuse):** keep each role's existing `L1 Duty` text as its **please-do** view, and append one optional `|| dont:` template on the same line for the inverted **don't-do** view when that duty is split off:
  - Example: `- **L1 Duty -- [ba] (accepted):** delivers the requirements ({{covers}}); ends when no question is open and the user accepted them || dont: do not probe or write requirements for {{covers}} yourself; {{holders}} own this duty -- ask them with @MESSAGE`
- Roles without `|| dont:` keep today's single-view behaviour; no second file or duplicated role rule is needed.

## 2. Which exits change

- `[read]` Layered rules step on harness signals (`r4/rule_ops.rs:153-172` `layer_signal_reason`) and `@RULE_GO` word exits (`r4/layer_print.rs:132-215`), while `L1 Duty` today is a flat text string with static states (`working|waiting|delivered|handed|ended`, `r3/duty.rs:41-48`).
- Each splitable duty becomes a 3-layer rule shared by both sides (signals pick the view):
  1. **Layer 0 (`idle`):** brief/waiting until this session either holds `<role>` (`duty_held:<role>`) or splits it to a helper (`duty_split:<role>`).
  2. **Layer 1A (`please-do`):** active while holding `<role>`. Exits: `duty_closed:<role>` (`@DUTY handed|ended`, `r3/duty.rs:46-48`) -> `idle`; `duty_split:<role>` (holder sub-splits to a child) -> `don't-do`.
  3. **Layer 1B (`don't-do`):** active on the origin while >= 1 helper holding `<role>` is live and unblocked. **New exits:**
     - `duty_returned:<role>` (all helpers for `<role>` finished via `@DUTY delivered|handed|ended`, `@RETURN`, or `@SESSION_END`) -> `idle`;
     - `duty_helper_blocked:<role>` (all helpers blocked/paused/dead; see Sec 4) -> `idle` with a `don't-do lifted` notice;
     - `@RULE_GO` word exit `"helper cannot cover this part"` (mandatory `| <why>`) -> logged escape when a question falls outside `{{covers}}`.

## 3. Variable injection without resetting a rule's layer

- `[read]` `layer_rule_hash(r)` (`r4/rule_ops.rs:258-260`) hashes the whole rule JSON `r`; `layer_pos_for(r, stored)` (`:263-274`) resets the rule to layer 0 whenever `stored["hash"] != layer_rule_hash(r)`.
- **Invariant:** placeholders (`{{holders}}`, `{{covers}}`, `{{origin}}`) stay verbatim inside the rule JSON `r`, so `layer_rule_hash(r)` hashes only the static template. Adding, renaming, or changing a worker never alters the hash and never resets `layer_pos[key]["at"]`.
- **Render-time substitution:** fill variables in `r4/layer_print.rs:206-211` right after `layer_view(&r, Some(&new))` returns `(texts, words)` (and optionally pass a read-only `vars` map into `layered_content::view` in `crates/layered-content/src/lib.rs:12` to keep that crate stateless). Because the rendered body string changes when `{{holders}}` changes, the compact-rules diff prints the updated names automatically (`r4/layer_print.rs:131`).

## 4. What lifts the don't-do when a helper is blocked

- `don't-do` holds only while >= 1 helper covering `<role>` is live and unblocked. It lifts automatically (`duty_helper_blocked:<role>`) when every helper for `<role>` satisfies any of:
  1. **Ended or dead:** roster `state != "running"` (`[read]` `r3/swarmrun.rs:297`), `swarm_unclaimed_dead` (`:524`), or `@SESSION_END`.
  2. **Paused or usage-limited:** `@BRAKE` or usage-limit stop (`[assumed]` recorded in swarm roster state by `r3/swarmlife.rs`).
  3. **Self-reported blocked:** helper sets `@DUTY waiting | <what for>` (`[read]` `r3/duty.rs:70`) or sends a blocker report (`[assumed]` unread blocker flag).
  4. **Stalled past pace window:** unanswered waiting `@MESSAGE` beyond worker pace threshold (`[assumed]` `swarm_pace`, `docs/backlog.md:194`).
- When a helper resumes (`working` / `@BRAKE resume`), `duty_split:<role>` fires again and re-engages `don't-do`.

## 5. Smallest first slice (stopping today's 6-script leader read drift)

- Today `harness-leader` ran 6 read scripts on the installer while workers existed: `[read]` `L1 Role -- [leader]` (`workflow_commands.txt:177`) says `no reads` statically, yet a leader with advisor privilege gets no live `don't-do` naming its active workers and no pushback on repeated probes.
- **Slice 1 (4 files, minimal):**
  1. `workflow_commands.txt:191-199`: add `|| dont:` templates to `ba`, `developer`, and `qa` `L1 Duty` lines.
  2. `r3/duty.rs:24-31` & `r4/rule_ops.rs:153`: parse `dont` in `DutyDef`; add `duty_split:<role>` / `duty_helper_blocked:<role>` signals reading active swarm/delegated sessions and their `aim`/`scope` as `{{holders}}` and `{{covers}}`.
  3. `r4/layer_print.rs:206-211`: render-time `{{holders}}`/`{{covers}}` substitution post-`layer_view` (hash untouched).
  4. `[assumed]` Read-streak guard in leader script runner: after >= 2 consecutive read-only scripts (`@PROBE`/`@GREP`/`@FIND`) by a `leader` with a live unblocked `ba`/advisor or matching worker, emit `[DUTY OVERLAP] <holder> (<role>) covers <covers>; use @MESSAGE or @RULE_GO with why` (owner decides whether script 3+ warns or refuses).
- **Done when:** spawning `answers-ba` switches `harness-leader` to `don't-do` naming `answers-ba` and its aim without resetting layer positions when a second worker joins; `@BRAKE`/end lifts `don't-do` on the next run; 2+ leader probe scripts emit `[DUTY OVERLAP]`.

## 6. Read vs assumed

- **Read:** `workflow_commands.txt:172-221`, `r3/duty.rs:1-85,220-340`, `r4/rule_ops.rs:150-210,240-290`, `r4/layer_print.rs:130-215`, `r3/swarmrun.rs:240-315,524`, `crates/layered-content/src/lib.rs:1-22`, `docs/specs/team-and-roles.md` (grep).
- **Assumed / unread:** full owner text and other AI's proposal in `harness-leader`'s worktree `docs/backlog.md` (not in this worktree's `docs/backlog.md:284-309`; drafted from PM-617 quotes); exact swarm roster fields for pause/limit/blocker (`r3/swarmlife.rs`); `r3/duty.rs:341-490` (`duty_rule`) and `r4/layered.rs` signal table.
