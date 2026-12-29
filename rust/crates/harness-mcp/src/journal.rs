// /llm_harness/rust/crates/harness-mcp/src/journal.rs
//! Per-run journal, SHA-256 content hashing, idempotency cache, and cursor pagination.
//!
//! All state is persisted exclusively under `run.state`, never under `run.root`,
//! with zero process-wide mutable state so concurrent runs stay fully isolated.

use crate::run::Run;
use scoped_edit::hunk::write_atomic;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

/// Maximum character count returned in a single unpaged tool result.
/// Anything longer is split into parts with a cursor rather than silently truncated.
pub const PAGE_CHAR_LIMIT: usize = 40_000;

/// One page of a potentially multi-part text response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PagedText {
    pub text: String,
    pub total_chars: usize,
    pub part: usize,
    pub total_parts: usize,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CursorFile {
    total_chars: usize,
    parts: Vec<String>,
}

/// 1-based inclusive line span within a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineRange {
    pub start: usize,
    pub end: usize,
}

/// A single file changed by an applied `scoped_edit` call; its texts are blobs under `run.state/blobs`, named by these hashes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileChangeRecord {
    pub path: String,
    /// Hash of the content before the call (`None` if this call created the file).
    pub before_hash: Option<String>,
    pub after_hash: String,
    /// 1-based line spans modified/inserted in `after`.
    pub changed_spans: Vec<LineRange>,
}

/// One recorded `scoped_edit` call inside a run's journal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalEntry {
    pub edit_id: String,
    pub request_id: String,
    pub request_hash: String,
    pub applied: bool,
    pub undone: bool,
    pub changes: Vec<FileChangeRecord>,
    pub response: Value,
}

/// Per-run journal persisted at `<run.state>/journal.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Journal {
    pub next_seq: u64,
    pub entries: Vec<JournalEntry>,
}

/// Result of checking a `request_id` and canonical request hash against the journal.
#[derive(Debug, Clone)]
pub enum IdempotencyLookup {
    /// Never seen before in this run.
    New,
    /// Exact same `request_id` and identical request payload: return the saved answer.
    Replay(Value),
    /// Same `request_id` reused with different request content: must be refused.
    Conflict { existing_hash: String },
}

const H0: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
    0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// Compute the lowercase hex SHA-256 digest (FIPS 180-4) of `data`.
pub fn sha256_hex(data: &[u8]) -> String {
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut buf = Vec::with_capacity(data.len() + 72);
    buf.extend_from_slice(data);
    buf.push(0x80);
    while buf.len() % 64 != 56 {
        buf.push(0);
    }
    buf.extend_from_slice(&bit_len.to_be_bytes());

    let mut h = H0;
    for chunk in buf.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }

        for (slot, v) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(v);
        }
    }

    let mut out = String::with_capacity(64);
    for word in h {
        let _ = write!(out, "{word:08x}");
    }
    out
}

/// Hash any deterministic serializable payload into a SHA-256 hex digest.
pub fn canonical_hash<T: Serialize>(value: &T) -> Result<String, String> {
    let encoded =
        serde_json::to_vec(value).map_err(|e| format!("failed to serialize payload for hash: {e}"))?;
    Ok(sha256_hex(&encoded))
}

fn journal_path(run: &Run) -> PathBuf {
    run.state.join("journal.json")
}

/// Cursor files kept per run; older ones are removed, and their cursors answer that they expired.
pub const CURSOR_KEEP: usize = 64;

fn blob_path(run: &Run, hash: &str) -> PathBuf {
    run.state.join("blobs").join(hash)
}

/// Keep `text` once under `run.state/blobs/<sha256>` and return that hash.
pub fn put_blob(run: &Run, text: &str) -> Result<String, String> {
    let hash = sha256_hex(text.as_bytes());
    let path = blob_path(run, &hash);
    if !path.exists() {
        write_atomic(&path, text.as_bytes())?;
    }
    Ok(hash)
}

/// Read back a text kept with [`put_blob`].
pub fn get_blob(run: &Run, hash: &str) -> Result<String, String> {
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()) {
        return Err(format!("invalid blob hash: '{hash}'"));
    }
    fs::read_to_string(blob_path(run, hash)).map_err(|e| format!("the journal's text {hash} cannot be read: {e}"))
}

// Comment (decision): the parts of long answers are kept for the last CURSOR_KEEP answers only, so run.state does not grow without end; an older cursor says it expired instead of failing in silence
fn prune_cursors(run: &Run, keep_token: &str) {
    let Ok(dir) = fs::read_dir(run.state.join("cursors")) else {
        return;
    };
    let mut others: Vec<(std::time::SystemTime, PathBuf)> = dir
        .filter_map(|e| e.ok())
        .filter_map(|e| Some((e.metadata().and_then(|m| m.modified()).ok()?, e.path())))
        .filter(|(_, p)| p.file_stem().and_then(|s| s.to_str()) != Some(keep_token))
        .collect();
    if others.len() < CURSOR_KEEP {
        return;
    }
    others.sort();
    let excess = others.len() + 1 - CURSOR_KEEP;
    for (_, p) in others.into_iter().take(excess) {
        let _ = fs::remove_file(p);
    }
}

fn cursor_path(run: &Run, token: &str) -> PathBuf {
    run.state.join("cursors").join(format!("{token}.json"))
}

/// Cut `text` into parts of at most `limit` characters, at a line end where there is one.
fn split_chunks(text: &str, limit: usize) -> Vec<String> {
    let limit = limit.max(1);
    if text.is_empty() {
        return vec![String::new()];
    }
    let mut chunks = Vec::new();
    let mut start = 0usize;
    while start < text.len() {
        let rest = &text[start..];
        let mut window_end = rest.len();
        let mut last_nl_after = 0usize;
        for (count, (idx, ch)) in rest.char_indices().enumerate() {
            if count == limit {
                window_end = idx;
                break;
            }
            if ch == '\n' {
                last_nl_after = idx + 1;
            }
        }
        let take = if window_end == rest.len() {
            rest.len()
        } else if last_nl_after > 0 {
            last_nl_after
        } else {
            window_end
        };
        chunks.push(rest[..take].to_string());
        start += take;
    }
    chunks
}

/// Paginate `text` at `PAGE_CHAR_LIMIT` (40,000 chars), persisting continuation parts under `run.state`.
pub fn paginate_text(run: &Run, text: &str) -> Result<PagedText, String> {
    paginate_text_with_limit(run, text, PAGE_CHAR_LIMIT)
}

/// Paginate `text` at a caller-specified character limit, persisting continuation parts under `run.state`.
pub fn paginate_text_with_limit(run: &Run, text: &str, limit: usize) -> Result<PagedText, String> {
    let limit = limit.max(1);
    let total_chars = text.chars().count();
    if total_chars <= limit {
        return Ok(PagedText {
            text: text.to_string(),
            total_chars,
            part: 1,
            total_parts: 1,
            next_cursor: None,
        });
    }

    let digest = sha256_hex(format!("{limit}:{text}").as_bytes());
    let token = &digest[..16];
    let stored = CursorFile {
        total_chars,
        parts: split_chunks(text, limit),
    };
    let encoded = serde_json::to_vec(&stored)
        .map_err(|e| format!("failed to serialize cursor pages: {e}"))?;
    write_atomic(&cursor_path(run, token), &encoded)?;
    prune_cursors(run, token);
    page_of(stored, token, 1)
}

fn page_of(stored: CursorFile, token: &str, part: usize) -> Result<PagedText, String> {
    let total_parts = stored.parts.len();
    let text = part
        .checked_sub(1)
        .and_then(|i| stored.parts.get(i).cloned())
        .ok_or_else(|| format!("cursor part {part} is out of range (1 to {total_parts})"))?;
    Ok(PagedText {
        text,
        total_chars: stored.total_chars,
        part,
        total_parts,
        next_cursor: (part < total_parts).then(|| format!("{token}:{}", part + 1)),
    })
}

fn parse_cursor(cursor: &str) -> Result<(&str, usize), String> {
    let (token, part_str) = cursor
        .split_once(':')
        .ok_or_else(|| format!("invalid cursor format: '{cursor}'"))?;
    // Comment (invariant): the token becomes a file name under run.state, so nothing but our own 16 hex digits may pass
    if token.len() != 16
        || !token
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(format!("invalid cursor token: '{cursor}'"));
    }
    let part: usize = part_str
        .parse()
        .map_err(|_| format!("invalid cursor part number: '{cursor}'"))?;
    Ok((token, part))
}

/// Retrieve a paged continuation part previously saved under `run.state/cursors/`.
pub fn read_cursor(run: &Run, cursor: &str) -> Result<PagedText, String> {
    let (token, part) = parse_cursor(cursor)?;
    let raw = fs::read(cursor_path(run, token))
        .map_err(|_| format!("unknown or expired cursor in this run (only the last {CURSOR_KEEP} long answers keep their parts): '{cursor}'"))?;
    let stored: CursorFile =
        serde_json::from_slice(&raw).map_err(|e| format!("corrupt cursor file: {e}"))?;
    page_of(stored, token, part)
}

/// Load the run's journal from `<run.state>/journal.json` (empty default if absent).
pub fn load_journal(run: &Run) -> Result<Journal, String> {
    let path = journal_path(run);
    if !path.exists() {
        return Ok(Journal::default());
    }
    let raw = fs::read_to_string(&path)
        .map_err(|e| format!("failed to read run journal: {e}"))?;
    serde_json::from_str(&raw).map_err(|e| format!("corrupt run journal: {e}"))
}

/// Persist the run's journal atomically to `<run.state>/journal.json`.
pub fn save_journal(run: &Run, journal: &Journal) -> Result<(), String> {
    let encoded = serde_json::to_vec_pretty(journal)
        .map_err(|e| format!("failed to serialize run journal: {e}"))?;
    write_atomic(&journal_path(run), &encoded)
}

/// Check whether `request_id` has already been processed for this run.
pub fn lookup_request(
    run: &Run,
    request_id: &str,
    request_hash: &str,
) -> Result<IdempotencyLookup, String> {
    let journal = load_journal(run)?;
    match journal.entries.iter().find(|e| e.request_id == request_id) {
        None => Ok(IdempotencyLookup::New),
        Some(entry) if entry.request_hash == request_hash => {
            Ok(IdempotencyLookup::Replay(entry.response.clone()))
        }
        Some(entry) => Ok(IdempotencyLookup::Conflict {
            existing_hash: entry.request_hash.clone(),
        }),
    }
}

/// Allocate the next monotonic edit id (`E-0001`, `E-0002`, ...) for a journal.
pub fn allocate_edit_id(journal: &mut Journal) -> String {
    journal.next_seq += 1;
    format!("E-{:04}", journal.next_seq)
}

/// Append a finalized journal entry and save atomically under `run.state`.
pub fn append_entry(
    run: &Run,
    build: impl FnOnce(&mut Journal) -> JournalEntry,
) -> Result<JournalEntry, String> {
    let mut journal = load_journal(run)?;
    let entry = build(&mut journal);
    journal.entries.push(entry.clone());
    save_journal(run, &journal)?;
    Ok(entry)
}

/// Mark an existing edit entry as undone and persist atomically under `run.state`.
pub fn mark_undone(run: &Run, edit_id: &str) -> Result<(), String> {
    let mut journal = load_journal(run)?;
    let entry = journal
        .entries
        .iter_mut()
        .find(|e| e.edit_id == edit_id)
        .ok_or_else(|| format!("unknown edit_id: '{edit_id}'"))?;
    entry.undone = true;
    save_journal(run, &journal)
}

/// Return edit ids of later applied, non-undone journal entries that touched `rel_path`.
pub fn later_entries_touching(journal: &Journal, edit_id: &str, rel_path: &str) -> Vec<String> {
    let Some(pos) = journal.entries.iter().position(|e| e.edit_id == edit_id) else {
        return Vec::new();
    };
    journal.entries[pos + 1..]
        .iter()
        .filter(|e| e.applied && !e.undone && e.changes.iter().any(|c| c.path == rel_path))
        .map(|e| e.edit_id.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn run(name: &str) -> Run {
        let base = std::env::temp_dir().join(format!("mcp_journal_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let r = Run { id: name.into(), root: base.join("workspace"), state: base.join("state") };
        fs::create_dir_all(&r.root).unwrap();
        fs::create_dir_all(&r.state).unwrap();
        r
    }

    fn entry(j: &mut Journal, request: &str, path: &str) -> JournalEntry {
        JournalEntry {
            edit_id: allocate_edit_id(j),
            request_id: request.into(),
            request_hash: format!("hash of {request}"),
            applied: true,
            undone: false,
            changes: vec![FileChangeRecord {
                path: path.into(),
                before_hash: None,
                after_hash: sha256_hex(b"x"),
                changed_spans: vec![],
            }],
            response: json!({"answer": request}),
        }
    }

    #[test]
    fn sha256_matches_the_published_vectors() {
        assert_eq!(sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn a_long_text_comes_in_parts_and_nothing_is_lost() {
        let (r, other) = (run("pages"), run("pages_other"));
        let text: String = (0..50).map(|i| format!("line {i} \u{2603}\n")).collect::<String>() + &"y".repeat(95);
        let mut page = paginate_text_with_limit(&r, &text, 40).unwrap();
        let first = page.next_cursor.clone().unwrap();
        let mut whole = page.text.clone();
        while let Some(c) = page.next_cursor.clone() {
            page = read_cursor(&r, &c).unwrap();
            assert!(page.text.chars().count() <= 40);
            whole.push_str(&page.text);
        }
        assert_eq!((whole, page.part), (text, page.total_parts));
        assert!(read_cursor(&other, &first).is_err(), "another run cannot read this run's parts");
        for bad in ["journal:1", "sub/journal.json:1", "0123456789abcdef:0", "0123456789abcdef:x", "nope"] {
            assert!(read_cursor(&r, bad).is_err(), "{bad}");
        }
        assert_eq!(paginate_text(&r, "short").unwrap().next_cursor, None);
    }

    #[test]
    fn a_repeated_request_is_answered_from_the_journal() {
        let r = run("again");
        assert!(matches!(lookup_request(&r, "q1", "hash of q1").unwrap(), IdempotencyLookup::New));
        append_entry(&r, |j| entry(j, "q1", "a.html")).unwrap();
        match lookup_request(&r, "q1", "hash of q1").unwrap() {
            IdempotencyLookup::Replay(v) => assert_eq!(v, json!({"answer": "q1"})),
            other => panic!("{other:?}"),
        }
        assert!(matches!(lookup_request(&r, "q1", "other").unwrap(), IdempotencyLookup::Conflict { .. }));
    }

    #[test]
    fn later_edits_of_a_file_are_found_until_they_are_undone() {
        let r = run("later");
        let ids: Vec<String> = [("q1", "a.html"), ("q2", "b.html"), ("q3", "a.html")]
            .iter()
            .map(|(q, p)| append_entry(&r, |j| entry(j, q, p)).unwrap().edit_id)
            .collect();
        assert_eq!(ids, ["E-0001", "E-0002", "E-0003"]);
        assert_eq!(later_entries_touching(&load_journal(&r).unwrap(), &ids[0], "a.html"), ["E-0003"]);
        mark_undone(&r, &ids[2]).unwrap();
        assert!(later_entries_touching(&load_journal(&r).unwrap(), &ids[0], "a.html").is_empty());
        assert!(mark_undone(&r, "E-9999").is_err());
    }

    #[test]
    fn texts_are_kept_once_as_blobs_and_old_cursors_expire() {
        let r = run("blobs");
        let h = put_blob(&r, "some text").unwrap();
        assert_eq!((h.clone(), put_blob(&r, "some text").unwrap()), (sha256_hex(b"some text"), h.clone()));
        assert_eq!(get_blob(&r, &h).unwrap(), "some text");
        assert!(get_blob(&r, "../journal.json").is_err());
        for i in 0..CURSOR_KEEP + 5 {
            paginate_text_with_limit(&r, &format!("text number {i}"), 4).unwrap();
        }
        assert_eq!(fs::read_dir(r.state.join("cursors")).unwrap().count(), CURSOR_KEEP);
        assert!(read_cursor(&r, "0123456789abcdef:1").unwrap_err().contains("expired"));
    }
}
