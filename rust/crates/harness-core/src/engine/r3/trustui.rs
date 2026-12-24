// /llm_harness/rust/crates/harness-core/src/engine/r3/trustui.rs
// harness.py 19355-19490: how trust reads (what @RUN may run, the offer, a ready command, the sandbox image that fits, the end time), the trust and git footer lines, and the host chat a --trust names.

use super::stubs::*;
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use regex::Regex;
use serde_json::{json, Value};
use std::sync::LazyLock;

/// What a trusted chat's @RUN may run, for the user's trust line or the AI's footer.
pub fn trust_run_text(t: &Value, for_user: bool) -> String {
    let sb = vget(t, "sandbox");
    if truthy(sb) && for_user {
        return format!("Its @RUN runs any command, only inside the sandbox container {} (image {}): Linux, the project folder only, with .git and the harness's state read-only, and no network except for a dependency install or uninstall (npm ci, pip install, dotnet restore and the like), which gets it for that one command: then the container reaches the internet and this machine's local network, as does anything an earlier @RUN left running in it, so install scripts could send the project's files out; the package cache volume is shared with your other projects' sandboxes; if Docker stops, @RUN waits for you.", py_str(&sb["container"]), py_str(&sb["image"]));
    }
    if truthy(sb) {
        return format!("(@RUN runs any command inside the {} sandbox: Linux, only the project folder, with .git and the harness's state read-only, and no network except a dependency install or uninstall given as the whole @RUN (npm ci or install, pip install -r, dotnet restore or add package, cargo fetch, go mod download, bundle install, composer install, flutter pub get and the like), which gets the network for that command; Windows programs such as python.exe are not there, so use python3 and the like)", py_str(&sb["image"]));
    }
    if for_user {
        return "Its @RUN runs only your allowlist; an allowed program that runs project code (a test runner) runs code this chat can now edit, with your rights, so keep such programs off the allowlist while a chat is trusted, or use --sandbox.".into();
    }
    "(@RUN runs only the allowlist)".into()
}

/// The ready command the user runs to trust this auto-shell chat; it carries the sandbox image that fits the project, or says why no container can build it.
pub fn trust_offer(session: &str) -> String {
    let (image, why) = sandbox_hint(None);
    let (sb, note) = if let Some(w) = why {
        (String::new(), format!(" (no --sandbox for this project: {w}; trusted without one, its @RUN runs only what you allow with --agent-allow, on this machine)"))
    } else if let Some(img) = image {
        (format!(" --sandbox {img}"), " (its @RUN then runs any command inside that container; --no-sandbox instead keeps its @RUN to your --agent-allow list on this machine)".to_string())
    } else {
        (String::new(), " (add --sandbox <docker image> so its @RUN can run any command inside a container)".to_string())
    };
    ready_command(&format!("--trust {}{sb}", if session.is_empty() { "<session>" } else { session })) + &note
}

/// A harness command for the user, as the chat should pass it on: with a desk, the '@DESK <args>' line to send; without one, the ready command to hand them.
pub fn ready_command(args: &str) -> String {
    // Comment (decision): the owner wanted no command handed out for pasting once the desk exists (2026-12-10), --trust review and --trust included
    if agent_mode() && desk_available() {
        return format!("'@DESK {args}' sent in a script (it opens in the user's desk tab, where they run it with y)");
    }
    let cwd = std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    format!("{} --workspace '{cwd}' {args}", harness_call(if cfg!(windows) { "powershell" } else { "sh" }))
}

// Comment (decision): the image follows the project's own build files and the first match wins, so a .NET solution with a package.json for its web assets still gets the .NET SDK
pub const SANDBOX_IMAGES: &[(&[&str], &str)] = &[
    (&["*.sln", "*.slnx", "*.csproj", "*.fsproj", "*.vbproj", "global.json"], "mcr.microsoft.com/dotnet/sdk:10.0"),
    (&["Cargo.toml"], "rust:1"),
    (&["go.mod"], "golang:1"),
    (&["pom.xml", "mvnw"], "maven:3-eclipse-temurin-21"),
    (&["build.gradle", "build.gradle.kts", "gradlew"], "gradle:jdk21"),
    (&["pubspec.yaml"], "ghcr.io/cirruslabs/flutter:stable"),
    (&["mix.exs"], "elixir:1"),
    (&["Gemfile"], "ruby:3"),
    (&["composer.json"], "composer:2"),
    (&["Package.swift"], "swift:6"),
    (&["package.json", "deno.json", "bun.lockb"], "node:22"),
    (&["pyproject.toml", "requirements.txt", "setup.py", "Pipfile", "*.py"], "python:3.12"),
];

/// The --sandbox image that fits the project's build files (in its top folder and one level down): (image, None); (None, why) when its build needs Windows; (None, None) when nothing is recognised.
pub fn sandbox_hint(root: Option<&str>) -> (Option<String>, Option<String>) {
    let root = root.unwrap_or(".");
    let Ok(top) = std::fs::read_dir(root) else { return (None, None) };
    let mut files: Vec<(String, String)> = vec![];
    for e in top.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let p = e.path();
        if p.is_file() {
            files.push((name.clone(), name));
        } else if p.is_dir() && !name.starts_with('.') && !["node_modules", "bin", "obj", "target", "build", "dist", "venv", "packages"].contains(&name.to_lowercase().as_str()) {
            if let Ok(sub) = std::fs::read_dir(&p) {
                for s in sub.flatten().filter(|s| s.path().is_file()) {
                    let sn = s.file_name().to_string_lossy().into_owned();
                    files.push((format!("{name}/{sn}"), sn));
                }
            }
        }
    }
    static WIN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<(UseWPF|UseWindowsForms)>\s*true|<TargetFrameworks?>[^<]*-windows").unwrap());
    for (rel, _) in &files {
        let low = rel.to_lowercase();
        if low.ends_with(".vcxproj") {
            return (None, Some(format!("{rel} is a Visual C++ project, which builds only on Windows")));
        }
        if low.ends_with(".csproj") || low.ends_with(".vbproj") || low.ends_with(".fsproj") {
            let Ok(b) = std::fs::read(join(&[root, rel])) else { continue };
            let text: String = String::from_utf8_lossy(&b).chars().take(65536).collect();
            if WIN.is_match(&text) {
                return (None, Some(format!("{rel} targets Windows (WPF, Windows Forms or a -windows framework), which no Linux container can build")));
            }
        }
    }
    for (pats, image) in SANDBOX_IMAGES {
        if files.iter().any(|(_, base)| pats.iter().any(|pat| fnmatch(&base.to_lowercase(), &pat.to_lowercase()))) {
            return (Some(image.to_string()), None);
        }
    }
    (None, None)
}

/// How long a trust grant lasts, in words: its end time, or none until the user switches it off.
pub fn trust_until_text(t: &Value) -> String {
    let end = vget(t, "until");
    if end.is_null() { "with no end time (until the user switches it off)".into() } else { format!("until {}", strftime("%Y-%m-%d %H:%M", &localtime(py_float(end)))) }
}

/// Python's import-time @footer_rule registrations of the trust and git lines; main calls it once at startup, after register_footer_rules_r3c.
pub fn register_footer_rules_r3d() {
    footer_rule("NOT TRUSTED", &["untrusted"], _foot_not_trusted);
    footer_rule("OWNER", &["owner"], _foot_owner);
    footer_rule("CHECKPOINT", &["checkpoint"], _foot_checkpoint);
    footer_rule("TRUSTED BY THE USER", &["trusted"], _foot_trusted);
    footer_rule("NO GIT HERE", &["no-git"], _foot_no_git);
    footer_rule("GIT POLICY", &["git-policy"], _foot_git_policy);
    footer_rule("LOOP CHECK", &["idle-loop"], _foot_loop);
}

fn cur_session() -> String {
    CURRENT_SESSION.lock().unwrap().clone().unwrap_or_default()
}

// Comment (decision): the owner said "go trusted" before any edit, but the chat learned the --trust command only from a refused edit (backlog, 2026-12-04); an untrusted auto-shell chat now gets the ready command once per rules window, and the line explains itself only then
pub fn _foot_not_trusted(_why: &str) -> Value {
    if !gloss_due("NOT TRUSTED") {
        return json!("");
    }
    // Comment (decision): a new chat with the desk open still handed the user a paste script, and left out @WORKSPACE, so the user's terminal refused it (2026-12-15)
    let how = if desk_available() { "; edits and commits you send in a script go to the user's desk tab by themselves, so never hand the user a script to paste".to_string() } else { format!("; a script you hand the user to paste carries '@WORKSPACE {}' as its line 2, since their terminal starts elsewhere", abspath(".")) };
    json!(format!("NOT TRUSTED: this chat's edits, commits and git changes go to the user as a script to run{how}; when the user wants this chat to apply its own (they say so, or ask to go trusted), hand them this ready command before any edit, rather than after a refusal: {}", trust_offer(&cur_session())))
}

pub fn _foot_owner(why: &str) -> Value {
    if !gloss_due("OWNER") {
        return json!("");
    }
    json!(format!("OWNER: the user builds Terminal-Only itself ({why}), so in every project, unasked: (1) when the work is more than a question and this chat is NOT TRUSTED, hand the trust command in your first reply, so one y covers the job; (2) note each time the harness slowed you (a refusal, a syntax guess, a missing line, a slow run, a detour through the user); (3) only when a task is finished, end that report with 'Harness friction': one line per friction the harness should change, with the fix, or nothing at all when there is none; never in a short reply, a status update or a wake-up, since the owner wants to hear from a chat only when they are needed"))
}

pub fn _foot_checkpoint(_why: &str) -> Value {
    let cp = vget(&trust_for(&cur_session()), "checkpoint").clone();
    let gl = if gloss_due("CHECKPOINT") { format!("; {}", vtext(&GLOSSARY["CHECKPOINT"])) } else { String::new() };
    json!(format!("CHECKPOINT: this chat's work goes to branch {}, started from {}{gl}", py_str(vget(&cp, "branch")), py_str(vget(&cp, "base_branch"))))
}

/// The footer line of a trusted run: there the AI learns that it applies its own edits and commits, and when that ends.
pub fn _foot_trusted(_why: &str) -> Value {
    let t = trust_for(&cur_session());
    let gl = if gloss_due("TRUSTED BY THE USER") { format!(" {}", vtext(&GLOSSARY["TRUSTED BY THE USER"])) } else { String::new() };
    let mut how = trust_run_text(&t, false);
    if truthy(vget(&t, "sandbox")) && !line_due("trusted", &how) && gl.is_empty() {
        how = "(@RUN runs any command inside the sandbox; its limits stand in full earlier)".into();
    }
    json!(format!("TRUSTED BY THE USER {}: apply this chat's own edits and commits yourself {how}{gl}", trust_until_text(&t)))
}

pub const TRUST_FOOTER: &[&str] = &["TRUST NOT CARRIED OVER", "NOT TRUSTED", "CHECKPOINT", "TRUSTED BY THE USER"];

pub fn _foot_no_git(_why: &str) -> Value {
    json!("NO GIT HERE: @GIT_* directives are off and the git rules do not apply; use @GIT_INIT only if the user asks for git")
}

pub fn _foot_git_policy(_why: &str) -> Value {
    let pol = git_policy();
    let br = run_git(&["rev-parse", "--abbrev-ref", "HEAD"]).1;
    let prot = strs(vget(&pol, "protected"));
    json!(format!("GIT POLICY: on branch {br}{} | protected: {}{}", if prot.contains(&br) { " (protected: no direct commits here)" } else { "" }, if prot.is_empty() { "none".to_string() } else { prot.join(", ") }, if truthy(vget(&pol, "branches")) { format!(" | branch names: {}", py_str(&pol["branches"])) } else { String::new() }))
}

pub fn _foot_loop(_why: &str) -> Value {
    json!(format!("LOOP CHECK: this chat's last {LOOP_AT} scripts did nothing (footer only). The user may be pasting in a loop: send no manifest and no script, and reply in one or two short lines, no manifest and no formatting, so the reply can be discarded: say this looks like a repeated paste, and remind what is still pending or ask what they want next"))
}

/// The host chat a --trust <session> trusts: the chat that queued it in the desk (LLM_HARNESS_DESK_HOST), else the chat the session record names.
pub fn trust_host_id(rec: &Value) -> String {
    // Comment (decision): after the owner rewound a Claude Code chat, its '@DESK --trust' trusted the previous chat, since the session record still named that one (the new chat's runs so far had been refused before it was recorded), and the owner had to approve twice (2026-12-14)
    env("LLM_HARNESS_DESK_HOST").filter(|v| !v.is_empty()).unwrap_or_else(|| vtext(vget(rec, "host_session_id")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trustui_bits() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(trust_run_text(&json!({}), false), "(@RUN runs only the allowlist)");
        assert!(trust_run_text(&json!({"sandbox": {"image": "rust:1", "container": "c"}}), true).contains("sandbox container c (image rust:1)"));
        assert_eq!(trust_until_text(&json!({})), "with no end time (until the user switches it off)");
        let d = std::env::temp_dir().join(format!("r3hint-{}", super::super::util::uuid4_hex()));
        crate::storage::make_dirs(d.join("web")).unwrap();
        std::fs::write(d.join("web/package.json"), "{}").unwrap();
        std::fs::write(d.join("App.csproj"), "<Project><PropertyGroup><TargetFramework>net8.0</TargetFramework></PropertyGroup></Project>").unwrap();
        let r = d.to_string_lossy().into_owned();
        assert_eq!(sandbox_hint(Some(&r)), (Some("mcr.microsoft.com/dotnet/sdk:10.0".to_string()), None));
        std::fs::write(d.join("App.csproj"), "<UseWPF>true</UseWPF>").unwrap();
        assert!(sandbox_hint(Some(&r)).1.unwrap().contains("targets Windows"));
        let _ = std::fs::remove_dir_all(&d);
        std::env::set_var("LLM_HARNESS_DESK_HOST", "h1");
        assert_eq!(trust_host_id(&json!({"host_session_id": "h2"})), "h1");
        std::env::remove_var("LLM_HARNESS_DESK_HOST");
    }
}
