// /port-r1/rust/crates/harness-core/src/engine/r4/stubs.rs
//! Functions, constants and globals of other ranges that r4 calls before they are ported (docs/port-engine.md rule 5); r1's
//! stand-ins are reused so a global such as CURRENT_SESSION stays one object. The leader removes these when the ranges merge.

pub(crate) use crate::engine::r1::stubs::{agent_mode, arg_value, host_session_id, print, scope_path_covers, sessions_path, state_lock, CURRENT_SESSION, INSPECT_DIR};
pub(crate) use super::rule_ops::{install_stale, layer_brief_reason, layer_signal_reason}; pub(crate) use super::workspace::enter_workspace;

// Comment: harness.py L15888 (r3)
pub fn working_set_add(_kind: &str, _names: &[String]) {
    unimplemented!("PORT-STUB r3 working_set_add")
}

pub(crate) use super::notes::note_rule_find;

// Comment: harness.py L22434 (r4, not ported yet); (notes, next id), Err for the OSError/ValueError its callers catch
pub fn load_workspace_notes(_path: Option<&str>) -> Result<(Vec<Value>, i64), String> {
    unimplemented!("PORT-STUB r4 load_workspace_notes")
}

// Comment: harness.py L24750 (r4, not ported yet); None at end of input
pub fn ask_line(_prompt: &str) -> Option<String> {
    unimplemented!("PORT-STUB r4 ask_line")
}

// Comment: harness.py L24173 (r4, not ported yet)
pub fn print_named_syntax(_text: &str, _shell: Option<&str>) {
    unimplemented!("PORT-STUB r4 print_named_syntax")
}

// Comment: harness.py L24195 (r4, not ported yet)
pub fn print_case(_name: &str, _shell: Option<&str>) {
    unimplemented!("PORT-STUB r4 print_case")
}

// Comment: harness.py L23806 (r4, not ported yet); this session's tags, kept by kind
pub fn session_tags_now() -> Value {
    unimplemented!("PORT-STUB r4 session_tags_now")
}

// Comment: harness.py L8593 (r2); [0] is the item's path
pub fn scope_item(_item: &str) -> (String, Value) {
    unimplemented!("PORT-STUB r2 scope_item")
}
use serde_json::{json, Value};
use std::sync::LazyLock;

// Comment: harness.py L19883 (r3)
pub fn agent_turn_path() -> String {
    unimplemented!("PORT-STUB r3 agent_turn_path")
}

// Comment: harness.py L9841 (r2)
pub fn desk_available() -> bool {
    unimplemented!("PORT-STUB r2 desk_available")
}

// Comment: harness.py L11531 (r2)
pub fn desk_follow_on(_ws: Option<&str>) -> bool {
    unimplemented!("PORT-STUB r2 desk_follow_on")
}

// Comment: harness.py L9829 (r2)
pub fn desk_tab_path(_session: &str) -> String {
    unimplemented!("PORT-STUB r2 desk_tab_path")
}

// Comment: harness.py L9928 (r2)
pub fn desk_tab_alive(_rec: &Value) -> bool {
    unimplemented!("PORT-STUB r2 desk_tab_alive")
}

// Comment: harness.py L10225 (r2); its result is not used by r4
pub fn desk_open(_session: &str, _ws: &str) {
    unimplemented!("PORT-STUB r2 desk_open")
}

// Comment: harness.py L13564 (r2)
pub fn session_surgery_chat(_hid: &str, _name: Option<&str>, _now: Option<f64>) {
    unimplemented!("PORT-STUB r2 session_surgery_chat")
}

// Comment: harness.py L16045 (r3)
pub fn compact_on() -> bool {
    unimplemented!("PORT-STUB r3 compact_on")
}

// Comment: harness.py L6647 (r2)
pub fn experimental_context() -> bool {
    unimplemented!("PORT-STUB r2 experimental_context")
}

// Comment: harness.py L7130 (r2); the session registry as a dict
pub fn load_sessions_synced() -> Value {
    unimplemented!("PORT-STUB r2 load_sessions_synced")
}

// Comment: harness.py L7003 (r2)
pub fn session_owned_by_me(_rec: &Value, _me_owner: Option<&str>) -> bool {
    unimplemented!("PORT-STUB r2 session_owned_by_me")
}

// Comment: harness.py L18206 (r3)
pub fn checkpoint_highlight() {
    unimplemented!("PORT-STUB r3 checkpoint_highlight")
}

// Comment: harness.py L17900 (r3)
pub fn rule_hash(_body: &str) -> String {
    unimplemented!("PORT-STUB r3 rule_hash")
}

// Comment: harness.py L17908 (r3)
pub fn agent_audience() -> bool {
    unimplemented!("PORT-STUB r3 agent_audience")
}

// Comment: copied from harness.py L19887 (r3), so r4's host trim can run and be tested before the merge
pub static CLAUDE_TOOLS_DENY: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    let mut v = vec!["Read", "Edit", "Write", "NotebookEdit", "Glob", "Grep", "WebFetch", "WebSearch", "Agent", "Task", "TodoWrite", "TaskCreate", "TaskUpdate", "TaskList", "TaskGet", "TaskOutput", "TaskStop", "Skill", "ToolSearch", "Monitor", "CronCreate", "CronDelete", "CronList", "ScheduleWakeup", "RemoteTrigger", "PushNotification", "EnterPlanMode", "ExitPlanMode", "EnterWorktree", "ExitWorktree", "AskUserQuestion", "SendMessage", "ListAgents", "Workflow", "Artifact"];
    if cfg!(windows) {
        v.push("Bash");
    }
    v
});

fn sep_join(a: &str, b: &str) -> String {
    format!("{}{}{}", a, std::path::MAIN_SEPARATOR, b)
}

// Comment: copied from harness.py L19889-19901 (r3)
pub static HOST_TRIM: LazyLock<Value> = LazyLock::new(|| {
    let mut deny = vec![json!("mcp__*")];
    deny.extend(CLAUDE_TOOLS_DENY.iter().map(|s| json!(s)));
    json!({
        "claude-code": {"file": sep_join(".claude", "settings.local.json"),
                        "keys": {"env.ENABLE_TOOL_SEARCH": "true", "disableClaudeAiConnectors": true, "disableBundledSkills": true, "syncClaudeAiSkills": false, "syncClaudeAiPlugins": false},
                        "lists": {"permissions.deny": deny},
                        "says": "MCP tools and every built-in tool but the shell denied, so their definitions stay out of the context; claude.ai connectors and bundled or synced skills off; the emergency exit (unblock_auto_shell) takes the denies back"},
        "opencode": {"file": sep_join(".opencode", "opencode.json"), "keys": {"websearch": false},
                     "lists": {"policies": [{"action": "mcp.use", "resource": "*", "effect": "deny"}, {"action": "skill.use", "resource": "*", "effect": "deny"}, {"action": "browser", "resource": "*", "effect": "deny"}]},
                     "says": "web search and the browser catalog removed, MCP servers and skills denied by policy; plugins stay, since the Terminal-Only guard is one, and OpenCode's other built-in tools have no documented way out of the context"},
        "codex": {"file": sep_join(".codex", "config.toml"), "toml": true,
                  "says": "web search, view_image, multi-agent, update_plan and request_user_input tools off, and apps, plugins, bundled skills, skill instructions and the MCP servers of your Codex config; apply_patch has no documented switch, so it stays; Codex reads this file only in a project you trusted"}
    })
});

// Comment: copied from harness.py L19902-19905 (r3)
pub const HOST_TRIM_MARK: (&str, &str) = ("# >>> llm_harness host trim: LLM_HARNESS_HOST_TRIM=0 removes this block", "# <<< llm_harness host trim");
pub const CODEX_TOP: &[&str] = &["web_search = \"disabled\""];
pub const CODEX_LEAN: &[&str] = &["apps._default.enabled=false", "plugins._default.enabled=false", "skills.bundled.enabled=false", "skills.include_instructions=false", "features.view_image=false", "features.multi_agent=false", "tools.update_plan.enabled=false", "tools.experimental_request_user_input.enabled=false"];

pub(crate) use crate::engine::r1::stubs::{foot_session, gloss_due, solo_foreign_commits, solo_state, trust_key, trust_path};

// Comment: harness.py L7548 (r2); the session registry the footer reads
pub fn foot_reg() -> Value {
    unimplemented!("PORT-STUB r2 foot_reg")
}

// Comment: harness.py L7552 (r2); this chat's session record
pub fn foot_mine() -> Value {
    unimplemented!("PORT-STUB r2 foot_mine")
}

// Comment: harness.py L7556 (r2)
pub fn foot_state() -> Value {
    unimplemented!("PORT-STUB r2 foot_state")
}

// Comment: harness.py L7560 (r2)
pub fn advisor_territory(_rec: Option<&Value>) -> Vec<String> {
    unimplemented!("PORT-STUB r2 advisor_territory")
}

// Comment: harness.py L7602 (r2)
pub fn inbox_listening(_me: &str) -> bool {
    unimplemented!("PORT-STUB r2 inbox_listening")
}

// Comment: harness.py L7720 (r2)
pub fn inbox_woke_path(_me: &str) -> String {
    unimplemented!("PORT-STUB r2 inbox_woke_path")
}

// Comment: harness.py L7724 (r2); '' when the listener did not end
pub fn inbox_woke_take(_me: Option<&str>) -> String {
    unimplemented!("PORT-STUB r2 inbox_woke_take")
}

// Comment: harness.py L7891 (r2)
pub fn foot_contracts() -> Vec<Value> {
    unimplemented!("PORT-STUB r2 foot_contracts")
}

// Comment: harness.py L7896 (r2)
pub fn foot_advisor() -> Option<String> {
    unimplemented!("PORT-STUB r2 foot_advisor")
}

// Comment: harness.py L7901 (r2)
pub fn recent_milestones(_rec: &Value) -> Vec<Value> {
    unimplemented!("PORT-STUB r2 recent_milestones")
}

// Comment: harness.py L7406 (r2); (from, to, the wait) per reply owed
pub fn unanswered_reply_waits(_reg: &Value) -> Vec<(String, String, Value)> {
    unimplemented!("PORT-STUB r2 unanswered_reply_waits")
}

// Comment: harness.py L7431 (r2); (names in the circle, detail) per deadlock
pub fn find_deadlocks(_reg: &Value) -> Vec<(Vec<String>, Value)> {
    unimplemented!("PORT-STUB r2 find_deadlocks")
}

// Comment: harness.py L7225 (r2)
pub fn valid_link(_link: Option<&Value>) -> bool {
    unimplemented!("PORT-STUB r2 valid_link")
}

// Comment: harness.py L9102 (r2)
pub fn unsettled_clashes() -> Vec<Value> {
    unimplemented!("PORT-STUB r2 unsettled_clashes")
}

// Comment: harness.py L15776 (r3)
pub fn auto_on() -> bool {
    unimplemented!("PORT-STUB r3 auto_on")
}

// Comment: copied from harness.py L17764 (r3)
pub const LOOP_AT: i64 = 3;

// Comment: harness.py L18000 (r3); the trust record, None when untrusted
pub fn trust_for(_session: Option<&str>) -> Option<Value> {
    unimplemented!("PORT-STUB r3 trust_for")
}

// Comment: harness.py L19840 (r3); the Codex session id, '' when none
pub fn codex_hooks_off() -> String {
    unimplemented!("PORT-STUB r3 codex_hooks_off")
}

// Comment: harness.py L19854 (r3)
pub fn host_name() -> String {
    unimplemented!("PORT-STUB r3 host_name")
}


// Comment: harness.py L23410 (r4, not ported yet)
pub fn kb_hint_state() -> Value {
    unimplemented!("PORT-STUB r4 kb_hint_state")
}

// Comment: harness.py L24554 (r4, not ported yet)
pub fn install_source() -> String {
    unimplemented!("PORT-STUB r4 install_source")
}

// Comment: harness.py L16509 (r3)
pub fn session_roles(_rec: &Value, _reg: Option<&Value>, _name: Option<&str>) -> Vec<String> {
    unimplemented!("PORT-STUB r3 session_roles")
}

// Comment: harness.py L23097 (r4, not ported yet); (official tag -> kind, other name -> official tag)
pub fn tag_registry() -> (serde_json::Map<String, Value>, serde_json::Map<String, Value>) {
    unimplemented!("PORT-STUB r4 tag_registry")
}

pub(crate) use super::cases::l1_cases;

// Comment: copied from harness.py L22662 (r4, not ported yet)
pub const KB_FIELDS: &[&str] = &["tags", "symptom", "trap", "fix", "observed", "variables", "verified", "versions", "replaces", "obsolete"];

// Comment: harness.py L22671 (r4, not ported yet)
pub fn kb_entries(_folder: Option<&str>) -> Vec<Value> {
    unimplemented!("PORT-STUB r4 kb_entries")
}

pub(crate) use super::ctx_import::layer_skill_read;
pub(crate) use crate::engine::r1::stubs::home_dir;

// Comment: harness.py L22795 (r4, not ported yet)
pub fn kb_format_problems(_text: &str, _ids: Option<&[String]>, _strict: bool) -> Vec<String> {
    unimplemented!("PORT-STUB r4 kb_format_problems")
}

// Comment: harness.py L22963 (r4, not ported yet)
pub fn kb_inbox_dir() -> String {
    unimplemented!("PORT-STUB r4 kb_inbox_dir")
}

// Comment: harness.py L22921 (r4, not ported yet): the knowledge library read once per run; move this global there when that section is ported
pub static _KB_LIBRARY: std::sync::Mutex<Vec<Value>> = std::sync::Mutex::new(Vec::new());

// Comment: harness.py L23658 (r4, not ported yet); [0] is the approval
pub fn skill_state(_r: &Value) -> (Value, Value) {
    unimplemented!("PORT-STUB r4 skill_state")
}

// Comment: harness.py L23748 (r4, not ported yet); [0] is the list of skills found
pub fn skills_all() -> (Vec<Value>, Value) {
    unimplemented!("PORT-STUB r4 skills_all")
}

// Comment: harness.py L23796 (r4, not ported yet); where a tag came from -> its tags
pub fn skill_tags(_r: &Value) -> std::collections::BTreeMap<String, std::collections::BTreeSet<String>> {
    unimplemented!("PORT-STUB r4 skill_tags")
}

// Comment: harness.py L15785-L16000 (r3) globals the footer reads: L1_REFRESH is False, True or the reason string; PROOF_TITLE None or the script title
pub static L1_REFRESH: std::sync::Mutex<Value> = std::sync::Mutex::new(Value::Bool(false));
pub static PING_ONLY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub static PROOF_TITLE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

// Comment: harness.py L19466 (r3), copied so the footer compiles; drop at merge
pub const TRUST_FOOTER: &[&str] = &["TRUST NOT CARRIED OVER", "NOT TRUSTED", "CHECKPOINT", "TRUSTED BY THE USER"];

// Comment: harness.py L15790 (r3)
pub fn compact_max_turns() -> i64 {
    unimplemented!("PORT-STUB r3 compact_max_turns")
}

// Comment: harness.py L15798 (r3); (anchor, compact turns, host-hook compaction reason)
pub fn session_l1_anchor(_state: Option<&Value>, _rotate: bool, _bump_turn: bool, _pop_compacted: bool) -> (String, i64, String) {
    unimplemented!("PORT-STUB r3 session_l1_anchor")
}

// Comment: harness.py L15910 (r3)
pub fn restore_line(_anchor: &str) {
    unimplemented!("PORT-STUB r3 restore_line")
}

// Comment: harness.py L16003 (r3); (mode, host, known)
pub fn compact_mode_info() -> (String, String, bool) {
    unimplemented!("PORT-STUB r3 compact_mode_info")
}

// Comment: harness.py L16026 (r3); keyword arguments as (key, value), a Null value drops the key
pub fn proof_store(_kw: &[(&str, Value)]) {
    unimplemented!("PORT-STUB r3 proof_store")
}

// Comment: harness.py L16123 (r3)
pub fn steward_on() -> bool {
    unimplemented!("PORT-STUB r3 steward_on")
}

// Comment: harness.py L16151 (r3)
pub fn step_on() -> bool {
    unimplemented!("PORT-STUB r3 step_on")
}

// Comment: harness.py L16447 (r3); [(name, limits, definition)]
pub fn l1_roles(_rules_text: Option<&str>) -> Vec<(String, String, String)> {
    unimplemented!("PORT-STUB r3 l1_roles")
}

// Comment: harness.py L16664 (r3); lower-case tags like [l1-debug]
pub fn role_without(_role: &str, _roles: &[(String, String, String)]) -> std::collections::BTreeSet<String> {
    unimplemented!("PORT-STUB r3 role_without")
}

// Comment: harness.py L16705 (r3)
pub fn role_rule(_rec: &Value, _roles: &[(String, String, String)], _reg: Option<&Value>, _name: Option<&str>) -> String {
    unimplemented!("PORT-STUB r3 role_rule")
}

// Comment: harness.py L17803 (r3)
pub fn print_goal(_state: Option<&Value>) {
    unimplemented!("PORT-STUB r3 print_goal")
}

// Comment: harness.py L17848 (r3)
pub fn print_footer_notes(_hide_pinned: bool, _only_fired: bool) {
    unimplemented!("PORT-STUB r3 print_footer_notes")
}

// Comment: harness.py L23306 (r4, not ported yet); true when the session has tags
pub fn library_hint() -> bool {
    unimplemented!("PORT-STUB r4 library_hint")
}

// Comment: harness.py L23443 (r4, not ported yet)
pub fn kb_hint() {
    unimplemented!("PORT-STUB r4 kb_hint")
}

// Comment: harness.py L24712 (r4, not ported yet)
pub fn projects_path() -> String {
    unimplemented!("PORT-STUB r4 projects_path")
}

// Comment: harness.py L24728 (r4, not ported yet)
pub fn record_project(_path: &str) {
    unimplemented!("PORT-STUB r4 record_project")
}
