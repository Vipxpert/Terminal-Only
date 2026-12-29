// /llm_harness/rust/crates/harness-core/src/engine/common.rs
//! The Python standard library pieces harness.py uses, with Python's exact behaviour where output or files depend on it:
//! json text (json.dumps / json.dump, ensure_ascii), load_json / save_json, hashlib sha1 and sha256, base64, zlib, time.localtime
//! and strftime, shutil.which and fnmatch. Owned by the port's leader; workers ask for additions instead of copying these.

use serde_json::Value;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

// ---------------------------------------------------------------- json

fn py_float(f: f64) -> String {
    if f.is_nan() {
        return "NaN".into();
    }
    if f.is_infinite() {
        return if f > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    let a = f.abs();
    // Comment (invariant): Python's float repr is the shortest round-trip digits, in exponent form below 1e-4 or from 1e16, with a sign and at least two exponent digits
    if a != 0.0 && (a < 1e-4 || a >= 1e16) {
        let s = format!("{:e}", f);
        let (m, e) = s.split_once('e').unwrap_or((&s, "0"));
        let (sign, digits) = if let Some(d) = e.strip_prefix('-') { ("-", d) } else { ("+", e) };
        return format!("{m}e{sign}{digits:0>2}");
    }
    let s = format!("{f}");
    if s.contains('.') || s.contains("inf") || s.contains("NaN") {
        s
    } else {
        format!("{s}.0")
    }
}

fn py_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ' '..='~' => out.push(ch),
            _ => {
                let mut units = [0u16; 2];
                for u in ch.encode_utf16(&mut units) {
                    let _ = write!(out, "\\u{u:04x}");
                }
            }
        }
    }
    out.push('"');
}

fn py_json(out: &mut String, v: &Value, indent: Option<usize>, level: usize, sort_keys: bool) {
    let nl = |out: &mut String, lvl: usize| {
        if let Some(n) = indent {
            out.push('\n');
            out.push_str(&" ".repeat(n * lvl));
        }
    };
    let item_sep = if indent.is_some() { "," } else { ", " };
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                let _ = write!(out, "{i}");
            } else if let Some(u) = n.as_u64() {
                let _ = write!(out, "{u}");
            } else {
                out.push_str(&py_float(n.as_f64().unwrap_or(0.0)));
            }
        }
        Value::String(s) => py_str(out, s),
        Value::Array(a) => {
            if a.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push_str(item_sep);
                }
                nl(out, level + 1);
                py_json(out, x, indent, level + 1, sort_keys);
            }
            nl(out, level);
            out.push(']');
        }
        Value::Object(m) => {
            if m.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push('{');
            let mut keys: Vec<&String> = m.keys().collect();
            if sort_keys {
                keys.sort();
            }
            for (i, k) in keys.iter().enumerate() {
                if i > 0 {
                    out.push_str(item_sep);
                }
                nl(out, level + 1);
                py_str(out, k);
                out.push_str(": ");
                py_json(out, &m[*k], indent, level + 1, sort_keys);
            }
            nl(out, level);
            out.push('}');
        }
    }
}

/// json.dumps(v, ensure_ascii=True, indent=indent, sort_keys=sort_keys).
// Comment (constraint): serde_json here keeps object keys sorted (no preserve_order feature, which would change Cargo.lock), while Python keeps insertion order; readers do not care, but text compared with Python's may differ in key order
pub fn dumps(v: &Value, indent: Option<usize>, sort_keys: bool) -> String {
    let mut out = String::new();
    py_json(&mut out, v, indent, 0, sort_keys);
    out
}

thread_local! {
    static HELD_READS: std::cell::RefCell<Option<std::collections::HashMap<std::path::PathBuf, Value>>> = const { std::cell::RefCell::new(None) };
}
const HELD_NAMES: &[&str] = &["sessions.json", "agent_turn.json", "contracts.json", "git.json"];

/// While on (the footer prints), this thread reads the registry and its companions once each and answers from memory after that.
// Comment (constraint): a run opened sessions.json 99 times, and on an SSHFS drive each open is several round trips (2026-12-29). A read under a harness lock always goes to the file, since what is read there is changed and saved back, and a held copy would undo another run's change
pub fn hold_reads(on: bool) {
    HELD_READS.with(|h| *h.borrow_mut() = on.then(Default::default));
}

/// harness.py load_json: the parsed file, or `default` when it is missing or unreadable after a few tries.
pub fn load_json(path: &Path, default: Value) -> Value {
    let holds = path.file_name().and_then(|n| n.to_str()).is_some_and(|n| HELD_NAMES.contains(&n)) && crate::engine::r2::LOCK_DEPTH.load(std::sync::atomic::Ordering::SeqCst) == 0;
    if holds {
        if let Some(v) = HELD_READS.with(|h| h.borrow().as_ref().and_then(|m| m.get(path).cloned())) {
            return v;
        }
    }
    for attempt in 0..6u64 {
        match fs::read_to_string(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return default,
            Ok(s) => match serde_json::from_str(&s) {
                Ok(v) => {
                    if holds {
                        HELD_READS.with(|h| h.borrow_mut().as_mut().map(|m| m.insert(path.to_path_buf(), Value::clone(&v))));
                    }
                    return v;
                }
                Err(_) if attempt == 5 => return default,
                Err(_) => {}
            },
            Err(_) if attempt == 5 => return default,
            Err(_) => {}
        }
        sleep(Duration::from_millis(10 * (attempt + 1)));
    }
    default
}

/// harness.py save_json: indent=1, ensure_ascii, written to a temp file and moved into place, then the session tree hook (which also drops the delivery contracts of a session that left the registry).
// Comment (invariant): most of the engine saves the registry through this function, not r1's wrapper, so with the hook only in the wrapper an ended session's delivery contracts stayed open and the tree page went stale
pub fn save_json(path: &Path, v: &Value) -> Result<(), String> {
    save_json_raw(path, v)?;
    crate::engine::r2::treepage::session_tree_after_save(&path.to_string_lossy(), v);
    Ok(())
}

#[cfg(test)]
pub static TEST_SAVE_FAIL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(test)]
pub static TEST_RENAME_FAIL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// save_json without the hook.
pub fn save_json_raw(path: &Path, v: &Value) -> Result<(), String> {
    HELD_READS.with(|h| h.borrow_mut().as_mut().map(|m| m.clear()));
    #[cfg(test)]
    if TEST_SAVE_FAIL.load(std::sync::atomic::Ordering::SeqCst) {
        return Err("sshfs said no".into());
    }
    let text = dumps(v, Some(1), false);
    let tmp = std::path::PathBuf::from(format!("{}.{}.tmp", path.display(), std::process::id()));
    // Comment (decision): owner 2026-12-24: a prompt in Antigravity was held back by a bare 'Access is denied. (os error 5)': the temporary file got one try where the replace gets 60, and nothing said which file it was. Windows refuses a file for a moment while a scanner or another program has it open; and where a folder takes no new file, the target itself may still be writable, so the write below is tried before giving up
    let mut made = fs::write(&tmp, text.as_bytes());
    if made.as_ref().is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
        if let Some(d) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            crate::storage::make_dirs(d).map_err(|e| format!("{e} (making the folder {})", d.display()))?;
        }
        made = fs::write(&tmp, text.as_bytes());
    }
    for _ in 0..20 {
        if !cfg!(windows) || !made.as_ref().is_err_and(|e| matches!(e.raw_os_error(), Some(5) | Some(32) | Some(33))) {
            break;
        }
        sleep(Duration::from_millis(50));
        made = fs::write(&tmp, text.as_bytes());
    }
    #[cfg(test)]
    let force_rename_fail = TEST_RENAME_FAIL.load(std::sync::atomic::Ordering::SeqCst);
    #[cfg(not(test))]
    let force_rename_fail = false;
    if made.is_ok() && !force_rename_fail {
        for _ in 0..60 {
            if fs::rename(&tmp, path).is_ok() {
                return Ok(());
            }
            sleep(Duration::from_millis(50));
        }
    }
    let r = fs::write(path, text.as_bytes()).map_err(|e| format!("{e} (writing {})", path.display()));
    let _ = fs::remove_file(&tmp);
    r
}

#[cfg(test)]
mod save_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_refused_save_names_its_file_and_a_missing_temp_file_does_not_stop_it() {
        let d = std::env::temp_dir().join(format!("save_refused_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("a_file"), "x").unwrap();
        let err = save_json_raw(&d.join("a_file").join("turn.json"), &json!({})).unwrap_err();
        assert!(err.contains("a_file"), "{err}");
        let p = d.join("turn.json");
        fs::create_dir_all(format!("{}.{}.tmp", p.display(), std::process::id())).unwrap();
        save_json_raw(&p, &json!({"turn": 2})).unwrap();
        assert_eq!(load_json(&p, json!({}))["turn"], 2, "no temporary file could be made, the target itself could be written");
        let _ = fs::remove_dir_all(&d);
    }
}

// ---------------------------------------------------------------- hashes

pub fn sha1_hex(data: &[u8]) -> String {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut msg = data.to_vec();
    let bits = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[4 * i], chunk[4 * i + 1], chunk[4 * i + 2], chunk[4 * i + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = t;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

const K256: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01,
    0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc,
    0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147,
    0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08,
    0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
    0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

pub fn sha256_hex(data: &[u8]) -> String {
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut msg = data.to_vec();
    let bits = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[4 * i], chunk[4 * i + 1], chunk[4 * i + 2], chunk[4 * i + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(K256[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v = [t1.wrapping_add(t2), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for i in 0..8 {
            h[i] = h[i].wrapping_add(v[i]);
        }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

// ---------------------------------------------------------------- base64

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn b64encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { B64[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { B64[n as usize & 63] as char } else { '=' });
    }
    out
}

/// base64.b64decode without validate: characters outside the alphabet are skipped.
pub fn b64decode(s: &str) -> Result<Vec<u8>, String> {
    let mut vals = Vec::new();
    for b in s.bytes() {
        if b == b'=' {
            break;
        }
        if let Some(p) = B64.iter().position(|x| *x == b) {
            vals.push(p as u32);
        }
    }
    if vals.len() % 4 == 1 {
        return Err("Incorrect padding".into());
    }
    let mut out = Vec::with_capacity(vals.len() * 3 / 4);
    for c in vals.chunks(4) {
        let n = c.iter().enumerate().fold(0u32, |acc, (i, v)| acc | v << (18 - 6 * i));
        out.push((n >> 16) as u8);
        if c.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if c.len() > 3 {
            out.push(n as u8);
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------- zlib

fn adler32(d: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for x in d {
        a = (a + *x as u32) % 65521;
        b = (b + a) % 65521;
    }
    b << 16 | a
}

/// A valid zlib stream of stored blocks (Python's zlib.decompress reads it; it is not compressed, which only costs history space).
pub fn zlib_compress(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let chunks: Vec<&[u8]> = if data.is_empty() { vec![&[][..]] } else { data.chunks(65535).collect() };
    for (i, c) in chunks.iter().enumerate() {
        out.push(if i + 1 == chunks.len() { 1 } else { 0 });
        let n = c.len() as u16;
        out.extend_from_slice(&n.to_le_bytes());
        out.extend_from_slice(&(!n).to_le_bytes());
        out.extend_from_slice(c);
    }
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

struct Bits<'a> {
    d: &'a [u8],
    pos: usize,
    buf: u64,
    cnt: u32,
}

impl Bits<'_> {
    fn need(&mut self, n: u32) -> Result<u32, String> {
        while self.cnt < n {
            let b = *self.d.get(self.pos).ok_or("zlib: truncated stream")?;
            self.pos += 1;
            self.buf |= (b as u64) << self.cnt;
            self.cnt += 8;
        }
        let v = (self.buf & ((1u64 << n) - 1)) as u32;
        self.buf >>= n;
        self.cnt -= n;
        Ok(v)
    }
}

struct Huff {
    count: [u16; 16],
    sym: Vec<u16>,
}

fn huff(lengths: &[u8]) -> Huff {
    let mut count = [0u16; 16];
    for l in lengths {
        count[*l as usize] += 1;
    }
    count[0] = 0;
    let mut offs = [0u16; 16];
    for i in 1..16 {
        offs[i] = offs[i - 1] + count[i - 1];
    }
    let mut sym = vec![0u16; lengths.len()];
    for (s, l) in lengths.iter().enumerate() {
        if *l != 0 {
            sym[offs[*l as usize] as usize] = s as u16;
            offs[*l as usize] += 1;
        }
    }
    Huff { count, sym }
}

fn decode(b: &mut Bits, h: &Huff) -> Result<u16, String> {
    let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
    for len in 1..16 {
        code |= b.need(1)? as i32;
        let count = h.count[len] as i32;
        if code - count < first {
            return Ok(h.sym[(index + (code - first)) as usize]);
        }
        index += count;
        first += count;
        first <<= 1;
        code <<= 1;
    }
    Err("zlib: bad huffman code".into())
}

const LBASE: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LEXT: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DBASE: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
const DEXT: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];

fn codes(b: &mut Bits, out: &mut Vec<u8>, lit: &Huff, dist: &Huff) -> Result<(), String> {
    loop {
        let s = decode(b, lit)? as usize;
        if s < 256 {
            out.push(s as u8);
        } else if s == 256 {
            return Ok(());
        } else {
            let i = s - 257;
            if i >= 29 {
                return Err("zlib: bad length code".into());
            }
            let len = LBASE[i] as usize + b.need(LEXT[i] as u32)? as usize;
            let ds = decode(b, dist)? as usize;
            if ds >= 30 {
                return Err("zlib: bad distance code".into());
            }
            let d = DBASE[ds] as usize + b.need(DEXT[ds] as u32)? as usize;
            if d > out.len() {
                return Err("zlib: distance too far back".into());
            }
            let start = out.len() - d;
            for k in 0..len {
                let c = out[start + k];
                out.push(c);
            }
        }
    }
}

/// zlib.decompress.
pub fn zlib_decompress(data: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() < 6 || data[0] & 0x0f != 8 || ((data[0] as u16) << 8 | data[1] as u16) % 31 != 0 || data[1] & 0x20 != 0 {
        return Err("zlib: bad header".into());
    }
    let mut b = Bits { d: &data[2..], pos: 0, buf: 0, cnt: 0 };
    let mut out = Vec::new();
    loop {
        let last = b.need(1)?;
        match b.need(2)? {
            0 => {
                b.buf = 0;
                b.cnt = 0;
                let p = b.pos;
                if p + 4 > b.d.len() {
                    return Err("zlib: truncated stored block".into());
                }
                let n = u16::from_le_bytes([b.d[p], b.d[p + 1]]) as usize;
                if p + 4 + n > b.d.len() {
                    return Err("zlib: truncated stored block".into());
                }
                out.extend_from_slice(&b.d[p + 4..p + 4 + n]);
                b.pos = p + 4 + n;
            }
            1 => {
                let mut l = [8u8; 288];
                l[144..256].fill(9);
                l[256..280].fill(7);
                let lit = huff(&l);
                let dist = huff(&[5u8; 30]);
                codes(&mut b, &mut out, &lit, &dist)?;
            }
            2 => {
                let hlit = b.need(5)? as usize + 257;
                let hdist = b.need(5)? as usize + 1;
                let hclen = b.need(4)? as usize + 4;
                const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
                let mut cl = [0u8; 19];
                for o in ORDER.iter().take(hclen) {
                    cl[*o] = b.need(3)? as u8;
                }
                let ch = huff(&cl);
                let mut lens = Vec::with_capacity(hlit + hdist);
                while lens.len() < hlit + hdist {
                    let s = decode(&mut b, &ch)?;
                    match s {
                        0..=15 => lens.push(s as u8),
                        16 => {
                            let prev = *lens.last().ok_or("zlib: repeat with no length")?;
                            for _ in 0..3 + b.need(2)? {
                                lens.push(prev);
                            }
                        }
                        17 => lens.extend(std::iter::repeat(0).take(3 + b.need(3)? as usize)),
                        _ => lens.extend(std::iter::repeat(0).take(11 + b.need(7)? as usize)),
                    }
                }
                lens.truncate(hlit + hdist);
                let lit = huff(&lens[..hlit]);
                let dist = huff(&lens[hlit..]);
                codes(&mut b, &mut out, &lit, &dist)?;
            }
            _ => return Err("zlib: bad block type".into()),
        }
        if last == 1 {
            break;
        }
    }
    let p = b.pos;
    if p + 4 <= b.d.len() {
        let want = u32::from_be_bytes([b.d[p], b.d[p + 1], b.d[p + 2], b.d[p + 3]]);
        if want != adler32(&out) {
            return Err("zlib: bad checksum".into());
        }
    }
    Ok(out)
}

/// harness.py pack: base64 of zlib.
pub fn pack(data: &[u8]) -> String {
    b64encode(&zlib_compress(data))
}

/// harness.py unpack.
pub fn unpack(s: &str) -> Result<Vec<u8>, String> {
    zlib_decompress(&b64decode(s)?)
}

// ---------------------------------------------------------------- time

/// time.time().
pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tm {
    pub year: i32,
    pub mon: i32,
    pub mday: i32,
    pub hour: i32,
    pub min: i32,
    pub sec: i32,
    /// 0 = Monday, as Python's tm_wday.
    pub wday: i32,
    /// 1-based, as Python's tm_yday.
    pub yday: i32,
}

#[repr(C)]
struct CTm {
    sec: i32,
    min: i32,
    hour: i32,
    mday: i32,
    mon: i32,
    year: i32,
    wday: i32,
    yday: i32,
    isdst: i32,
    #[cfg(unix)]
    gmtoff: std::ffi::c_long,
    #[cfg(unix)]
    zone: *const std::ffi::c_char,
}

#[cfg(unix)]
extern "C" {
    fn localtime_r(t: *const i64, out: *mut CTm) -> *mut CTm;
}
#[cfg(windows)]
extern "C" {
    fn _localtime64_s(out: *mut CTm, t: *const i64) -> i32;
}

/// time.localtime(t).
pub fn localtime(t: f64) -> Tm {
    let secs = t.floor() as i64;
    let mut c = CTm {
        sec: 0,
        min: 0,
        hour: 0,
        mday: 1,
        mon: 0,
        year: 70,
        wday: 4,
        yday: 0,
        isdst: 0,
        #[cfg(unix)]
        gmtoff: 0,
        #[cfg(unix)]
        zone: std::ptr::null(),
    };
    // Comment (constraint): no date crate (it would change Cargo.lock); the C library's own local-time call, which std already links, gives the machine's time zone as Python's time.localtime does
    #[cfg(unix)]
    unsafe {
        localtime_r(&secs, &mut c);
    }
    #[cfg(windows)]
    unsafe {
        _localtime64_s(&mut c, &secs);
    }
    Tm { year: c.year + 1900, mon: c.mon + 1, mday: c.mday, hour: c.hour, min: c.min, sec: c.sec, wday: (c.wday + 6) % 7, yday: c.yday + 1 }
}

const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// time.strftime(fmt, tm) for the C locale.
pub fn strftime(fmt: &str, tm: &Tm) -> String {
    let mut out = String::new();
    let mut it = fmt.chars();
    while let Some(c) = it.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('Y') => { let _ = write!(out, "{:04}", tm.year); }
            Some('y') => { let _ = write!(out, "{:02}", tm.year % 100); }
            Some('m') => { let _ = write!(out, "{:02}", tm.mon); }
            Some('d') => { let _ = write!(out, "{:02}", tm.mday); }
            Some('H') => { let _ = write!(out, "{:02}", tm.hour); }
            Some('I') => { let _ = write!(out, "{:02}", if tm.hour % 12 == 0 { 12 } else { tm.hour % 12 }); }
            Some('M') => { let _ = write!(out, "{:02}", tm.min); }
            Some('S') => { let _ = write!(out, "{:02}", tm.sec); }
            Some('p') => out.push_str(if tm.hour < 12 { "AM" } else { "PM" }),
            Some('j') => { let _ = write!(out, "{:03}", tm.yday); }
            Some('a') => out.push_str(&DAYS[tm.wday as usize][..3]),
            Some('A') => out.push_str(DAYS[tm.wday as usize]),
            Some('b') => out.push_str(&MONTHS[(tm.mon - 1) as usize][..3]),
            Some('B') => out.push_str(MONTHS[(tm.mon - 1) as usize]),
            Some('%') => out.push('%'),
            Some(o) => {
                out.push('%');
                out.push(o);
            }
            None => out.push('%'),
        }
    }
    out
}

// ---------------------------------------------------------------- shutil.which, fnmatch

/// shutil.which(cmd): the first match on PATH (with PATHEXT on Windows), or None.
pub fn which(cmd: &str) -> Option<String> {
    let has_sep = cmd.contains('/') || cmd.contains('\\');
    let exts: Vec<String> = if cfg!(windows) {
        let pe = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
        let lower = cmd.to_ascii_lowercase();
        let mut v: Vec<String> = pe.split(';').filter(|e| !e.is_empty()).map(|e| e.to_string()).collect();
        if v.iter().any(|e| lower.ends_with(&e.to_ascii_lowercase())) {
            v.insert(0, String::new());
        }
        v
    } else {
        vec![String::new()]
    };
    let ok = |p: &Path| -> bool {
        if !p.is_file() {
            return false;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            return p.metadata().map(|m| m.permissions().mode() & 0o111 != 0).unwrap_or(false);
        }
        #[allow(unreachable_code)]
        true
    };
    let dirs: Vec<std::path::PathBuf> = if has_sep {
        vec![std::path::PathBuf::new()]
    } else {
        std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default()
    };
    for d in dirs {
        for e in &exts {
            let p = d.join(format!("{cmd}{e}"));
            if ok(&p) {
                return Some(p.to_string_lossy().into_owned());
            }
        }
    }
    None
}

fn class_match(pat: &[char], i: usize, c: char) -> Option<(bool, usize)> {
    let mut j = i + 1;
    let neg = matches!(pat.get(j), Some('!'));
    if neg {
        j += 1;
    }
    let start = j;
    let mut hit = false;
    while j < pat.len() && (pat[j] != ']' || j == start) {
        if j + 2 < pat.len() && pat[j + 1] == '-' && pat[j + 2] != ']' {
            if pat[j] <= c && c <= pat[j + 2] {
                hit = true;
            }
            j += 3;
        } else {
            if pat[j] == c {
                hit = true;
            }
            j += 1;
        }
    }
    if j >= pat.len() {
        return None;
    }
    Some((hit != neg, j + 1))
}

/// fnmatch.fnmatchcase(name, pat).
pub fn fnmatchcase(name: &str, pat: &str) -> bool {
    let n: Vec<char> = name.chars().collect();
    let p: Vec<char> = pat.chars().collect();
    fn rec(n: &[char], p: &[char], ni: usize, pi: usize) -> bool {
        if pi == p.len() {
            return ni == n.len();
        }
        match p[pi] {
            '*' => (ni..=n.len()).any(|k| rec(n, p, k, pi + 1)),
            '?' => ni < n.len() && rec(n, p, ni + 1, pi + 1),
            '[' => match (n.get(ni), class_match(p, pi, *n.get(ni).unwrap_or(&'\0'))) {
                (Some(_), Some((true, next))) => rec(n, p, ni + 1, next),
                (Some(c), None) => *c == '[' && rec(n, p, ni + 1, pi + 1),
                _ => false,
            },
            c => ni < n.len() && n[ni] == c && rec(n, p, ni + 1, pi + 1),
        }
    }
    rec(&n, &p, 0, 0)
}

/// os.path.normcase: lower case with backslashes on Windows, unchanged elsewhere.
pub fn normcase(s: &str) -> String {
    if cfg!(windows) {
        s.replace('/', "\\").to_lowercase()
    } else {
        s.to_string()
    }
}

/// fnmatch.fnmatch(name, pat): fnmatchcase after normcase on both.
pub fn fnmatch(name: &str, pat: &str) -> bool {
    fnmatchcase(&normcase(name), &normcase(pat))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::process::{Command, Stdio};

    fn python(script: &str, input: &[u8]) -> Option<Vec<u8>> {
        let mut c = Command::new("python3").args(["-c", script]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().ok()?;
        c.stdin.take()?.write_all(input).ok()?;
        Some(c.wait_with_output().ok()?.stdout)
    }

    #[test]
    fn hashes_and_base64_match_known_values() {
        assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(sha1_hex(&[b'a'; 1000]), "291e9a6c66994949b57ba5e650361e98fc36b1ba");
        for s in [&b""[..], b"f", b"fo", b"foo", b"foob", b"fooba", b"foobar"] {
            assert_eq!(b64decode(&b64encode(s)).unwrap(), s);
        }
        assert_eq!(b64encode(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn zlib_reads_what_python_writes_and_python_reads_ours() {
        let data: Vec<u8> = (0..20000u32).map(|i| (i * 7 % 251) as u8).chain(b"hello hello hello hello".iter().copied()).collect();
        assert_eq!(zlib_decompress(&zlib_compress(&data)).unwrap(), data);
        let Some(packed) = python("import sys,zlib,base64; sys.stdout.write(base64.b64encode(zlib.compress(sys.stdin.buffer.read(), 9)).decode())", &data) else {
            eprintln!("python3 not found: cross-check skipped");
            return;
        };
        assert_eq!(unpack(std::str::from_utf8(&packed).unwrap()).unwrap(), data);
        let back = python("import sys,zlib,base64; sys.stdout.buffer.write(zlib.decompress(base64.b64decode(sys.stdin.read())))", pack(&data).as_bytes()).unwrap();
        assert_eq!(back, data);
    }

    #[test]
    fn json_text_matches_python() {
        let v: Value = serde_json::from_str(r#"{"a": [1, 2.5, 1e-7, 3e20, 1795371510.2971392, -3, 0.0], "b": {"x": "caf\u00e9 \ud83d\ude00\t\n\u007f\"\\", "e": [], "o": {}}, "c": null, "d": true}"#).unwrap();
        let Some(py) = python(
            "import sys,json; d=json.load(sys.stdin); sys.stdout.write(json.dumps(d)+'|'+json.dumps(d, indent=1)+'|'+json.dumps(d, sort_keys=True))",
            serde_json::to_string(&v).unwrap().as_bytes(),
        ) else {
            return;
        };
        let ours = format!("{}|{}|{}", dumps(&v, None, false), dumps(&v, Some(1), false), dumps(&v, None, true));
        // Comment (workaround): Windows Python text-mode stdout translates \n to \r\n while dumps emits LF
        assert_eq!(String::from_utf8(py).unwrap().replace("\r\n", "\n"), ours);
    }

    #[test]
    fn fnmatch_and_strftime() {
        assert!(fnmatchcase("src/a.rs", "src/*.rs"));
        assert!(fnmatchcase("a1", "a[0-9]"));
        assert!(!fnmatchcase("ab", "a[!b]"));
        assert!(fnmatchcase("x.txt", "?.txt"));
        let tm = Tm { year: 2026, mon: 12, mday: 9, hour: 7, min: 5, sec: 3, wday: 2, yday: 343 };
        assert_eq!(strftime("%Y-%m-%d %H:%M:%S %a %b %j", &tm), "2026-12-09 07:05:03 Wed Dec 343");
        let t = localtime(0.0);
        assert!(t.year == 1970 || t.year == 1969);
    }
}

// Comment (decision): readme-intro PM-030/PM-056: harness.py swaps sys.stdout at run time (OutputTee for the whole run, redirect_stdout for a capture), so all ported code prints only through print / write_out; one process-wide sink stands for sys.stdout: the innermost capture takes the text first (redirect_stdout hides it from the tee, as in Python), else the tee set with set_tee, else the real stdout
static CAPTURES: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
// Comment (constraint): cargo runs tests on parallel threads, and one process-wide capture stack let one test's text land in another's capture (glossary_bits failed that way, 2026-12-21); in tests a capture belongs to the thread that opened it
#[cfg(test)]
thread_local! {
    static TEST_CAPTURES: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// What sys.stdout is when no capture is open: a tee (r1's OutputTee) that decides itself what reaches the real stdout, through real_write.
pub type Tee = Box<dyn FnMut(&str) + Send>;
static TEE: std::sync::Mutex<Option<Tee>> = std::sync::Mutex::new(None);

/// Writes text to the process's real stdout and flushes it.
pub fn real_write(text: &str) {
    use std::io::Write;
    let mut o = std::io::stdout();
    let _ = o.write_all(text.as_bytes());
    let _ = o.flush();
}

/// Give text to the innermost capture. -> False when nothing captures.
pub fn write_captured(text: &str) -> bool {
    #[cfg(test)]
    if TEST_CAPTURES.with(|c| c.borrow_mut().last_mut().map(|top| top.push_str(text)).is_some()) {
        return true;
    }
    CAPTURES.lock().unwrap_or_else(|e| e.into_inner()).last_mut().map(|top| top.push_str(text)).is_some()
}

/// sys.stdout.write(text): to the innermost capture, else to the tee, else to the real stdout.
pub fn write_out(text: &str) {
    if write_captured(text) {
        return;
    }
    // Comment (invariant): the tee is taken out of its slot while it runs, so a tee that prints (or calls real_write) never deadlocks; a set_tee made from inside it wins over putting it back
    let tee = TEE.lock().unwrap_or_else(|e| e.into_inner()).take();
    match tee {
        Some(mut f) => {
            f(text);
            let mut slot = TEE.lock().unwrap_or_else(|e| e.into_inner());
            if slot.is_none() {
                *slot = Some(f);
            }
        }
        None => real_write(text),
    }
}

/// print(text): text and a newline through write_out.
pub fn print(text: &str) {
    write_out(&format!("{text}\n"));
}

/// Opens a capture (contextlib.redirect_stdout into a StringIO); captures nest.
pub fn push_capture() {
    #[cfg(test)]
    return TEST_CAPTURES.with(|c| c.borrow_mut().push(String::new()));
    #[allow(unreachable_code)]
    CAPTURES.lock().unwrap_or_else(|e| e.into_inner()).push(String::new());
}

/// Closes the innermost capture and returns what was printed into it.
pub fn pop_capture() -> String {
    #[cfg(test)]
    return TEST_CAPTURES.with(|c| c.borrow_mut().pop().unwrap_or_default());
    #[allow(unreachable_code)]
    CAPTURES.lock().unwrap_or_else(|e| e.into_inner()).pop().unwrap_or_default()
}

/// sys.stdout = tee (Some) or back to the real stdout (None); returns the tee it replaced.
pub fn set_tee(tee: Option<Tee>) -> Option<Tee> {
    std::mem::replace(&mut *TEE.lock().unwrap_or_else(|e| e.into_inner()), tee)
}

#[cfg(test)]
mod print_layer_tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn capture_and_tee() {
        push_capture();
        print("a");
        push_capture();
        write_out("b");
        assert_eq!(pop_capture(), "b");
        assert_eq!(pop_capture(), "a\n");
        let seen = Arc::new(Mutex::new(String::new()));
        let s2 = seen.clone();
        let old = set_tee(Some(Box::new(move |t: &str| s2.lock().unwrap().push_str(t))));
        push_capture();
        print("hidden");
        assert_eq!(pop_capture(), "hidden\n");
        print("teed");
        let _ = set_tee(old);
        assert_eq!(seen.lock().unwrap().as_str(), "teed\n");
    }
}
