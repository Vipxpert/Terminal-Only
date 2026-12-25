// /llm_harness/rust/crates/layered-content/src/main.rs
use std::io::{self, BufRead, Read, Write};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--stream") {
        let stdin = io::stdin();
        let mut stdout = io::stdout().lock();
        for line in stdin.lock().lines().map_while(Result::ok) {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let resp = match serde_json::from_str::<serde_json::Value>(trimmed) {
                Ok(req) => layered_content::handle_request(&req),
                Err(e) => serde_json::json!({"ok": false, "error": format!("invalid json: {e}")}),
            };
            let _ = writeln!(stdout, "{}", resp);
            let _ = stdout.flush();
        }
        return;
    }
    let mut raw = String::new();
    let _ = io::stdin().read_to_string(&mut raw);
    let resp = match serde_json::from_str::<serde_json::Value>(raw.trim()) {
        Ok(req) => layered_content::handle_request(&req),
        Err(e) => serde_json::json!({"ok": false, "error": format!("invalid json: {e}")}),
    };
    println!("{resp}");
}
