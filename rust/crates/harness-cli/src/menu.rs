// /llm_harness/rust/crates/harness-cli/src/menu.rs
//! The terminal menu (`--menu`, `--launch`, or no arguments at a terminal): one arrow-key menu over the action list
//! it shares with the web page (harness-desk `actions.rs`).

use crate::select::{Key, Pick, Row, Ui};
use harness_core::engine;
use harness_core::VERSION;
use harness_desk::actions::{self, Support};
use harness_desk::updater::{default_install_bin_path, run_self_update};
use harness_desk::web::{self, UiState};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const ROLES: &[(&str, &str)] = &[
    ("worker+advisor", "Does the work and answers for its design. The usual choice."),
    ("worker", "Edits files inside the scope it holds."),
    ("advisor", "Sets contracts and reviews; leaves the editing to workers."),
    ("leader", "Splits work between chats and merges it."),
    ("ba", "Looks at requirements and user flows."),
    ("architect", "Looks at structure and boundaries."),
    ("qa", "Looks for bugs and missing tests."),
    ("pm", "Looks at scope, order and progress."),
];

struct Menu<'a, R, W, F> {
    ui: Ui<'a, R, W>,
    ws: PathBuf,
    open_ui: F,
    quit: bool,
    /// Whether the running action printed something to read before the list comes back.
    paged: bool,
}

type Handler<'a, R, W, F> = fn(&mut Menu<'a, R, W, F>);

fn ago(ms: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    if ms == 0 {
        return String::new();
    }
    match now.saturating_sub(ms) / 60_000 {
        0 => "now".into(),
        m if m < 60 => format!("{m}m ago"),
        m if m < 48 * 60 => format!("{}h ago", m / 60),
        m => format!("{}d ago", m / 1440),
    }
}

fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// The chat trusted right now. The engine keeps the checkpoint without a session once trust is off, and the store then names it "trusted".
fn trusted(st: &UiState) -> Option<&str> {
    st.trust.active.as_ref().map(|t| t.session.as_str()).filter(|s| *s != "trusted")
}

fn same_folder(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().replace('\\', "/").trim_end_matches('/').to_lowercase();
    norm(a) == norm(b)
}

fn is_project(ws: &Path) -> bool {
    std::iter::once(".git").chain(harness_core::storage::MEMORY_DIRS).any(|d| ws.join(d).exists()) || web::registered_projects().iter().any(|(p, _)| same_folder(p, ws))
}

/// Run the menu over any streams. keys: None draws numbered lists answered by typed lines.
pub fn run_menu_with_io<R, W, F>(ws: &Path, input: &mut R, out: &mut W, keys: Option<Box<dyn FnMut() -> Key>>, open_ui: F) -> Result<(), String>
where
    R: BufRead,
    W: Write,
    F: FnMut(&Path) -> Result<(), String>,
{
    let ws = harness_core::storage::find_project_root(ws)
        .unwrap_or_else(|| std::path::absolute(ws).unwrap_or_else(|_| ws.to_path_buf()));
    let known = is_project(&ws);
    let mut m = Menu { ui: Ui { input, out, keys }, ws, open_ui, quit: false, paged: false };
    if known || m.switch_project() {
        m.top();
    }
    if m.ui.keys.is_some() {
        let _ = write!(m.ui.out, "\x1b[2J\x1b[H");
    }
    m.ui.out.flush().map_err(|e| e.to_string())
}

impl<'a, R: BufRead, W: Write, F: FnMut(&Path) -> Result<(), String>> Menu<'a, R, W, F> {
    fn page(&mut self, title: &str) {
        self.paged = true;
        self.ui.page(title);
    }

    fn pick(&mut self, title: &str, status: &str, rows: &[Row], start: usize) -> Option<usize> {
        match self.ui.choose(title, status, rows, start) {
            Pick::At(i) => Some(i),
            Pick::Back => None,
            Pick::Quit => {
                self.quit = true;
                None
            }
        }
    }

    fn tell<T, E: std::fmt::Display>(&mut self, done: &str, res: Result<T, E>) {
        self.paged = true;
        match res {
            Ok(_) => self.ui.say(&format!("  {done}")),
            Err(e) => self.ui.say(&format!("  Not done: {e}")),
        }
    }

    fn state(&self) -> UiState {
        web::build_ui_state(&self.ws)
    }

    /// Run part of the older engine in this project; it keeps its project in globals, so they are set first.
    fn with_engine(&mut self, f: impl FnOnce()) {
        let _ = self.ui.out.flush();
        engine::register_footer_rules();
        let err = engine::r4::workspace::enter_workspace(Some(&self.ws.to_string_lossy()));
        if err.is_empty() {
            f();
        } else {
            self.ui.say(&format!("  Not done: {err}"));
        }
    }

    fn command(&mut self, cli: fn(), flag: &str, words: &[&str]) {
        let words: Vec<String> = words.iter().map(|w| w.to_string()).collect();
        self.with_engine(|| engine::r4b::menus::run_cli_as(cli, flag, &words));
    }

    fn title(&self) -> String {
        self.ws.file_name().map_or_else(|| self.ws.display().to_string(), |n| n.to_string_lossy().into_owned())
    }

    fn note(st: &UiState, id: &str) -> String {
        let commits = st.trust.commits.len();
        let team = st.team_proposal.as_ref().is_some_and(|t| t.status == "pending");
        let count = |n: usize, one: &str| if n == 0 { String::new() } else { plural(n, one) };
        match id {
            "waiting" => {
                let n = st.waiting.len() + usize::from(commits > 0 && !st.waiting.iter().any(|w| w.command.starts_with("--trust review"))) + usize::from(team);
                if n == 0 { "nothing".into() } else { format!("{n} waiting") }
            }
            "desk" => count(st.waiting.len(), "request"),
            "trust-review" => count(commits, "commit"),
            "team" => if team { "1 proposal".into() } else { String::new() },
            "chats" | "sessions" => count(st.sessions.len(), "session"),
            "messages" => count(st.messages.iter().filter(|m| !m.acked).count(), "unread"),
            "notes" => count(st.notes.len(), "note"),
            "contracts" => count(st.contracts.iter().filter(|c| c.active).count(), "active"),
            "trust-start" | "trust-stop" => trusted(st).map_or(String::new(), |s| format!("now: {s}")),
            _ => String::new(),
        }
        .replace("unreads", "unread")
        .replace("actives", "active")
    }

    fn top(&mut self) {
        let mut at = 0;
        while !self.quit {
            let st = self.state();
            let tree = if st.dirty { format!("{} uncommitted", st.dirty_count) } else { "clean".into() };
            let trust = trusted(&st).map_or("trust off".into(), |s| format!("trusted: {s}"));
            let status = format!("{} ({tree}) | {trust}", if st.branch.is_empty() { "no git" } else { &st.branch });
            let rows: Vec<Row> = actions::TOP
                .iter()
                .map(|id| {
                    let (label, help) = actions::group(id).map(|g| (g.label, g.help)).or_else(|| actions::action(id).map(|a| (a.label, a.help))).unwrap_or((id, ""));
                    Row::new(label, Self::note(&st, id), help)
                })
                .collect();
            let title = self.title();
            let Some(i) = self.pick(&title, &status, &rows, at) else { return };
            at = i;
            match actions::group(actions::TOP[i]) {
                Some(g) => self.group(g),
                None => self.run(actions::TOP[i]),
            }
        }
    }

    fn group(&mut self, g: &actions::Group) {
        let list: Vec<_> = actions::ACTIONS.iter().filter(|a| a.group == g.id && a.terminal == Support::Yes).collect();
        let mut at = 0;
        while !self.quit {
            let st = self.state();
            let rows: Vec<Row> = list.iter().map(|a| Row::new(a.label, Self::note(&st, a.id), a.help)).collect();
            let title = format!("{} > {}", self.title(), g.label);
            let Some(i) = self.pick(&title, "", &rows, at) else { return };
            at = i;
            self.run(list[i].id);
        }
    }

    fn run(&mut self, id: &str) {
        self.paged = false;
        if let Some(f) = Self::handler(id) {
            f(self);
        }
        if self.paged && !self.quit {
            self.ui.pause();
        }
    }

    /// What each action does here; a test holds it to the action list.
    fn handler(id: &str) -> Option<Handler<'a, R, W, F>> {
        Some(match id {
            "desk" => Self::desk,
            "trust-review" => Self::trust_review,
            "team" => Self::team,
            "sessions" => Self::sessions,
            "unfinished" => Self::unfinished,
            "context" => Self::context,
            "message" => Self::message,
            "messages" => Self::messages,
            "session-new" => Self::session_new,
            "session-role" => Self::session_role,
            "session-scope" => Self::session_scope,
            "session-end" => Self::session_end,
            "new-chat" => Self::new_chat,
            "web-ui" => Self::web_ui,
            "status" => Self::status,
            "goal" => Self::goal,
            "notes" => Self::notes,
            "contracts" => Self::contracts,
            "tree" => Self::tree,
            "kb" => Self::kb,
            "trust-start" => Self::trust_start,
            "trust-stop" => Self::trust_stop,
            "allowlist" => Self::allowlist,
            "switches" => Self::switches,
            "more-switches" => Self::more_switches,
            "backup-reset" => Self::backup_reset,
            "project-switch" => |m| {
                m.switch_project();
            },
            "project-add" => |m| {
                m.add_project();
            },
            "update" => Self::update,
            "upgrade-deps" => Self::upgrade_deps,
            "hooks" => Self::hooks,
            "tools" => Self::tools,
            "export" => Self::export,
            "paste" => Self::paste,
            "web-stop" => Self::web_stop,
            _ => return None,
        })
    }

    fn desk(&mut self) {
        self.page("Requests from chats");
        let ws = self.ws.clone();
        let res = harness_desk::queue::process_pending_desk_with_io(&ws, self.ui.input, self.ui.out, |item| web::run_desk_script_or_cmd(&ws, item));
        if let Err(e) = res {
            self.ui.say(&format!("  Not done: {e}"));
        }
    }

    fn trust_review(&mut self) {
        self.page("Trusted work");
        if let Err(e) = harness_desk::trust::run_trust_review_with_io(&self.ws, self.ui.input, self.ui.out) {
            self.ui.say(&format!("  Not done: {e}"));
        }
    }

    fn team(&mut self) {
        self.page("Team proposal");
        let text = web::format_team_preview(&self.ws);
        self.ui.say(text.trim_end());
        if !web::load_team_proposal(&self.ws).is_some_and(|t| t.status == "pending") {
            return;
        }
        let ans = self.ui.ask("a = approve, l = approve and open the worktrees, r = reject, Enter = decide later: ").unwrap_or_default().to_lowercase();
        match ans.as_str() {
            "a" | "l" => match web::approve_team_proposal_with_launch(&self.ws, ans == "l") {
                Ok((_, done)) => self.ui.say(&format!("  Approved. {}", done.join("; "))),
                Err(e) => self.ui.say(&format!("  Not done: {e}")),
            },
            "r" => {
                let res = web::reject_team_proposal(&self.ws);
                self.tell("Rejected.", res);
            }
            _ => self.ui.say("  Still waiting."),
        }
    }

    fn session_rows(st: &UiState) -> Vec<Row> {
        st.sessions
            .iter()
            .map(|s| {
                let aim = if s.aim.is_empty() { &s.brief } else { &s.aim };
                let files = if s.scope_paths.is_empty() { "holds no files".into() } else { format!("holds {}", s.scope_paths.join(", ")) };
                Row::new(&s.name, format!("{} | {} | {}", s.status, s.roles.join("+"), ago(s.last_active_ms)), format!("{}. {files}", if aim.is_empty() { "no aim" } else { aim }))
            })
            .collect()
    }

    fn pick_session(&mut self, title: &str) -> Option<String> {
        let st = self.state();
        if st.sessions.is_empty() {
            self.page(title);
            self.ui.say("  No sessions in this project yet.");
            return None;
        }
        let i = self.pick(title, "", &Self::session_rows(&st), 0)?;
        Some(st.sessions[i].name.clone())
    }

    fn sessions(&mut self) {
        let Some(name) = self.pick_session("Sessions") else { return };
        let st = self.state();
        let Some(s) = st.sessions.iter().find(|s| s.name == name) else { return };
        self.page(&s.name);
        let list = |v: &[String]| if v.is_empty() { "none".to_string() } else { v.join(", ") };
        for (k, v) in [
            ("Aim", s.aim.clone()),
            ("Brief", s.brief.clone()),
            ("State", s.status.clone()),
            ("Role", s.roles.join("+")),
            ("Holds", list(&s.scope_paths)),
            ("Changed", list(&s.dirty_files)),
            ("App", s.host.clone()),
            ("Chat", s.chat_link.clone()),
            ("Last", format!("{} {}", s.last_script, ago(s.last_active_ms))),
        ] {
            if !v.trim().is_empty() {
                self.ui.say(&format!("  {k:<8} {v}"));
            }
        }
    }

    fn unfinished(&mut self) {
        self.page("Unfinished work");
        self.with_engine(|| {
            engine::r4b::menus::menu_unfinished();
        });
    }

    fn context(&mut self) {
        let Some(name) = self.pick_session("What does which chat remember?") else { return };
        let mut what = String::new();
        loop {
            self.page(&format!("What {name} remembers"));
            self.with_engine(|| engine::r3::ctxview::print_held(&what, &name));
            let Some(next) = self.ui.ask_text("kind or piece to open (Enter goes back)") else { return };
            what = next;
        }
    }

    fn message(&mut self) {
        let Some(to) = self.pick_session("Message which chat?") else { return };
        self.page(&format!("Message {to}"));
        if let Some(text) = self.ui.ask_text("message") {
            let res = web::send_merged_message(&self.ws, "you", &to, &text);
            self.tell("Sent. The chat sees it at its next step.", res);
        }
    }

    fn messages(&mut self) {
        while !self.quit {
            let st = self.state();
            let open: Vec<_> = st.messages.iter().filter(|m| !m.acked).collect();
            if open.is_empty() {
                self.page("Messages");
                self.ui.say("  No unread messages.");
                return;
            }
            let rows: Vec<Row> = open.iter().map(|m| Row::new(format!("{} > {}", m.from, m.to), &m.id, &m.body)).collect();
            let Some(i) = self.pick("Messages", "", &rows, 0) else { return };
            let id = open[i].id.clone();
            self.page(&format!("{} to {}", open[i].from, open[i].to));
            self.ui.say(&open[i].body);
            match self.ui.ask("\nr = mark as read, d = delete, Enter = leave it: ").unwrap_or_default().to_lowercase().as_str() {
                "r" => {
                    let res = web::ack_merged_message(&self.ws, &id);
                    self.tell("Marked as read.", res);
                }
                "d" => {
                    let res = web::delete_merged_message(&self.ws, &id);
                    self.tell("Deleted.", res);
                }
                _ => return self.paged = false,
            }
        }
    }

    fn pick_role(&mut self, title: &str) -> Option<&'static str> {
        let rows: Vec<Row> = ROLES.iter().map(|(r, h)| Row::new(*r, "", *h)).collect();
        self.pick(title, "", &rows, 0).map(|i| ROLES[i].0)
    }

    fn session_new(&mut self) {
        let Some(role) = self.pick_role("Role of the new session") else { return };
        self.page("Prepare a session");
        let Some(name) = self.ui.ask_text("short name, such as login-fix") else { return };
        let Some(aim) = self.ui.ask_text("what it should achieve") else { return };
        let brief = self.ui.ask("anything the chat should know (Enter for nothing): ").unwrap_or_default();
        let req = web::CreateSessionRequest { name, aim, brief, role: role.into(), parent: String::new() };
        let res = web::create_unclaimed_session(&self.ws, req);
        self.tell("Ready. Use 'Start a new chat' and tell the chat this session's name.", res);
    }

    fn session_role(&mut self) {
        let Some(name) = self.pick_session("Whose role?") else { return };
        let Some(role) = self.pick_role(&format!("Role of {name}")) else { return };
        self.page(&name);
        let res = web::set_session_role(&self.ws, &name, role);
        self.tell(&format!("Role is now {role}."), res);
    }

    fn session_scope(&mut self) {
        let Some(name) = self.pick_session("Whose files?") else { return };
        let held = self.state().sessions.into_iter().find(|s| s.name == name).map(|s| s.scope_paths).unwrap_or_default();
        self.page(&format!("Files {name} holds"));
        self.ui.say(&format!("  now: {}", if held.is_empty() { "none".into() } else { held.join(", ") }));
        let Some(ans) = self.ui.ask_text("new list, separated by commas; - releases them all") else { return };
        if ans == "-" {
            if self.ui.confirm("Release them all?") {
                let res = web::set_session_scope(&self.ws, &name, "", &[]);
                self.tell("Released.", res);
            }
            return;
        }
        let Some(aim) = self.ui.ask_text("what for") else { return };
        let paths: Vec<String> = ans.split(',').map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect();
        let res = web::set_session_scope(&self.ws, &name, &aim, &paths);
        self.tell("Set.", res);
    }

    fn session_end(&mut self) {
        let Some(name) = self.pick_session("End which session?") else { return };
        self.page(&format!("End {name}"));
        if self.ui.confirm(&format!("End {name} for good?")) {
            let res = web::end_session_clean(&self.ws, &name).map_err(|(_, e)| e);
            self.tell("Ended.", res);
        }
    }

    fn new_chat(&mut self) {
        self.page("Paste this into a new chat");
        self.with_engine(|| engine::r4b::menus::menu_handshake(if cfg!(windows) { "powershell" } else { "bash" }));
    }

    fn web_ui(&mut self) {
        self.page("Web UI");
        self.ui.say("  Starting the page and opening your browser...");
        let _ = self.ui.out.flush();
        let ws = self.ws.clone();
        let res = (self.open_ui)(&ws);
        self.tell("It runs in the background: you can go on here or close this window. Harness > Stop the web UI ends it.", res);
    }

    fn web_stop(&mut self) {
        self.page("Stop the web UI");
        match harness_desk::one_server::stop_running() {
            Ok(false) => self.ui.say("  No web page server is running."),
            res => self.tell("Stopped. Pages still open in the browser show Offline.", res),
        }
    }

    fn status(&mut self) {
        let st = self.state();
        self.page("Status");
        let left = st.trust.active.as_ref().map_or(String::new(), |t| format!(", {} on {} to review", plural(st.trust.commits.len(), "commit"), t.branch));
        let trust = format!("{}{left}", trusted(&st).unwrap_or("off"));
        for (k, v) in [
            ("Goal", if st.goal.is_empty() { "not set".into() } else { st.goal.clone() }),
            ("Folder", self.ws.display().to_string()),
            ("Branch", if st.branch.is_empty() { "no git".into() } else { st.branch.clone() }),
            ("Changes", if st.dirty { plural(st.dirty_count, "uncommitted file") } else { "none".into() }),
            ("Trust", trust),
            ("Waiting", Self::note(&st, "waiting")),
            ("Sessions", st.sessions.len().to_string()),
            ("Harness", format!("v{VERSION}")),
        ] {
            self.ui.say(&format!("  {k:<9} {v}"));
        }
    }

    fn goal(&mut self) {
        let now = self.state().goal;
        self.page("Goal");
        self.ui.say(&format!("  now: {}", if now.is_empty() { "not set" } else { &now }));
        if let Some(goal) = self.ui.ask_text("new goal") {
            let res = web::update_ui_settings(&self.ws, web::UpdateSettingsRequest { goal: Some(goal), ..Default::default() });
            self.tell("Saved.", res);
        }
    }

    fn notes(&mut self) {
        while !self.quit {
            let st = self.state();
            let mut rows = vec![Row::new("Add a note", "", "Write a new note. Every chat in this project is given it.")];
            rows.extend(st.notes.iter().map(|n| Row::new(&n.id, &n.brief, &n.body)));
            let Some(i) = self.pick("Notes", "", &rows, 0) else { return };
            if i == 0 {
                self.page("Add a note");
                if let Some(text) = self.ui.ask_text("note") {
                    let res = web::add_note_preserving_format(&self.ws, "", &text);
                    self.tell("Added.", res);
                }
                return;
            }
            let id = st.notes[i - 1].id.clone();
            self.page(&id);
            self.ui.say(&st.notes[i - 1].body);
            match self.ui.ask("\ne = write it anew, d = delete, Enter = back: ").unwrap_or_default().to_lowercase().as_str() {
                "e" => {
                    if let Some(text) = self.ui.ask_text("new text") {
                        let res = web::edit_note_preserving_format(&self.ws, &id, &text);
                        self.tell("Saved.", res);
                    }
                    return;
                }
                "d" => {
                    if self.ui.confirm(&format!("Delete {id}?")) {
                        let res = web::remove_note_preserving_format(&self.ws, &id);
                        self.tell("Deleted.", res);
                    }
                    return;
                }
                _ => self.paged = false,
            }
        }
    }

    fn contracts(&mut self) {
        let st = self.state();
        let active: Vec<_> = st.contracts.iter().filter(|c| c.active).collect();
        let mut rows = vec![Row::new("Add a contract", "", "Set a rule that binds every chat working on certain files.")];
        rows.extend(active.iter().map(|c| Row::new(&c.id, c.paths.join(", "), &c.body)));
        let Some(i) = self.pick("Contracts", "", &rows, 0) else { return };
        if i == 0 {
            self.page("Add a contract");
            let Some(paths) = self.ui.ask_text("files it covers, such as src/api/**") else { return };
            let Some(body) = self.ui.ask_text("the rule") else { return };
            let res = web::add_standing_contract(&self.ws, "", &paths, &body);
            self.tell("Added.", res);
            return;
        }
        let c = active[i - 1];
        self.page(&format!("{} by {}", c.id, c.advisor));
        self.ui.say(&format!("{}\n\n{}", c.paths.join(", "), c.body));
        if self.ui.confirm("\nClose this contract?") {
            let res = web::close_contract_any(&self.ws, &c.id);
            self.tell("Closed.", res);
        }
    }

    fn tree(&mut self) {
        self.page("Architecture tree");
        match harness_tree::check::check_tree(&self.ws, "/docs/trees/tree_master.txt") {
            Ok(r) => {
                for (what, list) in [("in the tree but not on disk", &r.missing_on_disk), ("on disk but not in the tree", &r.undocumented)] {
                    self.ui.say(&format!("  {} {what}", list.len()));
                    for p in list.iter().take(20) {
                        self.ui.say(&format!("    {p}"));
                    }
                }
                self.ui.say(&format!("  {} badly formatted", plural(r.non_canonical_lines, "line")));
            }
            Err(e) => self.ui.say(&format!("  Not done: {e}")),
        }
    }

    fn kb(&mut self) {
        self.page("Search knowledge");
        let Some(q) = self.ui.ask_text("technology or symptom") else { return };
        match harness_rules::kb::search_kb(&web::knowledge_dir(&self.ws), &q) {
            Ok(hits) => {
                self.ui.say(&format!("  {} found", hits.len()));
                for h in hits.iter().take(20) {
                    self.ui.say(&format!("\n  {} ({})\n    {}", h.id, h.technology, h.fields.get("fix").map_or("", |s| s.as_str())));
                }
            }
            Err(e) => self.ui.say(&format!("  Not done: {e}")),
        }
    }

    fn trust_start(&mut self) {
        let Some(name) = self.pick_session("Trust which chat?") else { return };
        self.page(&format!("Trust {name}"));
        self.ui.say("  It will edit and commit on a branch of its own until you switch trust off.");
        let Some(hours) = self.ui.ask("for how many hours (Enter = no end time): ") else { return };
        let fit = engine::r3::trustui::sandbox_hint(Some(&self.ws.to_string_lossy())).0;
        let ask = match &fit {
            Some(f) => format!("Docker image its commands run in (Enter = {f}, n = no sandbox): "),
            None => "Docker image its commands run in (Enter = no sandbox): ".into(),
        };
        let Some(image) = self.ui.ask(&ask) else { return };
        if !self.ui.confirm(&format!("Trust {name}?")) {
            return;
        }
        let mut words = vec![name.as_str()];
        if !hours.is_empty() {
            words.push(&hours);
        }
        match image.to_lowercase().as_str() {
            "n" | "no" => words.push("--no-sandbox"),
            "" if fit.is_none() => words.push("--no-sandbox"),
            "" => {}
            _ => words.extend(["--sandbox", image.as_str()]),
        }
        self.command(engine::r3::trustcli::trust_cli, "--trust", &words);
    }

    fn trust_stop(&mut self) {
        self.page("Turn trust off");
        if self.ui.confirm("Turn trust off?") {
            self.command(engine::r3::trustcli::trust_cli, "--trust", &["off"]);
        }
    }

    fn allowlist(&mut self) {
        let rows = [
            Row::new("See the list", "", "The programs chats may run here without asking you."),
            Row::new("Allow a program", "", "Add one program, with the arguments it may be given."),
            Row::new("Clear the list", "", "Remove every program you allowed here."),
        ];
        let Some(i) = self.pick("Programs chats may run", "", &rows, 0) else { return };
        self.page(&rows[i].label);
        let cli = engine::r3::trustcli::agent_allow_cli;
        match i {
            0 => self.command(cli, "--agent-allow", &["list"]),
            1 => {
                let Some(exe) = self.ui.ask_text("program, such as pytest") else { return };
                let Some(args) = self.ui.ask("arguments it may get, * matches anything (Enter = none): ") else { return };
                let words = if args.is_empty() { vec![exe.as_str()] } else { vec![exe.as_str(), args.as_str()] };
                self.command(cli, "--agent-allow", &words);
            }
            _ => {
                if self.ui.confirm("Clear the whole list?") {
                    self.command(cli, "--agent-allow", &["clear"]);
                }
            }
        }
    }

    fn switches(&mut self) {
        let mut at = 0;
        while !self.quit {
            let s = self.state().settings;
            let rows = [
                Row::new("Work mode", &s.work_mode, "one-machine: just you, on this computer only, so no routine GitHub checks. solo: just you, on several computers. collab: others push here too, so the harness checks for their work more often. Enter changes it."),
                Row::new("Carry sessions", &s.portable_sessions, "on: sessions travel with the repository to your other computers. redact: without private details. off: they stay here. Enter changes it."),
                Row::new("Backlog rule", if s.steward { "on" } else { "off" }, "Chats keep docs/backlog.md and review their own work. Always on while that file exists. Enter changes it."),
            ];
            let Some(i) = self.pick("Project settings", "", &rows, at) else { return };
            at = i;
            let mut req = web::UpdateSettingsRequest::default();
            match i {
                0 => req.work_mode = Some(harness_core::session::WorkMode::from_word(&s.work_mode).map_or(harness_core::session::WorkMode::OneMachine, |m| m.next()).word().into()),
                1 => req.portable_sessions = Some(match s.portable_sessions.as_str() { "on" => "redact", "redact" => "off", _ => "on" }.into()),
                _ => req.steward = Some(!s.steward),
            }
            if let Err(e) = web::update_ui_settings(&self.ws, req) {
                self.tell::<(), _>("", Err(e));
                return;
            }
        }
    }

    fn more_switches(&mut self) {
        use engine::r3::{glossary, swarmlife, switches};
        let list: [(&str, &str, &str, fn(), fn() -> bool); 4] = [
            ("Rule compaction", "--compact", "Chats are shown the standing rules once, then only what changed.", switches::compact_cli, switches::compact_on),
            ("AUTO line", "--auto", "Shows the AUTO status line in each run.", switches::auto_cli, glossary::auto_on),
            ("Step mode", "--step", "A chat stops after each request instead of going on through the backlog.", switches::step_cli, switches::step_on),
            ("Experimental context", "--experimental-context", "For every project here: long outputs are kept under the app's limit and read on with @MORE.", engine::r2::experimental_context_cli, engine::r2::experimental_context),
        ];
        let mut at = 0;
        while !self.quit {
            let (mut on, mut surgery, mut proj_pace, mut glob_pace) = (Vec::new(), String::new(), None, String::new());
            self.with_engine(|| {
                on = list.iter().map(|s| s.4()).collect();
                surgery = swarmlife::session_surgery();
                proj_pace = switches::project_pace_override();
                glob_pace = switches::global_pace_level();
            });
            if on.is_empty() {
                self.paged = true;
                return;
            }
            let mut rows: Vec<Row> = list.iter().zip(&on).map(|(s, on)| Row::new(s.0, if *on { "on" } else { "off" }, format!("{} Enter changes it.", s.2))).collect();
            let proj_lbl = match &proj_pace {
                Some(p) => p.clone(),
                None => format!("default ({glob_pace})"),
            };
            rows.push(Row::new("Pace (this project)", &proj_lbl, "Project pace override: default (inherits global), autonomous, milestone, or step. Enter cycles it."));
            rows.push(Row::new("Pace (global default)", &glob_pace, "Global default pace across all projects on this machine: autonomous (default), milestone, or step. Enter cycles it."));
            rows.push(Row::new("Session surgery", &surgery, "For every project here. shadow only measures; on trims the session of a swarm worker that is woken again. Enter changes it."));
            let Some(i) = self.pick("Advanced switches", "", &rows, at) else { return };
            at = i;
            if let Some(s) = list.get(i) {
                self.command(s.3, s.1, &[if on[i] { "off" } else { "on" }]);
            } else if i == list.len() {
                let next = match proj_pace.as_deref() {
                    None => "autonomous",
                    Some("autonomous") => "milestone",
                    Some("milestone") => "step",
                    _ => "default",
                };
                self.command(switches::pace_cli, "--pace", &[next]);
            } else if i == list.len() + 1 {
                let next = match glob_pace.as_str() {
                    "autonomous" => "milestone",
                    "milestone" => "step",
                    _ => "autonomous",
                };
                self.command(switches::pace_cli, "--pace", &[next, "--global"]);
            } else {
                self.command(swarmlife::session_surgery_cli, "--session-surgery", &[match surgery.as_str() { "off" => "shadow", "shadow" => "on", _ => "off" }]);
            }
        }
    }

    fn backup_reset(&mut self) {
        use harness_core::maintenance;
        let rows = [
            Row::new("Backup project & harness", "", "Snapshot this project's memory/state and global harness settings into ~/.llm_harness/.backups/."),
            Row::new("Backup this project only", "", "Snapshot .terminal-only/ and local runtime state for this project."),
            Row::new("Restore from a backup", "", "Restore a project or harness snapshot from a backup folder path."),
            Row::new("Reset project runtime state", "", "Backs up first, then clears local sessions, locks and desk queue while keeping .terminal-only/."),
            Row::new("Reset project completely", "", "Backs up first, then removes local runtime state and .terminal-only/ (leaves code and git untouched)."),
            Row::new("Reset global harness state", "", "Backs up first, then clears global trust, pace, desk and project list (keeps binaries, rules and knowledge)."),
            Row::new("Disconnect AI apps (uninstall hooks)", "", "Removes Terminal-Only hooks from Claude Code, Codex, Antigravity and OpenCode; keeps binaries and all project states untouched."),
            Row::new("Uninstall Terminal-Only", "", "Disconnects all AI hooks, saves a final settings backup, and removes ~/.llm_harness/. Does NOT touch your project repositories or .terminal-only/ states."),
        ];
        let Some(i) = self.pick("Backup, reset & uninstall", "", &rows, 0) else { return };
        self.page(&rows[i].label);
        let backups = maintenance::default_backups_dir();
        let stamp = maintenance::now_stamp();
        match i {
            0 => {
                let r1 = maintenance::backup_project(&self.ws, &backups, &stamp);
                let r2 = maintenance::backup_harness(&maintenance::harness_home_dir(), &backups, &stamp);
                match (r1, r2) {
                    (Ok(p1), Ok(p2)) => {
                        self.ui.say(&format!("  Project backup: {}", p1.display()));
                        self.ui.say(&format!("  Harness backup: {}", p2.display()));
                    }
                    (Err(e), _) | (_, Err(e)) => self.ui.say(&format!("  Not done: {e}")),
                }
            }
            1 => match maintenance::backup_project(&self.ws, &backups, &stamp) {
                Ok(p) => self.ui.say(&format!("  Project backup: {}", p.display())),
                Err(e) => self.ui.say(&format!("  Not done: {e}")),
            },
            2 => {
                let Some(dir) = self.ui.ask_text("backup folder path") else { return };
                match maintenance::restore_backup(Path::new(&dir)) {
                    Ok(msg) => self.ui.say(&format!("  Restored: {msg}")),
                    Err(e) => self.ui.say(&format!("  Not done: {e}")),
                }
            }
            3 => {
                if self.ui.confirm("Back up and reset local runtime state for this project (keeps .terminal-only/)?") {
                    match maintenance::reset_project(&self.ws, &backups, false, &stamp) {
                        Ok((bk, rem)) => {
                            self.ui.say(&format!("  Backup saved: {}", bk.display()));
                            self.ui.say(&format!("  Cleared {} path(s).", rem.len()));
                        }
                        Err(e) => self.ui.say(&format!("  Not done: {e}")),
                    }
                }
            }
            4 => {
                if self.ui.confirm("Back up and completely remove .terminal-only/ and runtime state for this project?") {
                    match maintenance::reset_project(&self.ws, &backups, true, &stamp) {
                        Ok((bk, rem)) => {
                            self.ui.say(&format!("  Backup saved: {}", bk.display()));
                            self.ui.say(&format!("  Removed {} path(s).", rem.len()));
                        }
                        Err(e) => self.ui.say(&format!("  Not done: {e}")),
                    }
                }
            }
            5 => {
                if self.ui.confirm("Back up and reset global harness runtime state (keeps binaries, rules and knowledge)?") {
                    match maintenance::reset_harness(&maintenance::harness_home_dir(), &backups, &stamp) {
                        Ok((bk, rem)) => {
                            self.ui.say(&format!("  Backup saved: {}", bk.display()));
                            self.ui.say(&format!("  Cleared {} item(s).", rem.len()));
                        }
                        Err(e) => self.ui.say(&format!("  Not done: {e}")),
                    }
                }
            }
            6 => {
                if self.ui.confirm("Disconnect Terminal-Only hooks from Claude Code, Codex, Antigravity and OpenCode (keeps binaries and all project states)?") {
                    for line in maintenance::uninstall_hooks(&maintenance::harness_home_dir(), None) {
                        self.ui.say(&format!("  {line}"));
                    }
                    self.ui.say("  Project repositories and .terminal-only/ states were NOT touched.");
                }
            }
            _ => {
                if self.ui.confirm("Uninstall Terminal-Only from ~/.llm_harness/ and disconnect all AI hooks? Your project repositories and .terminal-only/ project states will NOT be touched.") {
                    let bk_parent = std::env::temp_dir().join("terminal-only-uninstall-backups");
                    match maintenance::uninstall_all(&maintenance::harness_home_dir(), &bk_parent, None, &stamp) {
                        Ok((bk, notes, partial)) => {
                            for line in notes {
                                self.ui.say(&format!("  {line}"));
                            }
                            self.ui.say(&format!("  Final settings backup: {}", bk.display()));
                            if partial {
                                self.ui.say("  Close this terminal and delete ~/.llm_harness/ to finish removing the running binary.");
                            } else {
                                self.ui.say("  Removed ~/.llm_harness/.");
                            }
                            self.ui.say("  Your project repositories and .terminal-only/ project states were NOT touched.");
                        }
                        Err(e) => self.ui.say(&format!("  Not done: {e}")),
                    }
                }
            }
        }
    }

    /// Pick a project this computer knows, or add one. -> whether a project is open now.
    fn switch_project(&mut self) -> bool {
        let known = web::registered_projects();
        let mut rows: Vec<Row> = known
            .iter()
            .map(|(p, used)| Row::new(p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned()), ago((*used * 1000.0) as u64), p.display().to_string()))
            .collect();
        rows.push(Row::new("Add a project", "", "Set up another folder for the harness."));
        while !self.quit {
            let Some(i) = self.pick("Projects", "", &rows, 0) else { return false };
            let Some((path, _)) = known.get(i) else { return self.add_project() };
            if path.is_dir() {
                self.ws = path.clone();
                return true;
            }
            self.ui.page("Projects");
            self.ui.say(&format!("  {} cannot be reached right now.", path.display()));
            self.ui.pause();
        }
        false
    }

    fn add_project(&mut self) -> bool {
        self.page("Add a project");
        let how = if cfg!(windows) { "folder (Enter opens a folder window): " } else { "folder: " };
        let Some(typed) = self.ui.ask(how) else { return false };
        let mut path = typed.trim_matches(|c| c == '"' || c == '\'').to_string();
        if path.is_empty() && cfg!(windows) {
            path = web::pick_workspace_folder().ok().flatten().unwrap_or_default();
        }
        if path.is_empty() {
            return false;
        }
        let goal = self.ui.ask("goal of the project (Enter to set it later): ").unwrap_or_default();
        match web::init_workspace_project(&path, Some(goal.as_str()).filter(|g| !g.is_empty()), true) {
            Ok(_) => {
                self.ws = std::path::absolute(&path).unwrap_or_else(|_| PathBuf::from(&path));
                self.ui.say("  Ready.");
                true
            }
            Err(e) => {
                self.ui.say(&format!("  Not done: {e}"));
                false
            }
        }
    }

    fn update(&mut self) {
        self.page("Update the harness");
        if !self.ui.confirm("Download the latest release and replace the installed program?") {
            return;
        }
        match default_install_bin_path().and_then(|dst| run_self_update("Vipxpert/Terminal-Only", &dst, None, false)) {
            Ok(m) => self.ui.say(&format!("  {m}")),
            Err(e) => self.ui.say(&format!("  Not done: {e}")),
        }
    }

    fn upgrade_deps(&mut self) {
        let mut at = 0;
        while !self.quit {
            let cbm_ver = detect_cbm_version();
            let rust_ver = detect_cmd_version("rustc", &["--version"]);
            let docker_ver = detect_cmd_version("docker", &["--version"]);
            let git_ver = detect_cmd_version("git", &["--version"]);
            let py_ver = detect_cmd_version("python", &["--version"]).or_else(|| detect_cmd_version("python3", &["--version"]));
            let rows = vec![
                Row::new("Codebase Memory (CBM)", cbm_ver.clone().unwrap_or_else(|| "not installed".into()), "Checks latest GitHub release first; upgrades only if a newer version is available."),
                Row::new("Rust (cargo / rustup)", rust_ver.clone().unwrap_or_else(|| "not installed (Docker fallback)".into()), "Runs 'rustup update' if rustup is installed, or shows how to install Rust."),
                Row::new("Docker", docker_ver.clone().unwrap_or_else(|| "not installed".into()), "Checks Docker daemon status and offers to upgrade Docker Desktop."),
                Row::new("Git", git_ver.clone().unwrap_or_else(|| "not installed".into()), "Checks Git version and offers to upgrade Git."),
                Row::new("Python", py_ver.clone().unwrap_or_else(|| "not installed".into()), "Shows detected Python version (used only for legacy reference tests)."),
            ];
            let title = format!("{} > Upgrade dependencies", self.title());
            let Some(i) = self.pick(&title, "Select a dependency to check or upgrade", &rows, at) else { return };
            at = i;
            match i {
                0 => {
                    self.page("Codebase Memory (CBM)");
                    self.ui.say(&format!("  Installed: {}", cbm_ver.as_deref().unwrap_or("not installed")));
                    self.ui.say("  Checking GitHub releases/latest...");
                    let _ = self.ui.out.flush();
                    match fetch_cbm_latest_version() {
                        Ok(latest) => {
                            let need = match cbm_ver.as_deref() {
                                Some(cur) => semver_gt(&latest, cur),
                                None => true,
                            };
                            if !need {
                                self.ui.say(&format!("  Already up to date (latest: {latest}). No upgrade needed."));
                            } else {
                                let msg = match cbm_ver.as_deref() {
                                    Some(cur) => format!("Upgrade CBM from {cur} to {latest}?"),
                                    None => format!("Install CBM {latest}?"),
                                };
                                if self.ui.confirm(&msg) {
                                    match upgrade_cbm_latest(&self.ws) {
                                        Ok(lines) => lines.iter().for_each(|l| self.ui.say(&format!("  {l}"))),
                                        Err(e) => self.ui.say(&format!("  Not done: {e}")),
                                    }
                                }
                            }
                        }
                        Err(e) => self.ui.say(&format!("  Could not check GitHub latest release: {e}")),
                    }
                    self.ui.pause();
                }
                1 => {
                    self.page("Rust (cargo / rustup)");
                    self.ui.say(&format!("  Installed: {}", rust_ver.as_deref().unwrap_or("not installed")));
                    if detect_cmd_version("rustup", &["--version"]).is_some() {
                        if self.ui.confirm("Run 'rustup update' now?") {
                            let _ = Command::new("rustup").arg("update").status();
                        }
                    } else {
                        self.ui.say("  rustup not found on PATH (Terminal-Only falls back to Docker for Rust builds).");
                        self.ui.say("  Install Rust from https://rustup.rs");
                    }
                    self.ui.pause();
                }
                2 => {
                    self.page("Docker");
                    self.ui.say(&format!("  Installed: {}", docker_ver.as_deref().unwrap_or("not installed")));
                    let daemon = detect_cmd_version("docker", &["info", "--format", "daemon {{.ServerVersion}}"]);
                    self.ui.say(&format!("  Status: {}", daemon.as_deref().unwrap_or("daemon not running or unreachable")));
                    #[cfg(windows)]
                    if docker_ver.is_some() && self.ui.confirm("Run 'winget upgrade Docker.DockerDesktop'?") {
                        let _ = Command::new("winget").args(["upgrade", "Docker.DockerDesktop"]).status();
                    }
                    #[cfg(not(windows))]
                    self.ui.say("  Upgrade Docker through your OS package manager or Docker Desktop.");
                    self.ui.pause();
                }
                3 => {
                    self.page("Git");
                    self.ui.say(&format!("  Installed: {}", git_ver.as_deref().unwrap_or("not installed")));
                    #[cfg(windows)]
                    if git_ver.is_some() && self.ui.confirm("Run 'git update-git-for-windows'?") {
                        let _ = Command::new("git").arg("update-git-for-windows").status();
                    }
                    #[cfg(not(windows))]
                    self.ui.say("  Upgrade Git through your OS package manager.");
                    self.ui.pause();
                }
                _ => {
                    self.page("Python");
                    self.ui.say(&format!("  Installed: {}", py_ver.as_deref().unwrap_or("not installed")));
                    self.ui.say("  Terminal-Only now runs natively in Rust; Python is only used for legacy tests.");
                    self.ui.pause();
                }
            }
        }
    }

    fn hooks(&mut self) {
        let home = user_home_dir();
        let mut at = 0;
        while !self.quit {
            let (ag_st, ag_help) = harness_desk::hooks::host_hook_status(&home, "antigravity");
            let (cc_st, cc_help) = harness_desk::hooks::host_hook_status(&home, "claude-code");
            let rows = vec![
                Row::new("Antigravity", ag_st, ag_help),
                Row::new("Claude Code", cc_st, cc_help),
                Row::new("Install / refresh all", "2 platforms", "Installs or refreshes native Rust hooks for both Antigravity and Claude Code."),
            ];
            let title = format!("{} > Connect AI apps", self.title());
            let Some(i) = self.pick(&title, "Navigate platforms to view hook status or install", &rows, at) else { return };
            at = i;
            let bin = default_install_bin_path().map(|p| p.display().to_string());
            let Ok(bin) = bin else {
                self.page("Connect AI apps");
                self.ui.say("  Not done: could not resolve installed llm_harness binary path.");
                self.ui.pause();
                continue;
            };
            let targets: &[(&str, &str)] = match i {
                0 => &[("antigravity", "Antigravity")],
                1 => &[("claude-code", "Claude Code")],
                _ => &[("antigravity", "Antigravity"), ("claude-code", "Claude Code")],
            };
            self.page("Connect AI apps");
            let names: Vec<&str> = targets.iter().map(|(_, n)| *n).collect();
            if !self.ui.confirm(&format!("Install / refresh native Rust hooks for {}?", names.join(" and "))) {
                continue;
            }
            for (agent, label) in targets {
                match harness_desk::hooks::install_host_hooks(&home, agent, &bin) {
                    Ok(p) => self.ui.say(&format!("  {label}: installed ({})", p.display())),
                    Err(e) => self.ui.say(&format!("  {label}: not done ({e})")),
                }
            }
            self.ui.pause();
        }
    }

    fn tools(&mut self) {
        self.page("Optional tools");
        self.with_engine(|| {
            if let Some(line) = engine::r3::extras::setup_tools_menu() {
                println!("  {line}");
            }
        });
    }

    fn export(&mut self) {
        self.page("Export the web page");
        let Some(dir) = self.ui.ask("folder (Enter = ui_dist in this project): ") else { return };
        let out = if dir.is_empty() { self.ws.join("ui_dist") } else { PathBuf::from(dir) };
        let res = web::export_static_bundle(&self.ws, &out);
        self.tell(&format!("Written to {}", out.display()), res);
    }

    fn paste(&mut self) {
        self.page("Paste a script");
        self.ui.say("  Paste it, then type END on a line of its own.");
        let _ = self.ui.out.flush();
        let mut buf = String::new();
        loop {
            let mut line = String::new();
            match self.ui.input.read_line(&mut line) {
                Ok(n) if n > 0 && line.trim() != "END" => buf.push_str(&line),
                _ => break,
            }
        }
        if buf.trim().is_empty() {
            return;
        }
        // Comment (constraint): the engine reads its script from stdin, which here is the menu's own, and keeps one run in its globals, so the script gets a process of its own
        let run = std::env::current_exe()
            .and_then(|exe| Command::new(exe).arg("--engine").current_dir(&self.ws).stdin(Stdio::piped()).spawn())
            .and_then(|mut c| {
                if let Some(mut i) = c.stdin.take() {
                    i.write_all(buf.as_bytes())?;
                }
                c.wait()
            });
        if let Err(e) = run {
            self.ui.say(&format!("  Not done: {e}"));
        }
    }
}

fn user_home_dir() -> PathBuf {
    std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
}

fn first_semver(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    for i in 0..bytes.len() {
        if !bytes[i].is_ascii_digit() {
            continue;
        }
        let rest = &text[i..];
        let mut parts = rest.split(|c: char| !c.is_ascii_digit() && c != '.');
        if let Some(tok) = parts.next() {
            let nums: Vec<&str> = tok.trim_matches('.').split('.').collect();
            if nums.len() >= 3 && nums[..3].iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit())) {
                return Some(format!("{}.{}.{}", nums[0], nums[1], nums[2]));
            }
        }
    }
    None
}

fn semver_gt(latest: &str, current: &str) -> bool {
    let parse = |s: &str| -> (u64, u64, u64) {
        let mut it = s.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
        (it.next().unwrap_or(0), it.next().unwrap_or(0), it.next().unwrap_or(0))
    };
    parse(latest) > parse(current)
}

fn detect_cmd_version(cmd: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(cmd).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let combined = format!("{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    combined.lines().map(str::trim).find(|l| !l.is_empty()).map(|l| l.chars().take(48).collect())
}

fn detect_cbm_version() -> Option<String> {
    let exe = engine::r1::graph::find_cbm()?;
    let out = Command::new(&exe).arg("--version").output().ok()?;
    let text = format!("{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    first_semver(&text).or_else(|| text.lines().map(str::trim).find(|l| !l.is_empty()).map(String::from))
}

fn fetch_cbm_latest_version() -> Result<String, String> {
    #[cfg(windows)]
    let out = Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            "(Invoke-RestMethod -Uri 'https://api.github.com/repos/DeusData/codebase-memory-mcp/releases/latest' -TimeoutSec 8).tag_name",
        ])
        .output()
        .map_err(|e| e.to_string())?;
    #[cfg(not(windows))]
    let out = Command::new("sh")
        .args([
            "-c",
            "curl -fsSL --connect-timeout 5 --max-time 10 https://api.github.com/repos/DeusData/codebase-memory-mcp/releases/latest",
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("GitHub unavailable or offline".into());
    }
    let body = String::from_utf8_lossy(&out.stdout);
    first_semver(&body).ok_or_else(|| "could not parse latest version tag".into())
}

/// Upgrade Codebase Memory (CBM) to the latest GitHub release without pinning a version.
fn upgrade_cbm_latest(ws: &std::path::Path) -> Result<Vec<String>, String> {
    #[cfg(windows)]
    {
        let mut script_cands = vec![ws.join("install_cbm.ps1")];
        if let Ok(home) = std::env::var("USERPROFILE") {
            let sd = std::path::PathBuf::from(&home).join(".llm_harness").join("source_dir.txt");
            if let Ok(raw) = std::fs::read_to_string(&sd) {
                let p = std::path::PathBuf::from(raw.trim()).join("install_cbm.ps1");
                if !script_cands.contains(&p) {
                    script_cands.push(p);
                }
            }
        }
        if let Some(ps1) = script_cands.into_iter().find(|p| p.is_file()) {
            let tmp = std::env::temp_dir().join(format!("to-cbm-upgrade-{}", std::process::id()));
            let _ = std::fs::create_dir_all(&tmp);
            let st = Command::new("powershell")
                .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
                .arg(&ps1)
                .arg(&tmp)
                .status()
                .map_err(|e| format!("could not run {}: {e}", ps1.display()))?;
            let log = std::fs::read_to_string(tmp.join("cbm.log")).unwrap_or_default();
            let _ = std::fs::remove_dir_all(&tmp);
            let lines: Vec<String> = log.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
            if !st.success() && lines.is_empty() {
                return Err(format!("install_cbm.ps1 exited with {st}"));
            }
            return Ok(if lines.is_empty() { vec!["CBM check finished.".into()] } else { lines });
        }
        let out = Command::new("powershell")
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                "$p=Join-Path $env:TEMP 'cbm-install.ps1'; Invoke-WebRequest -Uri 'https://raw.githubusercontent.com/DeusData/codebase-memory-mcp/main/install.ps1' -OutFile $p -TimeoutSec 60; & $p --skip-config",
            ])
            .output()
            .map_err(|e| format!("PowerShell CBM upgrade failed: {e}"))?;
        let text = format!("{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        let lines: Vec<String> = text.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
        if !out.status.success() {
            return Err(lines.last().cloned().unwrap_or_else(|| format!("CBM installer exited with {}", out.status)));
        }
        Ok(if lines.is_empty() { vec!["CBM upgraded to latest release.".into()] } else { lines })
    }
    #[cfg(not(windows))]
    {
        let _ = ws;
        let out = Command::new("sh")
            .args(["-c", "curl -fsSL --connect-timeout 5 --max-time 60 https://raw.githubusercontent.com/DeusData/codebase-memory-mcp/main/install.sh | sh -s -- --skip-config"])
            .output()
            .map_err(|e| format!("CBM upgrade failed: {e}"))?;
        let text = format!("{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        let lines: Vec<String> = text.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
        if !out.status.success() {
            return Err(lines.last().cloned().unwrap_or_else(|| format!("CBM installer exited with {}", out.status)));
        }
        Ok(if lines.is_empty() { vec!["CBM upgraded to latest release.".into()] } else { lines })
    }
}

#[allow(dead_code)]
fn _menu_close_anchor() {
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Cursor;

    fn project(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("harness-menu-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".git").join("llm_harness")).unwrap();
        fs::create_dir_all(dir.join(harness_core::storage::project_dir_name(&dir))).unwrap();
        dir
    }

    #[test]
    fn a_folder_with_either_memory_folder_name_is_a_project() {
        for n in harness_core::storage::MEMORY_DIRS {
            let dir = std::env::temp_dir().join(format!("harness-menu-name-{}-{}", n.trim_start_matches('.'), std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(dir.join(n)).unwrap();
            assert!(is_project(&dir), "{n}");
            let _ = fs::remove_dir_all(&dir);
        }
    }

    fn typed(dir: &Path, lines: &str) -> String {
        let mut out = Vec::new();
        run_menu_with_io(dir, &mut Cursor::new(lines.as_bytes().to_vec()), &mut out, None, |_| Ok(())).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn every_terminal_action_has_a_handler_and_only_those() {
        type M = Menu<'static, Cursor<Vec<u8>>, Vec<u8>, fn(&Path) -> Result<(), String>>;
        for a in actions::ACTIONS {
            assert_eq!(M::handler(a.id).is_some(), a.terminal == Support::Yes, "{}: the action list and the menu disagree", a.id);
        }
    }

    #[test]
    fn arrow_keys_open_the_web_ui_and_quit() {
        let dir = project("keys");
        let mut keys = [Key::Down, Key::Down, Key::Down, Key::Enter, Key::Quit].into_iter();
        let (mut out, mut opened) = (Vec::new(), 0);
        run_menu_with_io(&dir, &mut Cursor::new(b"\n".to_vec()), &mut out, Some(Box::new(move || keys.next().unwrap_or(Key::Quit))), |_| {
            opened += 1;
            Ok(())
        })
        .unwrap();
        let text = String::from_utf8(out).unwrap();
        assert_eq!(opened, 1);
        assert!(text.contains("> Open the web UI") && text.contains("Opens this project in your browser"), "{text}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn typed_numbers_reach_the_same_actions() {
        let dir = project("typed");
        let text = typed(&dir, "2\n1\nb\n5\n1\nb\n1\n2\nq\n");
        for want in ["Open the web UI", "No sessions in this project yet.", "=== Status ===", "No active trust checkpoint."] {
            assert!(text.contains(want), "{want} in {text}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn starting_a_chat_prints_its_handshake() {
        let dir = project("newchat");
        let text = typed(&dir, "3\nq\n");
        assert!(text.contains("=== Paste this into a new chat ===") && !text.contains("Not done"), "{text}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn notes_goal_and_sessions_can_be_changed() {
        let dir = project("edit");
        typed(&dir, "5\n2\nShip it\n3\n1\nUse tabs\nq\n");
        typed(&dir, "2\n5\n1\nlogin-fix\nfix the login\n\nq\n");
        let st = web::build_ui_state(&dir);
        assert_eq!(st.goal, "Ship it");
        assert!(st.notes.iter().any(|n| n.body.contains("Use tabs")));
        assert!(st.sessions.iter().any(|s| s.name == "login-fix" && s.aim == "fix the login"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ending_a_session_needs_a_yes() {
        let dir = project("end");
        typed(&dir, "2\n5\n1\nlogin-fix\nfix the login\n\nq\n");
        typed(&dir, "2\n8\n1\n\nq\n");
        assert_eq!(web::build_ui_state(&dir).sessions.len(), 1);
        typed(&dir, "2\n8\n1\ny\nq\n");
        assert!(!web::build_ui_state(&dir).sessions.iter().any(|s| s.name == "login-fix" && s.status != "ended"));
        let _ = fs::remove_dir_all(&dir);
    }
}
