// /llm_harness/rust/crates/harness-core/src/engine/r2/installsteps.rs
//! The two install questions run.cmd and run.sh still ask Python (docs/specs/launchers-without-python.md step 1): the version written in a harness file, and whether the installed Rust binaries are older than their sources.

use regex::Regex;
use std::path::Path;
use std::sync::LazyLock;
use std::time::UNIX_EPOCH;

static VERSION_LINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?m)^VERSION = ["']([0-9.]+)["']"#).unwrap());

/// The version run.cmd's :getver reads: 'none' when the file is missing, 'unknown' when it has no VERSION line, else the number.
pub fn file_version(path: &str) -> String {
    if !Path::new(path).is_file() {
        return "none".into();
    }
    let raw = std::fs::read(path).unwrap_or_default();
    let text = String::from_utf8_lossy(&raw);
    VERSION_LINE.captures(&text).map_or("unknown".into(), |c| c[1].to_string())
}

fn mtime(p: &Path) -> f64 {
    std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_secs_f64())
}

fn newest_under(dir: &Path, exts: &[&str]) -> f64 {
    let mut best = 0.0f64;
    let Ok(rd) = std::fs::read_dir(dir) else { return best };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            best = best.max(newest_under(&p, exts));
        } else if exts.iter().any(|x| p.to_string_lossy().ends_with(x)) {
            best = best.max(mtime(&p));
        }
    }
    best
}

// Comment (decision): the same test run.cmd's :sync_rust_bin asks Python: the newest .rs/.toml/.txt/.html under rust/crates, or rust/Cargo.toml and Cargo.lock, against the OLDER of the installed binaries, a missing one counting as never built
/// True when the Rust sources in src are newer than the oldest of the given binaries (a missing binary is always older).
pub fn rust_sources_newer(src: &str, bins: &[String]) -> bool {
    let built = bins.iter().map(|b| if Path::new(b).is_file() { mtime(Path::new(b)) } else { 0.0 }).fold(f64::INFINITY, f64::min);
    let built = if built.is_finite() { built } else { 0.0 };
    let rust = Path::new(src).join("rust");
    let mut latest = newest_under(&rust.join("crates"), &[".rs", ".toml", ".txt", ".html"]);
    for f in ["Cargo.toml", "Cargo.lock"] {
        latest = latest.max(mtime(&rust.join(f)));
    }
    latest > built
}

/// The install steps this file answers, for install_step_cli: 'version [file]' prints a harness file's version (none, unknown or the number; with no file, this program's own) and exits 0; 'stale <src> <bin>...' exits 0 when the binaries need a rebuild and 1 when they are up to date, the codes the Python check gave. None for any other step.
pub fn install_step_more(step: &str, rest: &[String]) -> Option<i32> {
    match step {
        "version" => {
            match rest.get(1) {
                Some(f) => println!("{}", file_version(f)),
                None => println!("{}", crate::engine::r1::consts::VERSION),
            }
            Some(0)
        }
        "stale" => Some(if rest.len() >= 3 && rust_sources_newer(&rest[1], &rest[2..]) { 0 } else if rest.len() >= 3 { 1 } else { 2 }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    fn temp(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("lh-installsteps-{tag}-{}-{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn touch(p: &Path, secs_ago: u64) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, "x").unwrap();
        let f = std::fs::File::options().write(true).open(p).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(secs_ago)).unwrap();
    }

    #[test]
    fn the_version_line_is_read_as_getver_reads_it() {
        let d = temp("ver");
        let f = d.join("harness.py");
        assert_eq!(file_version(&f.to_string_lossy()), "none");
        std::fs::write(&f, "import os\nVERSION = \"3.21\"\nX = 1\n").unwrap();
        assert_eq!(file_version(&f.to_string_lossy()), "3.21");
        std::fs::write(&f, "VERSION = '3.4.1'  # note\n").unwrap();
        assert_eq!(file_version(&f.to_string_lossy()), "3.4.1");
        std::fs::write(&f, "  VERSION = \"9\"\nversion = \"1\"\n").unwrap();
        assert_eq!(file_version(&f.to_string_lossy()), "unknown", "only a VERSION line at the start of a line counts");
        assert_eq!(install_step_more("version", &["version".into(), f.to_string_lossy().into()]), Some(0));
        assert_eq!(install_step_more("refusal", &[]), None);
    }

    #[test]
    fn binaries_older_than_any_source_are_stale() {
        let d = temp("stale");
        let src = d.join("src");
        let (b1, b2) = (d.join("bin/llm_harness"), d.join("bin/llm_harness_engine"));
        touch(&src.join("rust/crates/a/src/lib.rs"), 500);
        touch(&src.join("rust/Cargo.toml"), 500);
        touch(&b1, 100);
        touch(&b2, 100);
        let bins = vec![b1.to_string_lossy().into_owned(), b2.to_string_lossy().into_owned()];
        let s = src.to_string_lossy().into_owned();
        assert!(!rust_sources_newer(&s, &bins), "built after every source");
        touch(&src.join("rust/crates/a/assets/page.html"), 50);
        assert!(rust_sources_newer(&s, &bins), "an embedded page changed after the build");
        touch(&src.join("rust/crates/a/assets/page.html"), 500);
        touch(&src.join("rust/crates/a/notes.md"), 10);
        assert!(!rust_sources_newer(&s, &bins), "a file type the build does not embed");
        touch(&src.join("rust/Cargo.lock"), 50);
        assert!(rust_sources_newer(&s, &bins), "the lock file changed");
        touch(&src.join("rust/Cargo.lock"), 500);
        std::fs::remove_file(&b2).unwrap();
        assert!(rust_sources_newer(&s, &bins), "a missing binary is never up to date");
        let args = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(install_step_more("stale", &args(&["stale", &s, &bins[0], &bins[1]])), Some(0));
        assert_eq!(install_step_more("stale", &args(&["stale", &s])), Some(2), "no binary named is a usage error");
    }
}
