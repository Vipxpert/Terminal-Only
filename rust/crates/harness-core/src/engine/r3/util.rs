// /port-r2/rust/crates/harness-core/src/engine/r3/util.rs
// Small Python-semantics helpers r3 needs beyond r2's pyutil (which r3 uses too): json.dumps(ensure_ascii=False), uuid4, str.format with named fields, os.path.expanduser("~").

use crate::engine::common::dumps;
use serde_json::Value;
use std::sync::atomic::{AtomicU64, Ordering};

/// json.dumps(v, ensure_ascii=False): dumps, with the \uXXXX escapes of printable characters turned back into the characters (control characters stay escaped, as Python keeps them).
pub fn dumps_noascii(v: &Value, indent: Option<usize>) -> String {
    let s = dumps(v, indent, false);
    let cs: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let hex = |i: usize| -> Option<u32> { cs.get(i..i + 4).and_then(|h| u32::from_str_radix(&h.iter().collect::<String>(), 16).ok()) };
    let mut i = 0;
    while i < cs.len() {
        if cs[i] == '\\' && i + 1 < cs.len() {
            if cs[i + 1] == 'u' {
                if let Some(u) = hex(i + 2) {
                    if (0xD800..0xDC00).contains(&u) && cs.get(i + 6) == Some(&'\\') && cs.get(i + 7) == Some(&'u') {
                        if let Some(lo) = hex(i + 8).filter(|l| (0xDC00..0xE000).contains(l)) {
                            if let Some(c) = char::from_u32(0x10000 + ((u - 0xD800) << 10) + (lo - 0xDC00)) {
                                out.push(c);
                                i += 12;
                                continue;
                            }
                        }
                    }
                    if u >= 0x20 {
                        if let Some(c) = char::from_u32(u) {
                            out.push(c);
                            i += 6;
                            continue;
                        }
                    }
                }
            }
            out.push(cs[i]);
            out.push(cs[i + 1]);
            i += 2;
            continue;
        }
        out.push(cs[i]);
        i += 1;
    }
    out
}

static RAND_N: AtomicU64 = AtomicU64::new(0);

// Comment (workaround): the crate has no rand dependency; RandomState is keyed from the OS's randomness, so SipHash over a counter and the clock gives unpredictable bits for uuid4 and tokens
fn rand_u64() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u64(RAND_N.fetch_add(1, Ordering::Relaxed));
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    h.finish()
}

fn uuid_bytes() -> [u8; 16] {
    let mut b = [0u8; 16];
    b[..8].copy_from_slice(&rand_u64().to_le_bytes());
    b[8..].copy_from_slice(&rand_u64().to_le_bytes());
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    b
}

/// uuid.uuid4().hex
pub fn uuid4_hex() -> String {
    uuid_bytes().iter().map(|x| format!("{x:02x}")).collect()
}

/// str(uuid.uuid4())
pub fn uuid4() -> String {
    let h = uuid4_hex();
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

/// template.format(**fields) for named fields: {name} is replaced, {{ and }} become { and }.
pub fn py_format(template: &str, fields: &[(&str, &str)]) -> String {
    let mut out = String::new();
    let mut it = template.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '{' if it.peek() == Some(&'{') => {
                it.next();
                out.push('{');
            }
            '}' if it.peek() == Some(&'}') => {
                it.next();
                out.push('}');
            }
            '{' => {
                let mut key = String::new();
                for k in it.by_ref() {
                    if k == '}' {
                        break;
                    }
                    key.push(k);
                }
                out.push_str(fields.iter().find(|(k, _)| *k == key).map(|(_, v)| *v).unwrap_or(""));
            }
            _ => out.push(c),
        }
    }
    out
}

/// os.path.expanduser("~")
pub fn expand_home() -> String {
    let e = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    if cfg!(windows) {
        e("USERPROFILE").or_else(|| Some(format!("{}{}", e("HOMEDRIVE")?, e("HOMEPATH")?))).unwrap_or_else(|| "~".into())
    } else {
        e("HOME").unwrap_or_else(|| "~".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn helpers() {
        assert_eq!(dumps_noascii(&json!({"a": "\u{e9}\u{1F600}\n\\u"}), None), "{\"a\": \"\u{e9}\u{1F600}\\n\\\\u\"}");
        let u = uuid4();
        assert_eq!(u.len(), 36);
        assert_eq!(&u[14..15], "4");
        assert_ne!(uuid4_hex(), uuid4_hex());
        assert_eq!(py_format("{a} {{x}} {b}", &[("a", "1"), ("b", "2")]), "1 {x} 2");
    }
}
