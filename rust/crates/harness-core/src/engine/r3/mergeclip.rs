// /llm_harness/rust/crates/harness-core/src/engine/r3/mergeclip.rs
// harness.py 16934-17203: merging a session into another (merge_sessions), --grant / --revoke, the system clipboard (Win32, OSC 52, pbcopy / wl-copy / xclip / xsel), and the process ancestry table.

use super::stubs::*;
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

fn list_of(v: &Value) -> Vec<Value> {
    v.as_array().cloned().unwrap_or_default()
}

/// Fold session src's write scope, grants, uncommitted-history ownership, pinned notes, verdicts, delegation and waiting queues and unread messages into session dst.
pub fn merge_sessions(src: &str, dst: &str) -> Result<(), String> {
    let mut moved: Vec<String> = vec![];
    let (mut moved_notes, mut moved_verdicts) = (0i64, 0i64);
    let summary;
    {
        let _lock = state_lock("merge_sessions")?;
        let mut reg = load_json(Path::new(&sessions_path()), json!({}));
        if reg.get(dst).is_none() {
            let mut names: Vec<String> = reg.as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
            names.sort();
            println!("no target session named {dst}; sessions: {}", if names.is_empty() { "none".to_string() } else { names.join(", ") });
            return Ok(());
        }
        let src_rec: Option<Value> = reg.as_object_mut().unwrap().remove(src);
        // Comment (order): taken before the history records are renamed to dst below, so the last check is judged against src's own last edit
        let src_facts = src_rec.as_ref().map(|r| handoff_facts(r, src, &strs(vget(vget(r, "scope"), "paths"))));
        let mut grants = load_json(Path::new(&grants_path()), json!({}));
        let src_grants: Vec<String> = grants.as_object_mut().and_then(|o| o.remove(src)).map(|v| strs(&v)).unwrap_or_default();
        let mut hist_paths: Vec<String> = vec![];
        let mut hfiles = py_glob(&join(&[&g(&HISTORY_DIR), "*.json"]));
        hfiles.sort();
        for hp in hfiles {
            let mut e = load_json(Path::new(&hp), Value::Null);
            if e.is_object() && e["session"] == src {
                e["session"] = json!(dst);
                let _ = save_json(Path::new(&hp), &e);
                if let Some(o) = vget(&e, "files").as_object() {
                    hist_paths.extend(o.iter().filter(|(_, f)| !truthy(vget(f, "undone"))).map(|(r, _)| r.clone()));
                }
            }
        }
        // Comment (invariant): notes it cannot read are never written back, so none of them is lost; the merge goes on without moving their pins
        let (mut notes, next_id) = load_workspace_notes(None).unwrap_or_else(|e| {
            println!("  [NOTES] the notes pinned to {src} were not moved to {dst}: {e}");
            (Vec::new(), 0)
        });
        for n in notes.iter_mut() {
            let who = strs(vget(n, "for"));
            if who.iter().any(|w| w.to_lowercase() == src.to_lowercase()) {
                let mut merged_for: Vec<String> = vec![];
                for w in &who {
                    let rep = if w.to_lowercase() == src.to_lowercase() { dst.to_string() } else { w.clone() };
                    if !merged_for.iter().any(|x| x.to_lowercase() == rep.to_lowercase()) {
                        merged_for.push(rep);
                    }
                }
                n["for"] = json!(merged_for);
                moved_notes += 1;
            }
        }
        if moved_notes > 0 {
            if let Err(e) = write_workspace_notes(&notes, next_id, None) {
                print(&format!("  [NOTE ERROR] {e}"));
            }
        }
        let vdata = load_json(Path::new(&verdicts_path()), json!({}));
        if let Some(verdicts) = vdata.get("verdicts").and_then(|v| v.as_object()) {
            let mut new_verdicts = serde_json::Map::new();
            for (k, v) in verdicts {
                if !v.is_object() {
                    new_verdicts.insert(k.clone(), v.clone());
                    continue;
                }
                let (target, owner) = match k.split_once('\t') {
                    Some((t, o)) => (t.to_string(), o.to_string()),
                    None => (if truthy(vget(v, "target")) { vtext(&v["target"]) } else { k.clone() }, vtext(vget(v, "session"))),
                };
                if owner == src {
                    moved_verdicts += 1;
                    let dk = format!("{target}\t{dst}");
                    let cur = new_verdicts.get(&dk).or_else(|| verdicts.get(&dk)).cloned();
                    if !cur.as_ref().map(|c| c.is_object()).unwrap_or(false) || py_float(vget(v, "time")) >= py_float(vget(cur.as_ref().unwrap(), "time")) {
                        let mut nv = v.clone();
                        nv["session"] = json!(dst);
                        nv["path"] = json!(target);
                        new_verdicts.insert(dk, nv);
                    }
                } else if !new_verdicts.contains_key(k) {
                    new_verdicts.insert(k.clone(), v.clone());
                }
            }
            if moved_verdicts > 0 {
                let mut vd = vdata.clone();
                vd["verdicts"] = Value::Object(new_verdicts);
                let _ = save_json(Path::new(&verdicts_path()), &vd);
            }
        }
        let src_seen = src_rec.as_ref().map(|r| py_int(vget(r, "seen_seq"))).unwrap_or(0);
        // Comment (decision): messages sent to the merged-away session that it never read are sent again to the session it is merged into (a released session has no read position, so nothing is guessed for it)
        let pending: Vec<Value> = if src_rec.is_some() {
            list_of(vget(&load_json(Path::new(&events_path()), json!({"events": []})), "events")).into_iter().filter(|e| e["to"] == src && py_int(vget(e, "seq")) > src_seen && e["kind"] != "brake" && e["kind"] != "session merged by the user").collect()
        } else {
            vec![]
        };
        if src_rec.is_none() && src_grants.is_empty() && hist_paths.is_empty() && moved_notes == 0 && moved_verdicts == 0 && pending.is_empty() {
            let mut names: Vec<String> = reg.as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
            names.sort();
            println!("nothing found for session {src}; sessions: {}", if names.is_empty() { "none".to_string() } else { names.join(", ") });
            return Ok(());
        }
        if let Some(f) = src_facts {
            reg[dst]["handoff"] = f;
        }
        // Comment (order): the taker's next script runs the reads (r3/fallback.rs), since this one is past its session step
        if let Some(sr) = src_rec.as_ref().filter(|r| truthy(vget(r, "trail"))) {
            reg[dst]["taken_over"] = json!({"name": src, "trail": sr["trail"], "scope": vget(sr, "scope")});
        }
        let mf: BTreeSet<String> = strs(vget(&reg[dst], "merged_from")).into_iter().chain([src.to_string()]).collect();
        reg[dst]["merged_from"] = json!(mf.into_iter().collect::<Vec<_>>());
        if let Some(sr) = &src_rec {
            if truthy(vget(sr, "milestones")) {
                let mut ms = list_of(vget(&reg[dst], "milestones"));
                ms.extend(list_of(&sr["milestones"]));
                let start = ms.len().saturating_sub(20);
                reg[dst]["milestones"] = json!(ms[start..].to_vec());
            }
        }
        if !src_grants.is_empty() {
            let mut dg = strs(vget(&grants, dst));
            for p in &src_grants {
                if !dg.contains(p) {
                    dg.push(p.clone());
                }
            }
            grants[dst] = json!(dg);
            moved.push(format!("grants ({})", src_grants.len()));
        }
        let _ = save_json(Path::new(&grants_path()), &grants);
        if let Some(sr) = &src_rec {
            let src_sc = vget(sr, "scope").clone();
            let src_paths = strs(vget(&src_sc, "paths"));
            if !src_paths.is_empty() {
                let mut dst_sc = vget(&reg[dst], "scope").clone();
                if !truthy(&dst_sc) {
                    let aim = if truthy(vget(&src_sc, "aim")) { vtext(&src_sc["aim"]) } else if truthy(vget(&reg[dst], "aim")) { vtext(&reg[dst]["aim"]) } else { format!("merged from {src}") };
                    dst_sc = json!({"aim": aim, "paths": []});
                }
                let mut dp = strs(vget(&dst_sc, "paths"));
                for p in &src_paths {
                    if !dp.contains(p) {
                        dp.push(p.clone());
                    }
                }
                dst_sc["paths"] = json!(dp);
                reg[dst]["scope"] = dst_sc;
                moved.push(format!("scope ({})", src_paths.iter().map(|p| format!("/{p}")).collect::<Vec<_>>().join(", ")));
            }
            for key in ["handed_over", "used"] {
                if truthy(vget(sr, key)) {
                    let s: BTreeSet<String> = strs(vget(&reg[dst], key)).into_iter().chain(strs(&sr[key])).collect();
                    reg[dst][key] = json!(s.into_iter().collect::<Vec<_>>());
                }
            }
            if let Some(o) = reg.as_object_mut() {
                for orec in o.values_mut() {
                    for (list, field) in [("inherited", "from"), ("delegated", "to"), ("waiting", "owner")] {
                        if let Some(a) = orec.get_mut(list).and_then(|v| v.as_array_mut()) {
                            for item in a.iter_mut() {
                                if item[field] == src {
                                    item[field] = json!(dst);
                                }
                            }
                        }
                    }
                    if vget(vget(orec, "brake"), "from") == src {
                        orec["brake"]["from"] = json!(dst);
                    }
                }
            }
            // Comment (decision): loans know their two sessions by name, so a merge settles them: a loan between the two merged sessions ends (the work is simply the merged chat's), a loan the merged session held from a third moves here and that owner's LENT record follows, and work the merged session had lent out keeps pointing at its owner
            let kept: Vec<Value> = list_of(vget(&reg[dst], "borrowed")).into_iter().filter(|b| b["from"] != src).collect();
            reg[dst]["borrowed"] = json!(kept);
            if vget(vget(&reg[dst], "lent"), "to") == src {
                reg[dst].as_object_mut().unwrap().remove("lent");
            }
            for b in list_of(vget(sr, "borrowed")) {
                if b["from"] == dst {
                    continue;
                }
                let mut bl = list_of(vget(&reg[dst], "borrowed"));
                bl.push(b.clone());
                reg[dst]["borrowed"] = json!(bl);
                let from = vtext(vget(&b, "from"));
                if let Some(lender) = reg.get_mut(&from) {
                    if vget(vget(lender, "lent"), "to") == src {
                        lender["lent"]["to"] = json!(dst);
                    }
                }
            }
            let sl = vget(sr, "lent").clone();
            let sl_to = vtext(vget(&sl, "to"));
            if !sl_to.is_empty() && sl_to != dst && reg.get(&sl_to).is_some() && !truthy(vget(&reg[dst], "lent")) {
                reg[dst]["lent"] = sl.clone();
                if let Some(a) = reg[&sl_to].get_mut("borrowed").and_then(|v| v.as_array_mut()) {
                    for b in a.iter_mut() {
                        if b["from"] == src {
                            b["from"] = json!(dst);
                        }
                    }
                }
            }
            for (list, field, label) in [("inherited", "from", "inherited"), ("delegated", "to", "delegated")] {
                let add: Vec<Value> = list_of(vget(sr, list)).into_iter().filter(|i| i[field] != dst).collect();
                if !add.is_empty() {
                    let mut cur = list_of(vget(&reg[dst], list));
                    let n = add.len();
                    cur.extend(add);
                    reg[dst][list] = json!(cur);
                    moved.push(format!("{label} ({n})"));
                }
            }
            let held_now = strs(vget(vget(&reg[dst], "scope"), "paths"));
            let wait: Vec<Value> = list_of(vget(sr, "waiting")).into_iter().filter(|w| w["owner"] != dst && !(!held_now.is_empty() && !scope_overlap(&[vtext(&w["path"])], &held_now).is_empty())).collect();
            if !wait.is_empty() {
                let mut dw = list_of(vget(&reg[dst], "waiting"));
                let seen: HashSet<(String, String)> = dw.iter().map(|w| (vtext(vget(w, "path")), vtext(vget(w, "owner")))).collect();
                let added: Vec<Value> = wait.into_iter().filter(|w| !seen.contains(&(vtext(vget(w, "path")), vtext(vget(w, "owner"))))).collect();
                if !added.is_empty() {
                    let n = added.len();
                    dw.extend(added);
                    reg[dst]["waiting"] = json!(dw);
                    moved.push(format!("waiting ({n})"));
                }
            }
        }
        if !hist_paths.is_empty() {
            let s: BTreeSet<String> = hist_paths.into_iter().collect();
            moved.push(format!("history ({})", s.iter().map(|p| format!("/{p}")).collect::<Vec<_>>().join(", ")));
        }
        if moved_notes > 0 {
            moved.push(format!("notes ({moved_notes})"));
        }
        if moved_verdicts > 0 {
            moved.push(format!("verdicts ({moved_verdicts})"));
        }
        if !pending.is_empty() {
            for e in &pending {
                let sess = if e.get("session").is_some() { e["session"].clone() } else { json!(src) };
                let kind = if e.get("kind").is_some() { e["kind"].clone() } else { json!("message") };
                log_event(json!({"session": sess, "kind": kind, "to": dst, "text": format!("(sent to {src} before it was merged into you) {}", e.get("text").map(py_str).unwrap_or_default())}));
            }
            moved.push(format!("messages ({})", pending.len()));
        }
        summary = if moved.is_empty() { "empty session record".to_string() } else { moved.join(", ") };
        let _ = save_json(Path::new(&sessions_path()), &reg);
        log_event(json!({"session": dst, "kind": "session merged by the user", "to": dst, "text": format!("merged session {src} into your session ({summary})")}));
    }
    if moved_notes > 0 || moved_verdicts > 0 {
        auto_commit_memory(&json!({"notes": moved_notes, "goal": null, "verdicts": moved_verdicts, "campaigns": []}));
    }
    println!("SESSION MERGED BY THE USER: {src} -> {dst} ({summary})");
    Ok(())
}

/// User-only command: harness.py --workspace <folder> --grant|--revoke <session> <path or glob>.
pub fn grant_cli() -> Result<(), String> {
    let args: Vec<String> = crate::engine::r2::pyutil::sys_argv().into_iter().skip(1).collect();
    let flag = if args.iter().any(|a| a == "--revoke") { "--revoke" } else { "--grant" };
    let i = args.iter().position(|a| a == flag).unwrap_or(0);
    let sess = args.get(i + 1).cloned().unwrap_or_default();
    let pattern = args.get(i + 2).map(|a| a.replace('\\', "/").trim_start_matches('/').to_string()).unwrap_or_default();
    let err = enter_workspace(arg_value("--workspace").as_deref());
    if !err.is_empty() || sess.is_empty() || pattern.is_empty() {
        println!("usage: harness.py --workspace <project folder> --grant <session> <path or glob>   (or --revoke){}", if err.is_empty() { String::new() } else { format!(" | {err}") });
        return Ok(());
    }
    {
        let _lock = state_lock("grant_cli")?;
        let mut gr = load_json(Path::new(&grants_path()), json!({}));
        let mut cur: Vec<String> = strs(vget(&gr, &sess)).into_iter().filter(|p| *p != pattern).collect();
        if flag == "--grant" {
            cur.push(pattern.clone());
        }
        gr[&sess] = json!(cur);
        let _ = save_json(Path::new(&grants_path()), &gr);
    }
    println!("{}: session {sess} {} write access to {pattern} despite other sessions' scopes", if flag == "--grant" { "GRANTED" } else { "REVOKED" }, if flag == "--grant" { "gets" } else { "loses" });
    Ok(())
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    #[link(name = "user32")]
    extern "system" {
        pub fn OpenClipboard(hwnd: *mut c_void) -> i32;
        pub fn EmptyClipboard() -> i32;
        pub fn CloseClipboard() -> i32;
        pub fn SetClipboardData(format: u32, mem: *mut c_void) -> *mut c_void;
    }
    #[link(name = "kernel32")]
    extern "system" {
        pub fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
        pub fn GlobalLock(mem: *mut c_void) -> *mut c_void;
        pub fn GlobalUnlock(mem: *mut c_void) -> i32;
        pub fn GlobalFree(mem: *mut c_void) -> *mut c_void;
        pub fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> *mut c_void;
        pub fn Process32FirstW(snap: *mut c_void, entry: *mut Entry) -> i32;
        pub fn Process32NextW(snap: *mut c_void, entry: *mut Entry) -> i32;
        pub fn CloseHandle(h: *mut c_void) -> i32;
    }
    #[repr(C)]
    pub struct Entry {
        pub dw_size: u32,
        pub cnt_usage: u32,
        pub th32_process_id: u32,
        pub th32_default_heap_id: usize,
        pub th32_module_id: u32,
        pub cnt_threads: u32,
        pub th32_parent_process_id: u32,
        pub pc_pri_class_base: i32,
        pub dw_flags: u32,
        pub sz_exe_file: [u16; 260],
    }
}

/// Retry opening the clipboard a few times with a short wait so a brief lock by another app does not trigger a slow PowerShell fallback, while a permanently held clipboard falls back quickly.
fn retry_clipboard_open<F: FnMut() -> bool>(attempts: usize, wait: std::time::Duration, mut open: F) -> bool {
    for i in 0..attempts {
        if open() {
            return true;
        }
        if i + 1 < attempts && !wait.is_zero() {
            std::thread::sleep(wait);
        }
    }
    false
}

/// Put text on the Windows clipboard as Unicode through the Win32 API. False when the clipboard stays held by another program (or off Windows).
pub fn windows_clipboard_set(text: &str) -> bool {
    #[cfg(windows)]
    unsafe {
        let wide: Vec<u16> = text.replace("\r\n", "\n").replace('\n', "\r\n").encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = wide.len() * 2;
        // Comment (decision): 8 tries x 25 ms (200 ms max) absorbs transient clipboard locks without stalling 2 s before the PowerShell fallback
        if !retry_clipboard_open(8, std::time::Duration::from_millis(25), || win::OpenClipboard(std::ptr::null_mut()) != 0) {
            return false;
        }
        let ok = (|| {
            win::EmptyClipboard();
            let handle = win::GlobalAlloc(0x0002, bytes);
            if handle.is_null() {
                return false;
            }
            let ptr = win::GlobalLock(handle);
            if ptr.is_null() {
                win::GlobalFree(handle);
                return false;
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr() as *const u8, ptr as *mut u8, bytes);
            win::GlobalUnlock(handle);
            if win::SetClipboardData(13, handle).is_null() {
                win::GlobalFree(handle);
                return false;
            }
            true
        })();
        win::CloseClipboard();
        return ok;
    }
    #[cfg(not(windows))]
    {
        let _ = text;
        false
    }
}

/// Write an OSC 52 clipboard sequence directly to the controlling terminal.
pub fn osc52_copy(data: &[u8], tty_path: Option<&str>) -> std::io::Result<(bool, String)> {
    let mut seq = format!("\x1b]52;c;{}\x07", b64encode(data));
    if env("TMUX").map(|t| !t.is_empty()).unwrap_or(false) {
        seq = format!("\x1bPtmux;{}\x1b\\", seq.replace('\x1b', "\x1b\x1b"));
    }
    let mut f = std::fs::OpenOptions::new().write(true).open(tty_path.unwrap_or("/dev/tty"))?;
    f.write_all(seq.as_bytes())?;
    Ok((true, "OSC 52 terminal escape (SSH/TTY clipboard)".into()))
}

fn first_line(b: &[u8], max: usize, rc: Option<i32>) -> String {
    let t = String::from_utf8_lossy(b);
    let l = t.trim().lines().next().map(|s| s.to_string()).unwrap_or_else(|| format!("exit {}", rc.map(|c| c.to_string()).unwrap_or_else(|| "None".into())));
    cprefix(&l, max).to_string()
}

/// (ok, how): put text on the system clipboard through a tool the system already has.
pub fn copy_to_clipboard(text: &str, tty_path: Option<&str>) -> (bool, String) {
    let data = text.as_bytes();
    if cfg!(windows) {
        let mut tries: Vec<String> = vec![];
        if windows_clipboard_set(text) {
            return (true, "the Windows clipboard".into());
        }
        tries.push("the Windows clipboard could not be opened (another program may be holding it)".into());
        let tmp = join(&[&std::env::temp_dir().to_string_lossy(), &format!("harness-clip-{}.txt", super::util::uuid4_hex())]);
        if let Err(e) = std::fs::write(&tmp, data) {
            return (false, e.to_string());
        }
        let cmd = format!("Get-Content -Raw -Encoding UTF8 -LiteralPath '{}' | Set-Clipboard", tmp.replace('\'', "''"));
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-NonInteractive", "-Command", &cmd]).stdin(Stdio::null());
        let r = c.output();
        let _ = std::fs::remove_file(&tmp);
        return match r {
            Ok(o) if o.status.success() => (true, "PowerShell Set-Clipboard".into()),
            Ok(o) => {
                let msg = if !o.stderr.is_empty() { &o.stderr } else { &o.stdout };
                tries.push(format!("PowerShell Set-Clipboard: {}", first_line(msg, 200, o.status.code())));
                (false, tries.join("; "))
            }
            Err(e) => (false, e.to_string()),
        };
    }
    // Comment (constraint): over SSH, X11/Wayland tools fail with no remote DISPLAY or copy to the remote host's RAM instead of the user's local client clipboard; send OSC 52 to /dev/tty first
    let set = |k: &str| env(k).map(|v| !v.is_empty()).unwrap_or(false);
    if set("SSH_CONNECTION") || set("SSH_TTY") {
        if let Ok(r) = osc52_copy(data, tty_path) {
            return r;
        }
    }
    let mut errs: Vec<String> = vec![];
    for cmd in [vec!["pbcopy"], vec!["wl-copy"], vec!["xclip", "-selection", "clipboard"], vec!["xsel", "--clipboard", "--input"]] {
        if which(cmd[0]).is_none() {
            continue;
        }
        // Comment (workaround): Python gave the tool 30 s; std has no wait with a time limit, so the tool runs to its end
        let run = Command::new(cmd[0]).args(&cmd[1..]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().and_then(|mut ch| {
            if let Some(mut si) = ch.stdin.take() {
                si.write_all(data)?;
            }
            ch.wait_with_output()
        });
        match run {
            Ok(o) if o.status.success() => return (true, cmd[0].to_string()),
            Ok(o) => errs.push(format!("{} ({})", cmd[0], first_line(&o.stderr, 160, o.status.code()))),
            Err(e) => return (false, e.to_string()),
        }
    }
    if !set("DISPLAY") && !set("WAYLAND_DISPLAY") {
        if let Ok(r) = osc52_copy(data, tty_path) {
            return r;
        }
    }
    (false, if errs.is_empty() { "no clipboard tool found (install xclip, xsel or wl-copy)".into() } else { errs.join("; ") })
}

/// Every ancestor of a process, from a {pid: parent pid} table; a loop in the table (a recycled pid) ends the walk instead of repeating.
pub fn ancestors(pid: u32, parents: &HashMap<u32, u32>) -> HashSet<u32> {
    let mut seen = HashSet::new();
    let mut p = parents.get(&pid).copied();
    while let Some(x) = p.filter(|x| *x != 0 && !seen.contains(x)) {
        seen.insert(x);
        p = parents.get(&x).copied();
    }
    seen
}

/// {pid: parent pid} for every running process (Windows, through a toolhelp snapshot); empty elsewhere, where Python had no such call.
pub fn process_parents() -> HashMap<u32, u32> {
    #[allow(unused_mut)]
    let mut table = HashMap::new();
    #[cfg(windows)]
    unsafe {
        let snap = win::CreateToolhelp32Snapshot(0x2, 0);
        if snap.is_null() || snap as isize == -1 {
            return table;
        }
        let mut entry: win::Entry = std::mem::zeroed();
        entry.dw_size = std::mem::size_of::<win::Entry>() as u32;
        let mut ok = win::Process32FirstW(snap, &mut entry);
        while ok != 0 {
            table.insert(entry.th32_process_id, entry.th32_parent_process_id);
            ok = win::Process32NextW(snap, &mut entry);
        }
        win::CloseHandle(snap);
    }
    table
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_bits() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let t: HashMap<u32, u32> = [(5, 4), (4, 3), (3, 4)].into_iter().collect();
        assert_eq!(ancestors(5, &t), [4, 3].into_iter().collect());
        assert!(ancestors(9, &t).is_empty());
        let p = std::env::temp_dir().join(format!("r3osc-{}", super::super::util::uuid4_hex()));
        std::fs::write(&p, "").unwrap();
        std::env::remove_var("TMUX");
        let r = osc52_copy(b"hi", Some(&p.to_string_lossy())).unwrap();
        assert!(r.0);
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "\x1b]52;c;aGk=\x07");
        let _ = std::fs::remove_file(&p);
        assert!(!windows_clipboard_set("x") || cfg!(windows));
        let mut n = 0;
        assert!(retry_clipboard_open(5, std::time::Duration::ZERO, || { n += 1; n == 3 }));
        assert_eq!(n, 3);
        let mut m = 0;
        assert!(!retry_clipboard_open(4, std::time::Duration::ZERO, || { m += 1; false }));
        assert_eq!(m, 4);
    }
}
