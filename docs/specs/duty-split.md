# Duty Split: Adaptive Please-Do / Don't-Do & Role Philosophy

State: DRAFT, waits for the owner's review. Nothing is built before the owner's yes.

## Owner's words (2026-12-29 & 2026-12-30, verbatim from docs/backlog.md:339-340)

- (a) "once a session splitted responsibility, one role should get a don't do and another should get a please do. Because if one role has no restriction, it covers everything. If you split without telling the original role to not overlap, it'll do everything itself again. So that's something to do about the role orchestration. A vague leader will not try to ask it's children for anything and that's bad. Such role with some "limitations" doesn't have a name, that's why we need it to has restrictions when splited. ... The rules themselves? Sure they needs to exit differently now."
- (b) "I wonder if it can rather be a rule reuse though. So an existing role rule can be inverted into a please do or don't do adapdtively. The name of the roles taking responsible would be listed and what it covers."
- (c) "This could also mean layered content needs a variable injection."
- (d) "You're not supposed to probe. You handle my request and receive verdicts from your child."
- Role philosophy: "A single chat without being told what to do, handle a request by doing everything on its own by default naturally, which mean a chat takes all responsibility by itself. It switches between responsibilities through out the time, causing drift. Digest requests -> research / probe -> dev, this cycle cannot be disrupted. Assess yourself if you're overwhelmed, propose a responsibility split / offload. A split focus your responsibility in a specialized area (scope or feature / stage / progress / ...) so you can handle a stream of them. A responsibility might also not lost when it is not mentioned. It's just not defined. It's best not to list responsibilities exhaustively but work naturally until a responsibility enforce an efficient collaboration workflow."

Marks: `[read]` = verified in code on merged `trust/harness-leader-20261230-083243`; `[assumed]` = unread/inferred.

## 1. Rule reuse: one existing `L1 Duty`, inverted on any split

- `[read]` `workflow_commands.txt:191-199` defines one `L1 Duty` line per role (`l1_duties()`, `r3/duty.rs:24-31`); `docs/specs/team-and-roles.md:148` makes it the single source. No second text is written per role.
- **Any session that splits a duty out** (`@SPLIT`, `@DELEGATE`, or approved `@TEAM`, not only a leader) records a handed-out duty `{role, helper, covers, state}` on the origin session (`r2/sessions.rs` / swarm roster). The origin gets an unnamed residual restriction for ONLY what was split out; everything unmentioned stays with the origin, undefined rather than lost.
- **Adaptive inversion from one text:** the helper receives the existing `L1 Duty` text as its **please-do** (`{{covers}}`); the origin receives the **same** `L1 Duty` text wrapped as its **don't-do** (`DO NOT take on "<duty.text>" for {{covers}} yourself -- {{holders}} (<role>) hold it; send @MESSAGE instead`). No exhaustive duty list is added to any role.

## 2. Different exits for please-do vs don't-do

- `[read]` Layered rules step on signals (`r4/rule_ops.rs:153-172`) and `@RULE_GO` words (`r4/layer_print.rs:132-215`); today `L1 Duty` is flat text with static states (`r3/duty.rs:41-48`).
- Each split duty runs as a 3-layer rule sharing one template:
  - **Layer 0 (`idle`):** brief/off until `duty_held:<role>` or `duty_split:<role>` fires.
  - **Layer 1A (`please-do`, holder):** exits on `duty_closed:<role>` (`@DUTY handed|ended`, `r3/duty.rs:46-48`) -> `idle`, or `duty_split:<role>` (holder sub-splits it) -> `don't-do`.
  - **Layer 1B (`don't-do`, origin):** exits on `duty_returned:<role>` (all helpers delivered/handed/ended/`@RETURN`), `duty_helper_blocked:<role>` (auto-lift, Sec 4), or `@RULE_GO` `"helper cannot cover this part" | <why>` (logged override).

## 3. Variable injection without resetting layer position

- `[read]` `layer_rule_hash(r)` (`r4/rule_ops.rs:258-260`) hashes all of `r`, and `layer_pos_for(r, stored)` (`:263-274`) resets the rule to layer 0 when that hash changes.
- **Invariant:** closed variable set (`{{holders}}`, `{{covers}}`, `{{role}}`, `{{origin}}`) stays verbatim in the rule template JSON `r` before hashing, so adding/renaming helpers never resets `layer_pos[key]["at"]`.
- **Render-time fill:** substitute variables in `r4/layer_print.rs:206-211` after `layer_view(&r, Some(&new))` (and optional read-only `vars` map in `crates/layered-content/src/lib.rs:12`). Changing the rendered body naturally triggers `[CHANGED]` on the next rules print (`r4/layer_print.rs:131`).

## 4. Automatic lift when a helper is blocked

- `don't-do` holds only while >= 1 helper for that split duty is live and unblocked. It lifts automatically (`duty_helper_blocked:<role>`) when all helpers for it are: (1) ended/dead (`[read]` `r3/swarmrun.rs:297,524`, `@SESSION_END`); (2) paused (`@BRAKE`) or at usage limit (`[assumed]` roster state in `r3/swarmlife.rs`); (3) self-reported blocked (`[read]` `@DUTY waiting`, `r3/duty.rs:70`); or (4) stalled past pace window (`[assumed]` `swarm_pace`, `docs/backlog.md:220`). Resuming re-fires `duty_split:<role>`.

## 5. Holding reads in a handed-out area (leader default)

- `[read]` Today `[L1-Scope]` (`workflow_commands.txt:62`) tells every chat "make that look-up your next step", and only pure `leader` has `session_can_read == false` (`r3/roles.rs:143-145`).
- **Update `[L1-Scope]`:** when a live helper holds `ba`/`qa` or covers the target area, answer with what is known and send the look-up via `@MESSAGE` in the same script.
- **Default gate (owner may change to warn-only):** when a session with an active `don't-do` sends `@PROBE`, `@GREP`, or `@XREF` on code in a handed-out area, the harness **holds** the read and prints a ready `@MESSAGE <helper> | ...`. An inline reason (`| why: <reason>`) lets the read through immediately; reads for writing a brief, merging, or resolving conflicts stay free.

## 6. Role philosophy (proposed layered case, no rule file edited yet)

- Belongs in `workflow_commands.txt` (`## Cases`) as layered case `role-philosophy` (aspect `task-stage`, per `docs/specs/layered-writing.md:39-47`).
- **Brief (Layer 0, 108 chars, condition only, not a summary):** `when handling a stream of requests, switching across digest/probe/dev, or considering a responsibility split`
- **Layer 1 (owner's 8 sentences verbatim in meaning, grammar mended only per PM-751):**
  `A single chat, without being told what to do, handles a request by doing everything on its own by default naturally, which means a chat takes all responsibility by itself. It switches between responsibilities throughout the time, causing drift. Disrupting a workflow cycle (digest requests -> research / probe -> dev) causes drift. Assess yourself; if you are overwhelmed, propose a responsibility split or offload. A split focuses your responsibility in a specialized area (scope or feature / stage / progress / ...) so you can handle a stream of them. A responsibility might also not be lost when it is not mentioned. It is just not defined. It is best not to list responsibilities exhaustively, but to work naturally until a responsibility enforces an efficient collaboration workflow.`
- **Opens on / closes on:** opens on `@RULE_GO case/role-philosophy 1 | <why>` or harness overload signals (separate proposal below); closes on `split-proposed` / `caught-up` signal or `@RULE_GO` (`the situation is handled`).
- **Separate proposal (not in rule text) -- harness-counted signs of "overwhelmed":** `overload-developer`'s 5 counts (`agy-offload-2`: open requests/aim switches/unmerged work/etc.), a new user request arriving mid-cycle before the current one lands, or >= 2 switches between probing and editing within one request.

## 7. Slices, files, holders and tests (in build order)

1. **Slice 1 (duty-split + var injection):** `workflow_commands.txt`, `r3/duty.rs`, `r4/rule_ops.rs`, `r4/layer_print.rs`, `crates/layered-content/src/engine.rs`, `r2/sessions.rs` (none held; coordinate `r2/sessions.rs` with `chat-id-developer` merge). Tests: `tests/duty_split_test.py` + `r3/duty.rs`/`r4/layer_print.rs` unit tests.
2. **Slice 2 (read-hold + `[L1-Scope]`):** `workflow_commands.txt`, `r1/probe.rs`, `r1/search.rs`, `r3/duty.rs` (none held). Tests: `tests/duty_read_hold_test.py`.
3. **Slice 3 (`role-philosophy` case + `overload-developer` signals):** `workflow_commands.txt`, `r2/team.rs` (**held by `team-developer`**), `r2/scopechange.rs`, `r4/rule_ops.rs`, `tools/full_run.py`. Tests: `tests/leader_overload_test.py` + `r4/layer_print.rs` case test.
