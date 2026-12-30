// /llm_harness/rust/crates/harness-mcp/tests/tools.rs
//! Integration tests for `harness_mcp::reads` (`probe`, `grep`, `view`).

use harness_mcp::journal::{sha256_hex, PAGE_CHAR_LIMIT};
use harness_mcp::run::RunConfig;
use harness_mcp::{edits, reads, Run};
use std::collections::BTreeMap;
use serde_json::{json, Value};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;

static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let n = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "harness-mcp-reads-{label}-{}-{n}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn make_run(base: &Path, id: &str) -> Run {
    let root = base.join(id).join("workspace");
    let state = base.join(id).join("state");
    fs::create_dir_all(&root).expect("create workspace");
    fs::create_dir_all(&state).expect("create state");
    Run {
        id: id.to_string(),
        root,
        state,
    }
}

fn call_ok(run: &Run, tool: &str, args: Value) -> Value {
    reads::call(run, tool, &args)
        .expect("tool should belong to reads")
        .expect("tool call should succeed")
}

fn call_err(run: &Run, tool: &str, args: Value) -> String {
    reads::call(run, tool, &args)
        .expect("tool should belong to reads")
        .expect_err("tool call should be refused")
}

#[test]
fn tools_contract_and_unknown_dispatch() {
    let tmp = TempDir::new("contract");
    let run = make_run(&tmp.0, "run-1");

    let specs = reads::tools();
    let names: Vec<&str> = specs
        .iter()
        .map(|s| s["name"].as_str().expect("tool name"))
        .collect();
    assert_eq!(names, vec!["probe", "grep", "view", "find"]);
    for spec in &specs {
        assert!(spec["description"].as_str().is_some_and(|d| !d.is_empty()));
        assert!(spec["inputSchema"].is_object());
    }

    assert!(reads::call(&run, "scoped_edit", &json!({})).is_none());
    assert!(reads::call(&run, "undo", &json!({})).is_none());
}

#[test]
fn probe_all_line_range_symbol_and_sha256_hash() {
    let tmp = TempDir::new("probe");
    let run = make_run(&tmp.0, "run-1");
    let src_dir = run.root.join("src");
    fs::create_dir_all(&src_dir).unwrap();

    let content = "\
fn alpha() -> i32 {
    1
}

fn beta() -> i32 {
    2
}
";
    fs::write(src_dir.join("demo.rs"), content).unwrap();
    let expected_hash = sha256_hex(content.as_bytes());

    let whole = call_ok(&run, "probe", json!({ "path": "src/demo.rs", "all": true }));
    assert_eq!(whole["hash"], expected_hash);
    assert_eq!(whole["total_lines"], 7);
    assert_eq!(whole["start_line"], 1);
    assert_eq!(whole["end_line"], 7);
    assert_eq!(whole["part"], 1);
    assert_eq!(whole["total_parts"], 1);
    assert!(whole["cursor"].is_null());
    let whole_text = whole["text"].as_str().unwrap();
    assert!(whole_text.contains("   1 | fn alpha() -> i32 {"));
    assert!(whole_text.contains("   5 | fn beta() -> i32 {"));

    let range = call_ok(
        &run,
        "probe",
        json!({ "path": "src/demo.rs", "start_line": 2, "end_line": 4 }),
    );
    assert_eq!(range["hash"], expected_hash);
    assert_eq!(range["start_line"], 2);
    assert_eq!(range["end_line"], 4);
    let range_text = range["text"].as_str().unwrap();
    assert!(range_text.contains("   2 |     1"));
    assert!(range_text.contains("   3 | }"));
    assert!(!range_text.contains("fn alpha"));
    assert!(!range_text.contains("fn beta"));

    let sym = call_ok(
        &run,
        "probe",
        json!({ "path": "src/demo.rs", "symbol": "beta" }),
    );
    assert_eq!(sym["hash"], expected_hash);
    assert_eq!(sym["start_line"], 5);
    assert_eq!(sym["end_line"], 7);
    let sym_text = sym["text"].as_str().unwrap();
    assert!(sym_text.contains("   5 | fn beta() -> i32 {"));
    assert!(sym_text.contains("   6 |     2"));
    assert!(!sym_text.contains("alpha"));

    let _ = call_err(
        &run,
        "probe",
        json!({ "path": "src/demo.rs", "symbol": "nonexistent" }),
    );
    let _ = call_err(
        &run,
        "probe",
        json!({ "path": "src/demo.rs", "symbol": "beta", "start_line": 1 }),
    );
}

#[test]
fn grep_pattern_globs_and_case_insensitive() {
    let tmp = TempDir::new("grep");
    let run = make_run(&tmp.0, "run-1");
    fs::create_dir_all(run.root.join("src")).unwrap();
    fs::create_dir_all(run.root.join("sub")).unwrap();

    fs::write(run.root.join("src/a.rs"), "let needle = 1;\nlet other = 2;\n").unwrap();
    fs::write(run.root.join("src/b.txt"), "NEEDLE in text\n").unwrap();
    fs::write(run.root.join("sub/c.rs"), "const x = needle;\n").unwrap();

    let rs_only = call_ok(
        &run,
        "grep",
        json!({ "pattern": "needle", "globs": ["*.rs"] }),
    );
    assert_eq!(rs_only["total_matches"], 2);
    assert_eq!(rs_only["files_searched"], 2);
    let text = rs_only["text"].as_str().unwrap();
    assert!(text.contains("src/a.rs:1: let needle = 1;"));
    assert!(text.contains("sub/c.rs:1: const x = needle;"));
    assert!(!text.contains("src/b.txt"));

    let ci = call_ok(
        &run,
        "grep",
        json!({ "pattern": "needle", "case_insensitive": true }),
    );
    assert_eq!(ci["total_matches"], 3);
    assert!(ci["text"].as_str().unwrap().contains("src/b.txt:1: NEEDLE in text"));
}

#[test]
fn view_returns_base64_image_with_mime_type() {
    let tmp = TempDir::new("view");
    let run = make_run(&tmp.0, "run-1");
    fs::create_dir_all(run.root.join("shots")).unwrap();

    let png_bytes: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    fs::write(run.root.join("shots/screen.png"), png_bytes).unwrap();

    let res = call_ok(&run, "view", json!({ "path": "shots/screen.png" }));
    assert_eq!(res["path"], "shots/screen.png");
    assert_eq!(res["byte_len"], png_bytes.len());
    assert_eq!(res["sha256"], sha256_hex(png_bytes));
    assert_eq!(res["image"]["mimeType"], "image/png");
    assert_eq!(res["image"]["data"], "iVBORw0KGgo=");

    let svg_bytes = b"<svg/>";
    fs::write(run.root.join("shots/icon.svg"), svg_bytes).unwrap();
    let svg_res = call_ok(&run, "view", json!({ "path": "shots/icon.svg" }));
    assert_eq!(svg_res["image"]["mimeType"], "image/svg+xml");
    assert_eq!(svg_res["image"]["data"], "PHN2Zy8+");

    fs::write(run.root.join("notes.txt"), "not an image").unwrap();
    let _ = call_err(&run, "view", json!({ "path": "notes.txt" }));
}

#[test]
fn long_result_paginates_past_40k_and_loses_nothing() {
    let tmp = TempDir::new("paginate");
    let run = make_run(&tmp.0, "run-1");

    let line_count = 1_200usize;
    let mut content = String::new();
    let mut expected_probe = String::new();
    let mut expected_grep = String::new();
    for i in 1..=line_count {
        let line = format!("row-{i:04}-payload-abcdefghijklmnopqrstuvwxyz-0123456789");
        let _ = writeln!(content, "{line}");
        if i > 1 {
            expected_probe.push('\n');
            expected_grep.push('\n');
        }
        let _ = write!(expected_probe, "{i:>4} | {line}");
        let _ = write!(expected_grep, "big.txt:{i}: {line}");
    }
    assert!(expected_probe.chars().count() > PAGE_CHAR_LIMIT);
    assert!(expected_grep.chars().count() > PAGE_CHAR_LIMIT);
    fs::write(run.root.join("big.txt"), &content).unwrap();

    // Probe: collect every part via cursor and verify zero characters lost.
    let first = call_ok(&run, "probe", json!({ "path": "big.txt", "all": true }));
    let total_chars = first["total_chars"].as_u64().unwrap() as usize;
    let total_parts = first["total_parts"].as_u64().unwrap() as usize;
    assert_eq!(total_chars, expected_probe.chars().count());
    assert!(total_parts >= 2);
    assert_eq!(first["part"], 1);
    assert!(first["text"].as_str().unwrap().chars().count() <= PAGE_CHAR_LIMIT);

    let mut reassembled = first["text"].as_str().unwrap().to_string();
    let mut next = first["cursor"].as_str().map(String::from);
    let mut expected_part = 2usize;
    while let Some(cur) = next {
        let page = call_ok(&run, "probe", json!({ "cursor": cur }));
        assert_eq!(page["part"].as_u64().unwrap() as usize, expected_part);
        assert_eq!(page["total_parts"].as_u64().unwrap() as usize, total_parts);
        assert_eq!(page["total_chars"].as_u64().unwrap() as usize, total_chars);
        let chunk = page["text"].as_str().unwrap();
        assert!(chunk.chars().count() <= PAGE_CHAR_LIMIT);
        reassembled.push_str(chunk);
        next = page["cursor"].as_str().map(String::from);
        expected_part += 1;
    }
    assert_eq!(expected_part - 1, total_parts);
    assert_eq!(reassembled, expected_probe);

    // Grep: collect every part via cursor and verify zero matches lost.
    let g_first = call_ok(&run, "grep", json!({ "pattern": "row-\\d{4}-payload" }));
    assert_eq!(g_first["total_matches"].as_u64().unwrap() as usize, line_count);
    let g_total_parts = g_first["total_parts"].as_u64().unwrap() as usize;
    assert!(g_total_parts >= 2);
    let mut g_reassembled = g_first["text"].as_str().unwrap().to_string();
    let mut g_next = g_first["cursor"].as_str().map(String::from);
    while let Some(cur) = g_next {
        let page = call_ok(&run, "grep", json!({ "cursor": cur }));
        g_reassembled.push_str(page["text"].as_str().unwrap());
        g_next = page["cursor"].as_str().map(String::from);
    }
    assert_eq!(g_reassembled, expected_grep);

    // Cursors live under run.state, never under run.root.
    assert!(run.state.join("cursors").is_dir());
    let root_entries: Vec<_> = fs::read_dir(&run.root).unwrap().collect();
    assert_eq!(root_entries.len(), 1);
}

#[test]
fn binary_file_is_named_and_not_dumped() {
    let tmp = TempDir::new("binary");
    let run = make_run(&tmp.0, "run-1");
    fs::create_dir_all(run.root.join("assets")).unwrap();

    let bin_bytes: &[u8] = &[0x00, 0xFF, 0xFE, 0x89, b'B', b'I', b'N', 0x01, 0x02];
    fs::write(run.root.join("assets/data.bin"), bin_bytes).unwrap();
    fs::write(run.root.join("hello.txt"), "BIN marker in text\n").unwrap();

    let probed = call_ok(&run, "probe", json!({ "path": "assets/data.bin" }));
    assert_eq!(probed["binary"], true);
    assert_eq!(probed["path"], "assets/data.bin");
    assert_eq!(probed["byte_len"], bin_bytes.len());
    assert_eq!(probed["hash"], sha256_hex(bin_bytes));
    assert!(probed.get("text").is_none());

    let grepped = call_ok(&run, "grep", json!({ "pattern": "BIN" }));
    assert_eq!(grepped["total_matches"], 1);
    assert_eq!(grepped["text"], "hello.txt:1: BIN marker in text");
    let bins: Vec<&str> = grepped["binary_files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(bins, vec!["assets/data.bin"]);
}

#[test]
fn escaping_paths_and_symlinks_are_refused() {
    let tmp = TempDir::new("escape");
    let run = make_run(&tmp.0, "run-1");

    let outside = tmp.0.join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("secret.txt"), "TOP_SECRET_VALUE\n").unwrap();
    fs::write(
        outside.join("secret.png"),
        &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A],
    )
    .unwrap();
    fs::write(run.root.join("inside.txt"), "SAFE_VALUE\n").unwrap();

    let _ = call_err(&run, "probe", json!({ "path": "../outside/secret.txt" }));
    let _ = call_err(&run, "probe", json!({ "path": "/etc/passwd" }));
    let _ = call_err(&run, "view", json!({ "path": "../outside/secret.png" }));
    let _ = call_err(
        &run,
        "grep",
        json!({ "pattern": "TOP_SECRET", "globs": ["../outside/*"] }),
    );
    let _ = call_err(
        &run,
        "grep",
        json!({ "pattern": "TOP_SECRET", "globs": ["/etc/*"] }),
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;

        symlink(outside.join("secret.txt"), run.root.join("link_file.txt")).unwrap();
        symlink(outside.join("secret.png"), run.root.join("link_img.png")).unwrap();
        symlink(&outside, run.root.join("link_dir")).unwrap();

        let _ = call_err(&run, "probe", json!({ "path": "link_file.txt" }));
        let _ = call_err(&run, "probe", json!({ "path": "link_dir/secret.txt" }));
        let _ = call_err(&run, "view", json!({ "path": "link_img.png" }));

        let g = call_ok(&run, "grep", json!({ "pattern": "TOP_SECRET_VALUE" }));
        assert_eq!(g["total_matches"], 0);
        assert_eq!(g["text"], "");

        let g_safe = call_ok(&run, "grep", json!({ "pattern": "SAFE_VALUE" }));
        assert_eq!(g_safe["total_matches"], 1);
        assert_eq!(g_safe["text"], "inside.txt:1: SAFE_VALUE");
    }
}

#[test]
fn two_runs_never_see_each_other() {
    let tmp = TempDir::new("isolation");
    let run_a = make_run(&tmp.0, "run-a");
    let run_b = make_run(&tmp.0, "run-b");

    let mut big_a = String::new();
    for i in 1..=1_000usize {
        let _ = writeln!(big_a, "ALPHA_ONLY_LINE_{i:04}_abcdefghijklmnopqrstuvwxyz_0123456789");
    }
    fs::write(run_a.root.join("shared.txt"), &big_a).unwrap();
    fs::write(run_b.root.join("shared.txt"), "BETA_ONLY_CONTENT\n").unwrap();

    // Concurrent reads across two threads with separate Run values never leak across runs.
    let ra = run_a.clone();
    let rb = run_b.clone();
    let ta = thread::spawn(move || {
        for _ in 0..10 {
            let p = call_ok(&ra, "probe", json!({ "path": "shared.txt", "start_line": 1, "end_line": 3 }));
            let t = p["text"].as_str().unwrap();
            assert!(t.contains("ALPHA_ONLY_LINE_0001"));
            assert!(!t.contains("BETA_ONLY"));

            let g = call_ok(&ra, "grep", json!({ "pattern": "BETA_ONLY" }));
            assert_eq!(g["total_matches"], 0);
        }
    });
    let tb = thread::spawn(move || {
        for _ in 0..10 {
            let p = call_ok(&rb, "probe", json!({ "path": "shared.txt", "all": true }));
            let t = p["text"].as_str().unwrap();
            assert!(t.contains("BETA_ONLY_CONTENT"));
            assert!(!t.contains("ALPHA_ONLY"));

            let g = call_ok(&rb, "grep", json!({ "pattern": "ALPHA_ONLY" }));
            assert_eq!(g["total_matches"], 0);
        }
    });
    ta.join().unwrap();
    tb.join().unwrap();

    // A pagination cursor generated by run_a cannot be read by run_b.
    let paged_a = call_ok(&run_a, "probe", json!({ "path": "shared.txt", "all": true }));
    let cursor_a = paged_a["cursor"]
        .as_str()
        .expect("run_a probe should produce a pagination cursor");
    let _ = call_err(&run_b, "probe", json!({ "cursor": cursor_a }));
    let _ = call_err(&run_b, "grep", json!({ "cursor": cursor_a }));

    // Cross-run path traversal is refused.
    let _ = call_err(&run_a, "probe", json!({ "path": "../run-b/workspace/shared.txt" }));
}

#[test]
fn probe_and_view_refuse_files_past_10mb_and_name_size() {
    let tmp = TempDir::new("size_limit");
    let run = make_run(&tmp.0, "run-1");

    let over_10mb: u64 = 10 * 1024 * 1024 + 1;
    let huge_txt = fs::File::create(run.root.join("huge.txt")).unwrap();
    huge_txt.set_len(over_10mb).unwrap();
    let err = call_err(&run, "probe", json!({ "path": "huge.txt", "all": true }));
    assert!(err.contains("10485761"), "expected actual size in error: {err}");
    assert!(err.contains("10485760"), "expected 10 MB limit in error: {err}");

    let huge_png = fs::File::create(run.root.join("huge.png")).unwrap();
    huge_png.set_len(over_10mb).unwrap();
    let v_err = call_err(&run, "view", json!({ "path": "huge.png" }));
    assert!(v_err.contains("10485761"), "expected actual size in error: {v_err}");
}

#[test]
fn probe_cursor_reuses_hash_when_unchanged_and_rehashes_on_change() {
    let tmp = TempDir::new("cursor_cache");
    let run = make_run(&tmp.0, "run-1");

    let mut content = String::new();
    for i in 1..=1_100usize {
        let _ = writeln!(content, "cache-line-{i:04}-abcdefghijklmnopqrstuvwxyz-0123456789");
    }
    fs::write(run.root.join("big.txt"), &content).unwrap();

    let first = call_ok(&run, "probe", json!({ "path": "big.txt", "all": true }));
    let hash1 = first["hash"].as_str().unwrap().to_string();
    let cursor = first["cursor"].as_str().expect("expected pagination cursor").to_string();

    let page2 = call_ok(&run, "probe", json!({ "path": "big.txt", "cursor": cursor }));
    assert_eq!(page2["hash"], hash1);
    assert_eq!(page2["hash_cached"], true);

    let updated = format!("{content}appended-after-page-1\n");
    fs::write(run.root.join("big.txt"), &updated).unwrap();
    let hash2 = sha256_hex(updated.as_bytes());
    assert_ne!(hash2, hash1);

    let page2_changed = call_ok(&run, "probe", json!({ "path": "big.txt", "cursor": cursor }));
    assert_eq!(page2_changed["hash"], hash2);
    assert_eq!(page2_changed["hash_cached"], false);

    let page2_recached = call_ok(&run, "probe", json!({ "path": "big.txt", "cursor": cursor }));
    assert_eq!(page2_recached["hash"], hash2);
    assert_eq!(page2_recached["hash_cached"], true);
}

#[test]
fn grep_skips_git_dirs_and_files_past_2mb() {
    let tmp = TempDir::new("grep_skips");
    let run = make_run(&tmp.0, "run-1");
    fs::create_dir_all(run.root.join(".git/objects")).unwrap();
    fs::create_dir_all(run.root.join("nested/.git")).unwrap();

    fs::write(run.root.join(".git/config"), "NEEDLE_IN_GIT\n").unwrap();
    fs::write(run.root.join(".git/objects/info.txt"), "NEEDLE_IN_GIT\n").unwrap();
    fs::write(run.root.join("nested/.git/HEAD"), "NEEDLE_IN_GIT\n").unwrap();
    fs::write(run.root.join("ok.txt"), "NEEDLE_OK\n").unwrap();

    let over_2mb: u64 = 2 * 1024 * 1024 + 1;
    let big = fs::File::create(run.root.join("oversized.txt")).unwrap();
    big.set_len(over_2mb).unwrap();

    let res = call_ok(&run, "grep", json!({ "pattern": "NEEDLE" }));
    assert_eq!(res["total_matches"], 1);
    assert_eq!(res["text"], "ok.txt:1: NEEDLE_OK");
    assert_eq!(res["skipped_large_files"], 1);
    assert_eq!(res["truncated"], false);
    let notices: Vec<&str> = res["notices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(
        notices.iter().any(|n| n.contains("skipped 1 file(s)") && n.contains("2 MB")),
        "expected skipped large file notice, got {notices:?}"
    );
}

#[test]
fn grep_stops_at_5000_matches_with_truncated_flag_and_line() {
    let tmp = TempDir::new("grep_5k");
    let run = make_run(&tmp.0, "run-1");

    let mut content = String::new();
    for i in 1..=5_500usize {
        let _ = writeln!(content, "HIT_{i:04}");
    }
    fs::write(run.root.join("many.txt"), &content).unwrap();

    let first = call_ok(&run, "grep", json!({ "pattern": "HIT_" }));
    assert_eq!(first["truncated"], true);
    assert_eq!(first["total_matches"], 5_000);
    assert!(first["truncation_reason"].as_str().unwrap().contains("5000"));

    let mut full = first["text"].as_str().unwrap().to_string();
    let mut next = first["cursor"].as_str().map(String::from);
    while let Some(cur) = next {
        let page = call_ok(&run, "grep", json!({ "cursor": cur }));
        full.push_str(page["text"].as_str().unwrap());
        next = page["cursor"].as_str().map(String::from);
    }
    assert!(
        full.contains("[grep output truncated: stopped at 5000 matches]"),
        "expected truncation line at end of output"
    );
}

#[test]
fn grep_stops_at_2mb_output_with_truncated_flag_and_line() {
    let tmp = TempDir::new("grep_2mb_out");
    let run = make_run(&tmp.0, "run-1");

    let payload = "x".repeat(1_000);
    let mut chunk = String::new();
    for _ in 0..1_000 {
        let _ = writeln!(chunk, "{payload}");
    }
    // Three ~1 MB files (each under the 2 MB file limit, 3,000 total lines < 5,000 match limit)
    // exceed the 256 KB cap on one answer, even with each long line shown as windows.
    fs::write(run.root.join("f1.txt"), &chunk).unwrap();
    fs::write(run.root.join("f2.txt"), &chunk).unwrap();
    fs::write(run.root.join("f3.txt"), &chunk).unwrap();

    let res = call_ok(&run, "grep", json!({ "pattern": "xxxx" }));
    assert_eq!(res["truncated"], true);
    let matches = res["total_matches"].as_u64().unwrap();
    assert!(matches > 0 && matches < 3_000, "expected cap before 3000 lines, got {matches}");
    assert!(res["truncation_reason"].as_str().unwrap().contains("stopped at 256 KB, the limit for one answer"));
}

#[test]
fn grep_caps_binary_names_at_50_and_reports_total() {
    let tmp = TempDir::new("grep_bins");
    let run = make_run(&tmp.0, "run-1");
    fs::create_dir_all(run.root.join("bins")).unwrap();

    for i in 0..60usize {
        fs::write(run.root.join(format!("bins/b{i:02}.bin")), &[0x00, 0xFF]).unwrap();
    }
    fs::write(run.root.join("ok.txt"), "hello\n").unwrap();

    let res = call_ok(&run, "grep", json!({ "pattern": "hello" }));
    assert_eq!(res["binary_files"].as_array().unwrap().len(), 50);
    assert_eq!(res["binary_files_total"], 60);
    assert_eq!(res["binary_files_truncated"], true);
    let notices: Vec<&str> = res["notices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(
        notices.iter().any(|n| n.contains("50") && n.contains("60")),
        "expected binary cap notice, got {notices:?}"
    );
}

#[test]
fn missing_file_is_refused_naming_path() {
    let tmp = TempDir::new("missing");
    let run = make_run(&tmp.0, "run-1");

    let p_err = call_err(&run, "probe", json!({ "path": "no/such/file.rs", "all": true }));
    assert!(p_err.contains("no/such/file.rs"), "missing path not named: {p_err}");
    assert!(p_err.contains("not found"), "expected not-found refusal: {p_err}");

    let v_err = call_err(&run, "view", json!({ "path": "shots/missing.png" }));
    assert!(v_err.contains("shots/missing.png"), "missing path not named: {v_err}");
    assert!(v_err.contains("not found"), "expected not-found refusal: {v_err}");
}

fn with_repo(run: &Run, repo: &Path) {
    fs::create_dir_all(repo).unwrap();
    RunConfig {
        goal: None,
        edit_scope: None,
        adjustment_prompt: None,
        layers_dir: None,
        stack: None,
        repo: true,
        repo_dir: Some(repo.to_path_buf()),
        checks: BTreeMap::new(),
        ..Default::default()
    }
    .save(run)
    .unwrap();
}

#[test]
fn repo_folder_is_read_through_probe_grep_view_and_find() {
    let tmp = TempDir::new("repo-read");
    let run = make_run(&tmp.0, "run-1");
    let repo = tmp.0.join("game-repo");
    with_repo(&run, &repo);
    fs::create_dir_all(repo.join("src/levels")).unwrap();
    fs::write(repo.join("src/levels/one.js"), "var LEVEL = { goal: 7 };\n").unwrap();
    fs::write(repo.join("README.md"), "# Game\n").unwrap();
    fs::write(repo.join("icon.png"), [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0]).unwrap();
    fs::write(run.root.join("notes.txt"), "LEVEL notes\n").unwrap();

    let v = call_ok(&run, "probe", json!({"path": "repo/src/levels/one.js"}));
    assert!(v["text"].as_str().unwrap().contains("var LEVEL"), "{v}");
    let v = call_ok(&run, "probe", json!({"path": "repo/src/levels/one.js", "symbol": "LEVEL"}));
    assert_eq!((v["start_line"].clone(), v["end_line"].clone()), (json!(1), json!(1)), "{v}");
    let t = call_ok(&run, "grep", json!({"pattern": "LEVEL"}))["text"].as_str().unwrap().to_string();
    assert!(t.contains("repo/src/levels/one.js:1:") && t.contains("notes.txt:1:"), "{t}");
    let t = call_ok(&run, "grep", json!({"pattern": "LEVEL", "path": "repo/src"}))["text"].as_str().unwrap().to_string();
    assert!(t.contains("repo/src/levels/one.js:1:") && !t.contains("notes.txt"), "{t}");
    assert_eq!(call_ok(&run, "view", json!({"path": "repo/icon.png"}))["image"]["mimeType"], "image/png");

    let t = call_ok(&run, "find", json!({}))["text"].as_str().unwrap().to_string();
    assert!(t.contains("repo/") && t.contains("notes.txt"), "the workspace root names repo/: {t}");
    let t = call_ok(&run, "find", json!({"path": "repo"}))["text"].as_str().unwrap().to_string();
    assert!(t.contains("dir   repo/src/") && t.contains("file  repo/README.md"), "{t}");
    let t = call_ok(&run, "find", json!({"pattern": "*.js"}))["text"].as_str().unwrap().to_string();
    assert!(t.contains("repo/src/levels/one.js"), "{t}");
    let t = call_ok(&run, "find", json!({"pattern": "repo/src/**/*.js"}))["text"].as_str().unwrap().to_string();
    assert!(t.contains("repo/src/levels/one.js") && !t.contains("README"), "{t}");

    let v = call_ok(&run, "probe", json!({"path": "repo/src"}));
    assert_eq!(v["suggested_tool"], "find", "probe on a folder names find: {v}");
}

#[test]
fn a_run_without_a_repo_says_so() {
    let tmp = TempDir::new("no-repo");
    let run = make_run(&tmp.0, "run-1");
    fs::write(run.root.join("a.txt"), "x\n").unwrap();
    for (tool, args) in [
        ("probe", json!({"path": "repo/a.txt"})),
        ("view", json!({"path": "repo/a.png"})),
        ("grep", json!({"pattern": "x", "path": "repo"})),
        ("find", json!({"path": "repo"})),
    ] {
        let e = call_err(&run, tool, args);
        assert!(e.contains("this run has no repo") && e.contains("--repo-dir"), "{tool}: {e}");
    }
    let t = call_ok(&run, "find", json!({}))["text"].as_str().unwrap().to_string();
    assert!(t.contains("a.txt") && !t.contains("repo/"), "{t}");
}

#[test]
fn a_repo_that_overlaps_the_run_state_is_refused() {
    let tmp = TempDir::new("repo-overlap");
    let run = make_run(&tmp.0, "run-1");
    with_repo(&run, &run.state.join("inner"));
    let e = call_err(&run, "probe", json!({"path": "repo/run.json"}));
    assert!(e.contains("overlap"), "{e}");
}

#[test]
fn secret_files_are_never_read_listed_or_searched() {
    let tmp = TempDir::new("secrets");
    let run = make_run(&tmp.0, "run-1");
    let repo = tmp.0.join("game-repo");
    with_repo(&run, &repo);
    fs::create_dir_all(repo.join("keys")).unwrap();
    fs::create_dir_all(repo.join(".git")).unwrap();
    for (p, text) in [(".env", "TOKEN=abc"), ("keys/server.pem", "TOKEN"), (".git/config", "TOKEN"), (".env.example", "TOKEN="), ("app.js", "TOKEN")] {
        fs::write(repo.join(p), text).unwrap();
    }
    fs::write(run.root.join(".env"), "TOKEN=ws").unwrap();
    fs::write(run.root.join("id_rsa"), "TOKEN").unwrap();
    for p in ["repo/.env", "repo/keys/server.pem", "repo/.git/config", "repo/.git", ".env", "id_rsa", "REPO/../.env"] {
        let e = call_err(&run, "probe", json!({"path": p}));
        assert!(e.contains("secret") || e.contains(".."), "{p}: {e}");
    }
    assert!(call_err(&run, "view", json!({"path": "repo/keys/server.pem"})).contains("secret"));
    assert!(call_err(&run, "find", json!({"path": "repo/.git"})).contains("secret"));

    let v = call_ok(&run, "grep", json!({"pattern": "TOKEN"}));
    let t = v["text"].as_str().unwrap();
    assert!(t.contains("repo/app.js:1:") && t.contains("repo/.env.example:1:"), "{t}");
    assert!(!t.contains("repo/.env:") && !t.contains("server.pem") && !t.contains(".git/") && !t.contains("id_rsa"), "{t}");
    assert!(!t.lines().any(|l| l.starts_with(".env:")), "{t}");
    assert!(v["skipped_secret_files"].as_u64().unwrap() >= 3, "{v}");

    let t = call_ok(&run, "find", json!({"path": "repo", "max_depth": 5}))["text"].as_str().unwrap().to_string();
    assert!(t.contains("repo/.env.example") && t.contains("repo/app.js"), "{t}");
    assert!(!t.contains("repo/.env  ") && !t.contains("server.pem") && !t.contains("repo/.git"), "{t}");
    assert!(t.contains("2 secret file(s)"), "{t}");
    let t = call_ok(&run, "find", json!({}))["text"].as_str().unwrap().to_string();
    assert!(!t.contains("id_rsa") && !t.contains("file  .env"), "{t}");
}

#[cfg(unix)]
#[test]
fn links_out_of_the_repo_are_never_followed() {
    use std::os::unix::fs::symlink;
    let tmp = TempDir::new("repo-links");
    let run = make_run(&tmp.0, "run-1");
    let repo = tmp.0.join("game-repo");
    with_repo(&run, &repo);
    let outside = tmp.0.join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("private.txt"), "top secret").unwrap();
    symlink(&outside, repo.join("out")).unwrap();
    symlink(outside.join("private.txt"), repo.join("p.txt")).unwrap();
    for p in ["repo/p.txt", "repo/out/private.txt"] {
        call_err(&run, "probe", json!({"path": p}));
        call_err(&run, "view", json!({"path": p}));
    }
    let v = call_ok(&run, "grep", json!({"pattern": "top secret"}));
    assert_eq!(v["total_matches"], 0, "{v}");
    let e = call_err(&run, "find", json!({"path": "repo/out"}));
    assert!(e.contains("path escapes run root"), "{e}");
    let t = call_ok(&run, "find", json!({"path": "repo", "max_depth": 3}))["text"].as_str().unwrap().to_string();
    assert!(t.contains("link  repo/out  (not followed)") && !t.contains("private.txt"), "{t}");
}

#[test]
fn find_caps_depth_and_entries_and_says_so() {
    let tmp = TempDir::new("find-caps");
    let run = make_run(&tmp.0, "run-1");
    for i in 0..30 {
        fs::write(run.root.join(format!("f{i:02}.txt")), "x").unwrap();
    }
    fs::create_dir_all(run.root.join("a/b/c/d")).unwrap();
    fs::write(run.root.join("a/b/c/d/deep.txt"), "x").unwrap();

    let v = call_ok(&run, "find", json!({"max_entries": 10}));
    assert_eq!((v["entries"].clone(), v["truncated"].clone()), (json!(10), json!(true)), "{v}");
    assert!(v["text"].as_str().unwrap().contains("max_entries"), "{v}");
    let v = call_ok(&run, "find", json!({"path": "a"}));
    let t = v["text"].as_str().unwrap();
    assert!(t.contains("dir   a/b/") && t.contains("not opened"), "{t}");
    assert!(call_ok(&run, "find", json!({"pattern": "deep.txt"}))["text"].as_str().unwrap().contains("a/b/c/d/deep.txt"));
    assert_eq!(call_ok(&run, "find", json!({"pattern": "deep.txt", "max_depth": 2}))["entries"], 0);
    assert!(call_err(&run, "find", json!({"max_depth": 0})).contains("at least 1"));
    assert!(call_err(&run, "find", json!({"path": "f00.txt"})).contains("is a file"));
    assert!(call_err(&run, "find", json!({"path": "../x"})).contains(".."));
}

#[test]
fn edits_under_repo_are_refused() {
    let tmp = TempDir::new("repo-edit");
    let run = make_run(&tmp.0, "run-1");
    let repo = tmp.0.join("game-repo");
    with_repo(&run, &repo);
    fs::write(repo.join("a.txt"), "one\n").unwrap();
    for path in ["repo/a.txt", "./Repo/new.txt", "repo\\b.txt"] {
        let r = edits::call(
            &run,
            "scoped_edit",
            &json!({"request_id": format!("q-{path}"), "edits": [{"path": path, "create": true, "new": "x\n"}]}),
        );
        let s = format!("{r:?}");
        assert!(s.contains("read only"), "{path}: {s}");
    }
    assert_eq!(fs::read_to_string(repo.join("a.txt")).unwrap(), "one\n");
    assert!(!run.root.join("repo").exists() && !run.root.join("Repo").exists() && !repo.join("new.txt").exists());
}

#[cfg(unix)]
#[test]
fn a_link_to_a_secret_file_is_refused_like_the_file() {
    use std::os::unix::fs::symlink;
    let tmp = TempDir::new("secret-links");
    let run = make_run(&tmp.0, "run-1");
    let repo = tmp.0.join("game-repo");
    with_repo(&run, &repo);
    fs::write(repo.join(".env"), "TOKEN=abc").unwrap();
    symlink(".env", repo.join("notes.txt")).unwrap();
    fs::create_dir_all(repo.join("keys")).unwrap();
    fs::write(repo.join("keys/server.pem"), "TOKEN=pem").unwrap();
    symlink("keys/server.pem", repo.join("cert.txt")).unwrap();
    fs::write(run.root.join(".env"), "TOKEN=ws").unwrap();
    symlink(".env", run.root.join("ws_notes.txt")).unwrap();
    fs::write(run.root.join("plain.txt"), "TOKEN=plain").unwrap();

    for p in ["repo/notes.txt", "repo/cert.txt", "ws_notes.txt"] {
        assert!(call_err(&run, "probe", json!({"path": p})).contains("secret"), "{p}");
        assert!(call_err(&run, "view", json!({"path": p})).contains("secret"), "{p}");
    }
    let t = call_ok(&run, "grep", json!({"pattern": "TOKEN"}))["text"].as_str().unwrap().to_string();
    assert!(t.contains("plain.txt:1:"), "{t}");
    assert!(!t.contains("TOKEN=abc") && !t.contains("TOKEN=pem") && !t.contains("TOKEN=ws"), "{t}");
    let t = call_ok(&run, "find", json!({"path": "repo", "max_depth": 3}))["text"].as_str().unwrap().to_string();
    assert!(!t.contains("notes.txt") && !t.contains("cert.txt"), "{t}");
}

#[test]
fn grep_takes_one_glob_as_a_plain_string() {
    let tmp = TempDir::new("grep-glob-string");
    let run = make_run(&tmp.0, "run-1");
    fs::write(run.root.join("a.txt"), "needle\n").unwrap();
    fs::write(run.root.join("b.md"), "needle\n").unwrap();
    let one = call_ok(&run, "grep", json!({"pattern": "needle", "globs": "*.txt"}));
    let list = call_ok(&run, "grep", json!({"pattern": "needle", "globs": ["*.txt"]}));
    assert_eq!(one["text"], list["text"]);
    let t = one["text"].as_str().unwrap();
    assert!(t.contains("a.txt") && !t.contains("b.md"), "{t}");
    let e = call_err(&run, "grep", json!({"pattern": "needle", "globs": 5}));
    assert!(e.contains("e.g.") && e.contains("\"*.json\""), "{e}");
}

#[test]
fn a_very_long_line_is_shown_as_windows_and_cut_with_a_column_to_read_on() {
    let tmp = TempDir::new("long-line");
    let run = make_run(&tmp.0, "run-1");
    // One 600,400-char line holding 50 matches, like pla's one-line library.json.
    let mut line = String::new();
    for i in 0..50 {
        line.push_str(&"a".repeat(12_000));
        let _ = write!(line, "NEEDLE{i:02}");
    }
    fs::write(run.root.join("library.json"), &line).unwrap();

    let g = call_ok(&run, "grep", json!({"pattern": "NEEDLE\\d+"}));
    let t = g["text"].as_str().unwrap();
    assert!(t.len() < 5_000, "{} chars", t.len());
    assert_eq!(g["total_parts"], 1);
    assert_eq!(g["total_matches"], 1);
    assert_eq!(g["match_count"], 50);
    assert!(t.contains("library.json:1:12001: [11920 chars before] "), "{t}");
    assert!(t.contains("NEEDLE00") && t.contains("NEEDLE02") && !t.contains("NEEDLE03"), "{t}");
    assert!(
        t.contains("[50 matches in this line of 600400 chars, 3 shown; read on with probe path=\"library.json\" start_line=1 end_line=1 column=47945]"),
        "{t}"
    );

    let p = call_ok(&run, "probe", json!({"path": "library.json"}));
    let pt = p["text"].as_str().unwrap();
    assert!(pt.chars().count() < 2_300, "{} chars", pt.chars().count());
    assert!(
        pt.contains("[line cut: 598400 more chars; read on with probe path=\"library.json\" start_line=1 end_line=1 column=2001]"),
        "{}",
        &pt[pt.len() - 200..]
    );
    let p2 = call_ok(&run, "probe", json!({"path": "library.json", "start_line": 1, "end_line": 1, "column": 12001}));
    let pt2 = p2["text"].as_str().unwrap();
    assert!(pt2.contains("[from column 12001] NEEDLE00"), "{}", &pt2[..80]);
    assert!(pt2.contains("column=14001]"), "{}", &pt2[pt2.len() - 200..]);
    assert!(call_err(&run, "probe", json!({"path": "library.json", "column": 0})).contains("column"));

    // A short line is printed whole, as before.
    fs::write(run.root.join("short.txt"), "one NEEDLE99 two\n").unwrap();
    let s = call_ok(&run, "grep", json!({"pattern": "NEEDLE99", "globs": "short.txt"}));
    assert_eq!(s["text"], "short.txt:1: one NEEDLE99 two");
}
