// /llm_harness/rust/crates/harness-core/src/engine/r2/filecache.rs
//! What a run last read out of a project's files, kept on this computer by size and time, so a run on a network drive opens only the files that changed.
use crate::engine::common::{load_json, now, save_json_raw, sha1_hex};
use serde_json::{json, Map, Value};
use std::fs::Metadata;
use std::path::PathBuf;

/// What was read from the files of one folder, for one purpose; a file not asked for again is dropped at `save`.
pub struct FileCache {
    path: PathBuf,
    old: Map<String, Value>,
    used: Map<String, Value>,
    changed: bool,
}

/// A file's last change in seconds since 1970; 0 when the system does not say.
pub fn mtime(md: &Metadata) -> f64 {
    md.modified().ok().and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_secs_f64())
}

/// The cache file of `what` for a folder: under the harness home, never in the project.
pub fn cache_path(what: &str, folder: &str) -> PathBuf {
    PathBuf::from(crate::engine::r4b::install::home_dir()).join("cache").join(format!("{what}-{}.json", &sha1_hex(folder.as_bytes())[..16]))
}

impl FileCache {
    pub fn open(what: &str, folder: &str) -> Self {
        Self::at(cache_path(what, folder))
    }

    fn at(path: PathBuf) -> Self {
        let old = load_json(&path, json!({})).as_object().cloned().unwrap_or_default();
        FileCache { path, old, used: Map::new(), changed: false }
    }

    /// What `read` gave for this file while its size and time stay the same; None from `read` is not kept.
    pub fn get(&mut self, name: &str, md: &Metadata, read: impl FnOnce() -> Option<Value>) -> Option<Value> {
        let stamp = json!(format!("{}:{:.6}", md.len(), mtime(md)));
        if let Some(hit) = self.old.get(name).filter(|h| h["at"] == stamp) {
            self.used.insert(name.to_string(), hit.clone());
            return Some(hit["is"].clone());
        }
        let is = read()?;
        // Comment (constraint): a file written in the last seconds can change again within the same time stamp, which on some drives counts whole seconds, so it is read again next time
        if (now() - mtime(md)).abs() > 3.0 {
            self.used.insert(name.to_string(), json!({"at": stamp, "is": is.clone()}));
            self.changed = true;
        }
        Some(is)
    }

    /// Keep it for the next run; a cache that cannot be written only costs the time it would have saved.
    pub fn save(self) {
        if self.changed || self.used.len() != self.old.len() {
            let _ = save_json_raw(&self.path, &Value::Object(self.used));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    #[test]
    fn a_file_is_read_again_only_when_its_size_or_time_changed() {
        let d = std::env::temp_dir().join(format!("filecache_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        crate::storage::make_dirs(&d).unwrap();
        let (f, store) = (d.join("a"), d.join("cache.json"));
        let write = |text: &str, age: u64| {
            std::fs::write(&f, text).unwrap();
            std::fs::File::options().write(true).open(&f).unwrap().set_modified(SystemTime::now() - Duration::from_secs(age)).unwrap();
        };
        let ask = || {
            let (mut c, mut reads) = (FileCache::at(store.clone()), 0);
            let got = c.get("a", &std::fs::metadata(&f).unwrap(), || {
                reads += 1;
                Some(json!(std::fs::read_to_string(&f).unwrap()))
            });
            c.save();
            (got.unwrap(), reads)
        };
        write("one", 100);
        assert_eq!(ask(), (json!("one"), 1));
        assert_eq!(ask(), (json!("one"), 0), "unchanged: not opened");
        write("two", 50);
        assert_eq!(ask(), (json!("two"), 1), "same size, another time");
        write("new", 0);
        assert_eq!(ask(), (json!("new"), 1));
        assert_eq!(ask(), (json!("new"), 1), "written just now: read again, never trusted");
        let mut c = FileCache::at(store.clone());
        assert_eq!(c.get("a", &std::fs::metadata(&f).unwrap(), || None), None);
        c.save();
        assert_eq!(load_json(&store, json!(null)), json!({}), "a file no longer asked for is dropped");
        let _ = std::fs::remove_dir_all(&d);
    }
}
