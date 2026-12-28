// /llm_harness/rust/crates/harness-desk/src/actions.rs
//! The one list of what the user can do, shared by the terminal menu and the web page.
//!
//! The menu is drawn from it, and tests hold both sides to it: a web route no action names, or an action one side
//! lacks without a stated gap, fails.

/// Whether one interface offers an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Support {
    Yes,
    /// Done inside the web page itself, so it has no server route.
    PageOnly,
    /// Missing, and why.
    Gap(&'static str),
}

pub struct Action {
    pub id: &'static str,
    /// The group it sits in; empty for an action on the first screen.
    pub group: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub terminal: Support,
    pub web: Support,
    pub routes: &'static [&'static str],
}

pub struct Group {
    pub id: &'static str,
    pub label: &'static str,
    pub help: &'static str,
}

use Support::{Gap, PageOnly, Yes};

/// The first screen, top to bottom: group ids and the ids of actions with no group.
pub const TOP: &[&str] = &["waiting", "chats", "new-chat", "web-ui", "project", "settings", "harness"];

pub const GROUPS: &[Group] = &[
    Group { id: "waiting", label: "Waiting for you", help: "Scripts, trusted work and team proposals that need your answer. Opening this changes nothing." },
    Group { id: "chats", label: "Chats and sessions", help: "See what each chat is doing, message it, or change its role, files and state." },
    Group { id: "project", label: "Project info", help: "This project's goal, git state, notes, contracts, architecture tree and shared knowledge." },
    Group { id: "settings", label: "Settings", help: "Trust a chat to work alone, choose which programs chats may run, and turn features on or off." },
    Group { id: "harness", label: "Harness", help: "Switch project, update the harness, connect AI apps, export the web page or paste a script." },
];

pub const ACTIONS: &[Action] = &[
    Action { id: "desk", group: "waiting", label: "Answer requests", help: "Shows each script or command a chat sent, one at a time. y runs it, n refuses it, q stops here.", terminal: Yes, web: Yes, routes: &["/api/desk/approve", "/api/desk/deny", "/api/desk/console", "/api/desk/answer", "/api/desk/tell"] },
    Action { id: "trust-review", group: "waiting", label: "Review trusted work", help: "Lists what a trusted chat committed. You then keep, discard or roll it back; nothing changes until you choose.", terminal: Yes, web: Yes, routes: &["/api/trust/review"] },
    Action { id: "team", group: "waiting", label: "Team proposal", help: "Shows the team of chats a leader proposed, to approve or reject.", terminal: Yes, web: Yes, routes: &["/api/team/approve", "/api/team/reject"] },
    Action { id: "team-edit", group: "waiting", label: "Edit a team proposal", help: "Change the proposed members before approving.", terminal: Gap("only the web page has the member editor"), web: Yes, routes: &["/api/team/save"] },
    Action { id: "groups", group: "chats", label: "Groups of chats", help: "Pick the representative of a group, add or remove a chat, or delete the group. Chats make and join groups themselves.", terminal: Gap("done with @GROUP in a script, or --group"), web: Yes, routes: &["/api/groups"] },
    Action { id: "layout", group: "chats", label: "Keep the tree layout", help: "Keeps the card positions you set by hand on the session tree, per project, and brings them back.", terminal: Gap("only the web page draws the tree"), web: Yes, routes: &["/api/layout/save"] },
    Action { id: "sessions", group: "chats", label: "List sessions", help: "Every chat session in this project: its role, state, aim and the files it holds.", terminal: Yes, web: Yes, routes: &["/api/state"] },
    Action { id: "unfinished", group: "chats", label: "Unfinished work", help: "Sessions holding files, uncommitted changes or unanswered waits, and where to continue each one.", terminal: Yes, web: Yes, routes: &["/api/unfinished"] },
    Action { id: "message", group: "chats", label: "Message a chat", help: "Send a chat a note. It reads it at its next step.", terminal: Yes, web: Yes, routes: &["/api/messages/send"] },
    Action { id: "messages", group: "chats", label: "Read messages", help: "Messages between chats that nobody has answered yet; mark one as read or delete it.", terminal: Yes, web: Yes, routes: &["/api/messages/ack", "/api/messages/delete"] },
    Action { id: "session-new", group: "chats", label: "Prepare a session", help: "Set up a named session with an aim, ready for a new chat to claim.", terminal: Yes, web: Yes, routes: &["/api/sessions/create"] },
    Action { id: "session-role", group: "chats", label: "Change a role", help: "Set a session's role (what it delivers, such as ui-advisor) or its privileges (worker, advisor, leader).", terminal: Yes, web: Yes, routes: &["/api/sessions/role", "/api/sessions/job"] },
    Action { id: "session-rename", group: "chats", label: "Answer a rename", help: "A chat asks for a new name: yes gives it (once the chat is idle), no keeps the old one.", terminal: Gap("the terminal answers with --session-name <session> yes or no"), web: Yes, routes: &["/api/sessions/rename"] },
    Action { id: "session-scope", group: "chats", label: "Change held files", help: "Set or release the files a session may write. Releasing lets other chats claim them.", terminal: Yes, web: Yes, routes: &["/api/sessions/scope", "/api/sessions/release"] },
    Action { id: "session-end", group: "chats", label: "End a session", help: "Close a session for good. Refused while it still has uncommitted files.", terminal: Yes, web: Yes, routes: &["/api/sessions/end"] },
    Action { id: "context", group: "chats", label: "What a chat remembers", help: "The code, outputs and searches a chat's context is expected to hold since its last compaction.", terminal: Yes, web: Yes, routes: &["/api/context"] },
    Action { id: "new-chat", group: "", label: "Start a new chat", help: "Prints the text to paste into a new chat so it can work in this project.", terminal: Yes, web: PageOnly, routes: &[] },
    Action { id: "web-ui", group: "", label: "Open the web UI", help: "Opens this project in your browser. It runs in the background, so this window stays free; Harness has the entry that stops it.", terminal: Yes, web: Yes, routes: &["/api/page"] },
    Action { id: "status", group: "project", label: "Status", help: "The goal, branch, uncommitted files and trust state at a glance.", terminal: Yes, web: PageOnly, routes: &[] },
    Action { id: "goal", group: "project", label: "Set the goal", help: "Change the project's long-term goal, which every chat is shown.", terminal: Yes, web: Yes, routes: &["/api/settings"] },
    Action { id: "notes", group: "project", label: "Notes", help: "Read, add, edit or remove the notes chats are given.", terminal: Yes, web: Yes, routes: &["/api/notes/add", "/api/notes/edit", "/api/notes/remove"] },
    Action { id: "contracts", group: "project", label: "Contracts", help: "Rules an advisor set for certain files; add one or close one.", terminal: Yes, web: Yes, routes: &["/api/contracts/add", "/api/contracts/close"] },
    Action { id: "tree", group: "project", label: "Check the architecture tree", help: "Compares the documented tree with the files on disk. Changes nothing.", terminal: Yes, web: Yes, routes: &["/api/tree-check"] },
    Action { id: "kb", group: "project", label: "Search knowledge", help: "Look up known pitfalls and fixes by technology or symptom.", terminal: Yes, web: Yes, routes: &["/api/kb/search"] },
    Action { id: "trust-start", group: "settings", label: "Trust a chat", help: "Lets one chat edit and commit on its own branch while you are away. You review it all afterwards.", terminal: Yes, web: Yes, routes: &["/api/trust/start"] },
    Action { id: "trust-stop", group: "settings", label: "Turn trust off", help: "The trusted chat stops applying its own work. What it committed stays for your review.", terminal: Yes, web: Yes, routes: &["/api/trust/stop"] },
    Action { id: "allowlist", group: "settings", label: "Programs chats may run", help: "See, add to or clear the programs a chat may run here without asking you.", terminal: Yes, web: Yes, routes: &["/api/allowlist"] },
    Action { id: "switches", group: "settings", label: "Project settings", help: "Solo or shared work, carrying sessions between computers, and the backlog rule.", terminal: Yes, web: Yes, routes: &["/api/settings"] },
    Action { id: "more-switches", group: "settings", label: "Advanced switches", help: "Rule compaction, the AUTO line, step mode, the experimental context mode and session surgery.", terminal: Yes, web: Yes, routes: &["/api/switches"] },
    Action { id: "backup-reset", group: "settings", label: "Backup, reset & uninstall", help: "Back up or restore project/harness state, reset local/global state, or disconnect/uninstall Terminal-Only.", terminal: Yes, web: Gap("resets local runtime state, writes backups, and removes host hooks on disk, so it stays in the terminal"), routes: &[] },
    Action { id: "project-switch", group: "harness", label: "Switch project", help: "Pick another project this computer has used.", terminal: Yes, web: Yes, routes: &["/api/projects"] },
    Action { id: "project-add", group: "harness", label: "Add a project", help: "Set up a folder for the harness and open it.", terminal: Yes, web: Yes, routes: &["/api/workspace/pick", "/api/workspace/init"] },
    Action { id: "update", group: "harness", label: "Update the harness", help: "Downloads the latest release and replaces the installed program.", terminal: Yes, web: Gap("updating stops the server that serves the page"), routes: &[] },
    Action { id: "upgrade-deps", group: "harness", label: "Upgrade dependencies", help: "Checks and upgrades external tools (Codebase Memory / CBM) to the latest GitHub release.", terminal: Yes, web: Gap("installs programs on this computer, so it stays in the terminal"), routes: &[] },
    Action { id: "hooks", group: "harness", label: "Connect AI apps", help: "Installs the hooks that keep Claude Code and Antigravity working through the harness.", terminal: Yes, web: Yes, routes: &["/api/hooks/switch-rust"] },
    Action { id: "tools", group: "harness", label: "Optional tools", help: "Choose a full or minimal install and the swarm hosts.", terminal: Yes, web: Gap("installs programs on this computer, so it stays in the terminal"), routes: &[] },
    Action { id: "export", group: "harness", label: "Export the web page", help: "Writes a read-only copy of the web page to a folder.", terminal: Yes, web: Gap("made from the terminal"), routes: &[] },
    Action { id: "paste", group: "harness", label: "Paste a script", help: "Run a harness script you copied from a chat.", terminal: Yes, web: Gap("the page runs only scripts already queued by a chat"), routes: &[] },
    Action { id: "web-stop", group: "harness", label: "Stop the web UI", help: "Stops the web page's background server. A command it is still running finishes first.", terminal: Yes, web: Gap("the page would close itself"), routes: &[] },
];

pub fn action(id: &str) -> Option<&'static Action> {
    ACTIONS.iter().find(|a| a.id == id)
}

pub fn group(id: &str) -> Option<&'static Group> {
    GROUPS.iter().find(|g| g.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn every_web_route_belongs_to_an_action_and_back() {
        let page = include_str!("web.rs");
        let served: BTreeSet<&str> = ["(\"GET\", \"/api/", "(\"POST\", \"/api/"]
            .iter()
            .flat_map(|m| page.match_indices(m).map(|(i, m)| &page[i + m.len() - 5..]))
            .filter_map(|rest| rest.split_once('"').map(|x| x.0))
            .collect();
        let listed: BTreeSet<&str> = ACTIONS.iter().flat_map(|a| a.routes.iter().copied()).collect();
        assert!(served.len() > 20, "the route pattern still matches web.rs: {served:?}");
        assert_eq!(served, listed, "a web route needs an action here (say whether the terminal has it), and an action's route must exist");
    }

    #[test]
    fn actions_are_complete_and_readable() {
        let mut ids = BTreeSet::new();
        for a in ACTIONS {
            assert!(ids.insert(a.id), "{} is listed twice", a.id);
            assert!(!a.label.is_empty() && a.label.len() <= 30, "{}: label", a.id);
            assert!(!a.help.is_empty() && a.help.len() <= 130, "{}: help is {} long", a.id, a.help.len());
            assert_eq!(a.web == Yes, !a.routes.is_empty(), "{}: web Yes names its routes; PageOnly and Gap have none", a.id);
            assert_ne!(a.terminal, PageOnly, "{}", a.id);
            for s in [a.terminal, a.web] {
                if let Gap(why) = s {
                    assert!(why.len() > 5, "{}: a gap says why", a.id);
                }
            }
            assert!(if a.group.is_empty() { TOP.contains(&a.id) } else { group(a.group).is_some() }, "{}: no way to reach it", a.id);
        }
        for t in TOP {
            assert!(group(t).is_some() || action(t).is_some_and(|a| a.group.is_empty()), "{t}");
        }
        for g in GROUPS {
            assert!(TOP.contains(&g.id) && g.help.len() <= 130, "{}", g.id);
        }
    }
}
