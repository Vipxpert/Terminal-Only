// /llm_harness/rust/crates/harness-core/src/engine/r1/lan.rs
//! N059: LAN device address rediscovery (Slices 1 & 2).
//!
//! When an SSH/network @RUN fails against a private LAN IPv4 address (e.g. a device moved by DHCP
//! from 192.168.50.30 to .31), prints a clear diagnostic line naming any disconnected project drive
//! and checks this machine's local ARP/neighbour table for the device's previously recorded hardware
//! address (MAC) to SUGGEST the new address. Never scans the network and never auto-switches targets.

use super::io::{load_json, save_json};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::process::Command;

/// True only for RFC 1918 private LAN IPv4 addresses and 169.254.0.0/16 link-local addresses.
/// Public IPs and loopback (127.x) return false so they never trigger LAN DHCP hints.
pub fn is_private_ipv4(ip: &str) -> bool {
    let Ok(addr) = ip.trim().parse::<Ipv4Addr>() else {
        return false;
    };
    addr.is_private() || addr.is_link_local()
}

/// True when `cmd` invokes an SSH or local-network client where DHCP address drift applies.
pub fn is_lan_network_cmd(cmd: &str) -> bool {
    let first = cmd
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim_matches(|c| c == '"' || c == '\'')
        .to_ascii_lowercase();
    let base = first
        .rsplit(|c| c == '/' || c == '\\')
        .next()
        .unwrap_or(&first)
        .trim_end_matches(".exe");
    matches!(base, "ssh" | "scp" | "sftp" | "rsync" | "sshfs" | "ping" | "curl")
}

/// Extract the first private IPv4 literal appearing in `cmd` (e.g. `user@192.168.50.30`, `192.168.50.30:22`).
pub fn extract_private_ipv4(cmd: &str) -> Option<String> {
    for tok in cmd.split(|c: char| !(c.is_ascii_digit() || c == '.')) {
        if tok.chars().filter(|&c| c == '.').count() == 3 && is_private_ipv4(tok) {
            return Some(tok.to_string());
        }
    }
    None
}

/// Normalize a MAC address (`aa-bb-cc-dd-ee-ff` or `AA:BB:...`) to lowercase colon form.
/// Returns `None` for broadcast (`ff:ff:ff:ff:ff:ff`) or zero/invalid MACs.
pub fn normalize_mac(raw: &str) -> Option<String> {
    let clean = raw.trim().replace('-', ":").to_ascii_lowercase();
    let parts: Vec<&str> = clean.split(':').collect();
    if parts.len() != 6 || !parts.iter().all(|p| (1..=2).contains(&p.len()) && p.chars().all(|c| c.is_ascii_hexdigit())) {
        return None;
    }
    let norm: Vec<String> = parts.iter().map(|p| format!("{:0>2}", p)).collect();
    let mac = norm.join(":");
    if mac == "ff:ff:ff:ff:ff:ff" || mac == "00:00:00:00:00:00" {
        return None;
    }
    Some(mac)
}

/// Parse OS neighbour table output (`arp -a` on Windows/macOS, `ip neigh` on Linux) into `ip -> mac`.
pub fn parse_neighbor_table(raw: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for line in raw.lines() {
        let mut ip: Option<String> = None;
        let mut mac: Option<String> = None;
        for tok in line.split_whitespace() {
            let stripped = tok.trim_matches(|c| c == '(' || c == ')' || c == ',');
            if ip.is_none() && stripped.chars().filter(|&c| c == '.').count() == 3 && is_private_ipv4(stripped) {
                ip = Some(stripped.to_string());
            } else if mac.is_none() {
                if let Some(m) = normalize_mac(stripped) {
                    mac = Some(m);
                }
            }
        }
        if let (Some(i), Some(m)) = (ip, mac) {
            map.insert(i, m);
        }
    }
    map
}

/// Read this computer's local ARP/neighbour table without performing any network scan.
pub fn read_local_neighbor_table() -> BTreeMap<String, String> {
    #[cfg(windows)]
    {
        if let Ok(out) = Command::new("arp").arg("-a").output() {
            if out.status.success() {
                return parse_neighbor_table(&String::from_utf8_lossy(&out.stdout));
            }
        }
        BTreeMap::new()
    }
    #[cfg(not(windows))]
    {
        if let Ok(out) = Command::new("ip").arg("neigh").output() {
            if out.status.success() {
                let parsed = parse_neighbor_table(&String::from_utf8_lossy(&out.stdout));
                if !parsed.is_empty() {
                    return parsed;
                }
            }
        }
        if let Ok(out) = Command::new("arp").arg("-an").output() {
            if out.status.success() {
                return parse_neighbor_table(&String::from_utf8_lossy(&out.stdout));
            }
        }
        BTreeMap::new()
    }
}

/// Machine-local path for remembered LAN IP <-> MAC pairs (never committed to any project repo).
pub fn lan_devices_path() -> PathBuf {
    if let Ok(custom) = std::env::var("LLM_HARNESS_LAN_DB") {
        if !custom.trim().is_empty() {
            return PathBuf::from(custom);
        }
    }
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".llm_harness").join("lan_devices.json")
}

/// Record `ip -> mac` from `neighbors` into the machine-local store after a successful SSH/network run.
pub fn remember_device_from_neighbors(
    ip: &str,
    neighbors: &BTreeMap<String, String>,
    db_path: &std::path::Path,
) -> Option<String> {
    if !is_private_ipv4(ip) {
        return None;
    }
    let mac = neighbors.get(ip)?.clone();
    let p_str = db_path.to_string_lossy().into_owned();
    let mut doc = load_json(&p_str, json!({"ip_to_mac": {}, "dhcp_tip_shown": false}));
    if !doc.get("ip_to_mac").map(Value::is_object).unwrap_or(false) {
        doc["ip_to_mac"] = json!({});
    }
    doc["ip_to_mac"][ip] = json!(mac);
    if let Some(parent) = db_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    save_json(&p_str, &doc);
    Some(mac)
}

/// Diagnose a failed `@RUN` command against a private LAN IP using only the local neighbour table.
/// Returns `None` for public IPs or non-network commands.
pub fn diagnose_lan_failure_with(
    cmd: &str,
    drive_hint: Option<&str>,
    neighbors: &BTreeMap<String, String>,
    db_path: &std::path::Path,
) -> Option<String> {
    if !is_lan_network_cmd(cmd) {
        return None;
    }
    let ip = extract_private_ipv4(cmd)?;
    let p_str = db_path.to_string_lossy().into_owned();
    let mut doc = load_json(&p_str, json!({"ip_to_mac": {}, "dhcp_tip_shown": false}));
    let known_mac = doc
        .get("ip_to_mac")
        .and_then(|m| m.get(&ip))
        .and_then(Value::as_str)
        .map(String::from);

    let drive_note = drive_hint
        .filter(|d| !d.trim().is_empty())
        .map(|d| format!("; project drive {d} may be disconnected"))
        .unwrap_or_default();

    let mut msg = format!(
        "  [LAN] {ip} did not answer — its local address may have changed (DHCP); check it is powered on{drive_note}"
    );

    if let Some(mac) = known_mac {
        if let Some((new_ip, _)) = neighbors.iter().find(|(cand_ip, cand_mac)| *cand_mac == &mac && cand_ip.as_str() != ip.as_str()) {
            // Comment (invariant): never auto-switch target IP (another device could hold the old IP and steal credentials); suggest only and keep ssh host-key verification intact
            msg.push_str(&format!(
                " | same device ({mac}) now appears at {new_ip} in this machine's neighbour table — SUGGEST trying {new_ip} (never auto-switched; keep ssh host-key check on)"
            ));
            let tip_shown = doc.get("dhcp_tip_shown").and_then(Value::as_bool).unwrap_or(false);
            if !tip_shown {
                msg.push_str(&format!(
                    " | lasting fix: reserve a fixed DHCP address for {mac} in your router"
                ));
                doc["dhcp_tip_shown"] = json!(true);
                if let Some(parent) = db_path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                save_json(&p_str, &doc);
            }
        }
    }
    Some(msg)
}

/// Hook called after `@RUN` completes: remembers MAC on successful private-IP network runs,
/// or returns a diagnostic hint line on failure.
// Comment (decision): 2026-12-28: '[LAN] did not answer' stood under 'Connection closed by <ip>', which the device itself had sent, and it had the owner's chat suspect a changed address; only output that shows no answer gets the hint
pub fn handle_run_lan_hook(cmd: &str, succeeded: bool, out: &str, drive_hint: Option<&str>) -> Option<String> {
    if !is_lan_network_cmd(cmd) {
        return None;
    }
    let ip = extract_private_ipv4(cmd)?;
    let neighbors = read_local_neighbor_table();
    let db = lan_devices_path();
    if succeeded {
        let _ = remember_device_from_neighbors(&ip, &neighbors, &db);
        None
    } else if shows_no_answer(out) {
        diagnose_lan_failure_with(cmd, drive_hint, &neighbors, &db)
    } else {
        None
    }
}

/// Whether a failed command's output says the device could not be reached, not that it answered and refused.
fn shows_no_answer(out: &str) -> bool {
    static RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)timed out|no route to host|unreachable|host is down|100% (?:packet )?loss|could(?: not|n't) connect to server|failed to connect to").unwrap());
    RE.is_match(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_that_closed_the_connection_did_answer() {
        for l in ["Connection closed by 192.168.50.31 port 22", "Permission denied, please try again.", "ssh: connect to host 192.168.50.31 port 22: Connection refused", ""] {
            assert!(!shows_no_answer(l), "{l}");
        }
        for l in ["ssh: connect to host 192.168.50.31 port 22: Connection timed out", "No route to host", "Destination host unreachable."] {
            assert!(shows_no_answer(l), "{l}");
        }
    }

    #[test]
    fn fake_neighbor_table_suggests_moved_ip_31_for_failed_30() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let db = std::env::temp_dir().join(format!("lan_n059_{nanos}.json"));

        // 1. Successful ssh to 192.168.50.30 records its MAC from the neighbour table
        let before = parse_neighbor_table("  192.168.50.30   aa-bb-cc-dd-ee-01   dynamic\n");
        assert_eq!(
            remember_device_from_neighbors("192.168.50.30", &before, &db).as_deref(),
            Some("aa:bb:cc:dd:ee:01")
        );

        // 2. Device moves by DHCP to .31 -> failed ssh to .30 suggests .31 and names router fix once
        let after = parse_neighbor_table("192.168.50.31 dev eth0 lladdr aa:bb:cc:dd:ee:01 REACHABLE\n");
        let hint1 = diagnose_lan_failure_with("ssh pi@192.168.50.30 ls", Some("X:"), &after, &db)
            .expect("private IP failure must produce hint");
        assert!(hint1.contains("192.168.50.30 did not answer"), "{hint1}");
        assert!(hint1.contains("project drive X:"), "{hint1}");
        assert!(hint1.contains("SUGGEST trying 192.168.50.31"), "{hint1}");
        assert!(hint1.contains("reserve a fixed DHCP address"), "{hint1}");

        // Second failure does not repeat the one-time router reservation tip
        let hint2 = diagnose_lan_failure_with("ssh pi@192.168.50.30 ls", None, &after, &db).unwrap();
        assert!(hint2.contains("SUGGEST trying 192.168.50.31"), "{hint2}");
        assert!(!hint2.contains("reserve a fixed DHCP address"), "{hint2}");

        // 3. Unknown device gets Slice 1 notice, no moved-IP suggestion
        let unk = diagnose_lan_failure_with("ssh pi@192.168.50.99 ls", None, &after, &db).unwrap();
        assert!(unk.contains("192.168.50.99 did not answer"), "{unk}");
        assert!(!unk.contains("SUGGEST"), "unknown device must not suggest an IP: {unk}");

        // 4. Public address gets NO hint at all
        assert!(diagnose_lan_failure_with("ssh user@8.8.8.8 ls", None, &after, &db).is_none());

        let _ = std::fs::remove_file(&db);
    }
}
