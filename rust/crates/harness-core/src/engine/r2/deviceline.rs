// /llm_harness/rust/crates/harness-core/src/engine/r2/deviceline.rs
//! A run that failed to reach a device on the private network (ssh, scp, sftp, curl and the like) gets one line under its exit code: the device does not answer and its address may have changed, or, when it refused, that the device is there but the service is not (N059, PM-236).

use regex::Regex;
use std::collections::HashSet;
use std::sync::{LazyLock, Mutex};

static IPV4: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:^|[^0-9.])((?:\d{1,3}\.){3}\d{1,3})(?:[:](\d{1,5}))?(?:[^0-9.]|$)").unwrap());
static PORT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bport (\d{1,5})\b").unwrap());
static SHOWN: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

// Comment (decision): the owner's Banana Pi moved from .30 to .31 by DHCP and ssh said only 'Connection timed out' and exit 1 after 21 s; these are the system's words for a device that is not there (ssh, scp, sftp, curl, Windows sockets)
const NO_ANSWER: [&str; 8] = ["timed out", "no route to host", "network is unreachable", "host is unreachable", "host is down", "did not properly respond", "couldn't connect to server", "could not connect to server"];
const REFUSED: [&str; 2] = ["connection refused", "actively refused"];

/// One failed connection seen in a run's output.
#[derive(Debug, Clone, PartialEq)]
pub struct Failure {
    pub addr: String,
    pub port: Option<String>,
    pub refused: bool,
}

/// True for an IPv4 address on a private or link-local network: 10/8, 172.16/12, 192.168/16, 169.254/16.
pub fn private_v4(addr: &str) -> bool {
    let o: Vec<u16> = addr.split('.').filter_map(|p| p.parse().ok()).collect();
    if o.len() != 4 || o.iter().any(|x| *x > 255) {
        return false;
    }
    o[0] == 10 || (o[0] == 172 && (16..=31).contains(&o[1])) || (o[0] == 192 && o[1] == 168) || (o[0] == 169 && o[1] == 254)
}

/// The private addresses a run's output says it could not reach, each once, in the order seen; a line counts only when it carries the system's words for a failed connection.
pub fn connect_failures(output: &str) -> Vec<Failure> {
    let mut out: Vec<Failure> = vec![];
    for line in output.lines() {
        let low = line.to_lowercase();
        let refused = REFUSED.iter().any(|w| low.contains(w));
        if !refused && !NO_ANSWER.iter().any(|w| low.contains(w)) {
            continue;
        }
        for c in IPV4.captures_iter(line) {
            let addr = c[1].to_string();
            if !private_v4(&addr) || out.iter().any(|f| f.addr == addr) {
                continue;
            }
            let port = c.get(2).map(|m| m.as_str().to_string()).or_else(|| PORT.captures(line).map(|p| p[1].to_string()));
            out.push(Failure { addr, port, refused });
        }
    }
    out
}

/// The line printed for one failure.
pub fn device_line(f: &Failure) -> String {
    if f.refused {
        let svc = f.port.as_ref().map_or("the service".to_string(), |p| format!("the service on port {p}"));
        format!("  -> the device at {} answered but refused the connection: it is on, but {} is not running or not open to you; check that service before running this again.", f.addr, svc)
    } else {
        format!("  -> the device at {} does not answer; it may be off, or its address changed (a router can hand out a new one); check it before running this again.", f.addr)
    }
}

/// The lines for a run, at most one per address not in `seen` (which they join); none when the run did not fail.
pub fn device_notes(output: &str, failed: bool, seen: &mut HashSet<String>) -> Vec<String> {
    if !failed {
        return vec![];
    }
    connect_failures(output).into_iter().filter(|f| seen.insert(f.addr.clone())).map(|f| device_line(&f)).collect()
}

// Comment (constraint): each script is a new process, so 'once per address and prompt' keeps the addresses already named in a machine-local file keyed by the chat and its prompt; a manual chat has no prompt mark, so there it is once per script
/// device_notes printed under a run's exit code, once per address and prompt.
pub fn print_device_notes(output: &str, failed: bool) {
    if !failed {
        return;
    }
    let mark = crate::engine::r4::host::prompt_mark();
    let key = if mark.is_empty() { String::new() } else { format!("{}:{}", crate::engine::r3::host_session_id(), mark) };
    let path = std::env::temp_dir().join("llm_harness_device_notes.json");
    let mut shown = SHOWN.lock().unwrap();
    if !key.is_empty() {
        let v: serde_json::Value = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        if v.get("key").and_then(|k| k.as_str()) == Some(key.as_str()) {
            shown.extend(v.get("addrs").and_then(|a| a.as_array()).into_iter().flatten().filter_map(|a| a.as_str().map(String::from)));
        }
    }
    let lines = device_notes(output, true, &mut shown);
    for l in &lines {
        crate::engine::common::print(l);
    }
    if !lines.is_empty() && !key.is_empty() {
        let _ = std::fs::write(&path, serde_json::json!({"key": key, "addrs": shown.iter().collect::<Vec<_>>()}).to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SSH_TIMEOUT: &str = "ssh: connect to host 192.168.50.30 port 22: Connection timed out";
    const SCP_NOROUTE: &str = "ssh: connect to host 10.0.0.7 port 22: No route to host\r\nlost connection";
    const CURL_TIMEOUT: &str = "curl: (28) Failed to connect to 172.20.1.5 port 8080 after 21003 ms: Timed out";
    const CURL_REFUSED: &str = "curl: (7) Failed to connect to 192.168.1.2 port 80 after 0 ms: Connection refused";
    const WIN_REFUSED: &str = "No connection could be made because the target machine actively refused it. 192.168.1.9:5000";
    const WIN_TIMEOUT: &str = "A connection attempt failed because the connected party did not properly respond after a period of time 169.254.3.4:22";

    #[test]
    fn a_private_device_that_does_not_answer_gets_one_line() {
        for (out, addr) in [(SSH_TIMEOUT, "192.168.50.30"), (SCP_NOROUTE, "10.0.0.7"), (CURL_TIMEOUT, "172.20.1.5"), (WIN_TIMEOUT, "169.254.3.4")] {
            let n = device_notes(out, true, &mut HashSet::new());
            assert_eq!(n, vec![format!("  -> the device at {addr} does not answer; it may be off, or its address changed (a router can hand out a new one); check it before running this again.")], "{out}");
        }
    }

    #[test]
    fn a_refusal_says_the_device_is_there_but_the_service_is_not() {
        assert_eq!(device_notes(CURL_REFUSED, true, &mut HashSet::new()), vec!["  -> the device at 192.168.1.2 answered but refused the connection: it is on, but the service on port 80 is not running or not open to you; check that service before running this again.".to_string()]);
        assert!(device_notes(WIN_REFUSED, true, &mut HashSet::new())[0].contains("192.168.1.9 answered but refused") && device_notes(WIN_REFUSED, true, &mut HashSet::new())[0].contains("port 5000"));
    }

    #[test]
    fn public_addresses_success_and_plain_mentions_get_nothing() {
        let none = |o: &str, failed: bool| device_notes(o, failed, &mut HashSet::new()).is_empty();
        assert!(none("ssh: connect to host 8.8.8.8 port 22: Connection timed out", true), "public");
        assert!(none("curl: (28) Failed to connect to 172.32.0.1 port 80: Timed out", true), "172.32 is public");
        assert!(none(SSH_TIMEOUT, false), "a run that succeeded");
        assert!(none("deploying to 192.168.50.30\nPermission denied (publickey).", true), "no connect failure words");
        assert!(none("ssh: connect to host bpi.local port 22: Connection timed out", true), "a name, not an address");
        assert!(none("ssh: connect to host 192.168.1.300 port 22: Connection timed out", true), "not an address");
    }

    #[test]
    fn each_address_is_named_once() {
        let mut seen = HashSet::new();
        let twice = format!("{SSH_TIMEOUT}\n{SSH_TIMEOUT}\n{CURL_TIMEOUT}");
        assert_eq!(device_notes(&twice, true, &mut seen).len(), 2);
        assert!(device_notes(SSH_TIMEOUT, true, &mut seen).is_empty(), "already named in this prompt");
    }
}
