// /llm_harness/rust/crates/harness-desk/src/updater.rs
//! Self-updater helpers for downloading and atomically replacing the prebuilt
//! OS-specific `llm_harness` binary from GitHub Releases (Batch 2).

use harness_core::hunk::write_atomic;
use serde::Deserialize;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Map `(os, arch)` to the canonical GitHub Release asset filename.
pub fn release_asset_name(os: &str, arch: &str) -> Result<&'static str, String> {
    match (os, arch) {
        ("windows", "x86_64") => Ok("llm_harness-windows-x86_64.exe"),
        ("linux", "x86_64") => Ok("llm_harness-linux-x86_64"),
        ("macos", "aarch64") => Ok("llm_harness-macos-aarch64"),
        ("macos", "x86_64") => Ok("llm_harness-macos-x86_64"),
        _ => Err(format!("unsupported platform for prebuilt release: {os}/{arch}")),
    }
}

#[derive(Debug, Deserialize)]
struct ReleaseAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Debug, Deserialize)]
struct ReleasePayload {
    tag_name: String,
    #[serde(default)]
    assets: Vec<ReleaseAsset>,
}

/// Extract `(tag_name, download_url)` for `asset_name` from a GitHub Releases API JSON payload.
pub fn select_asset_url(release_json: &str, asset_name: &str) -> Result<(String, String), String> {
    let payload: ReleasePayload = serde_json::from_str(release_json)
        .map_err(|e| format!("invalid GitHub release JSON: {e}"))?;
    for a in payload.assets {
        if a.name == asset_name {
            return Ok((payload.tag_name, a.browser_download_url));
        }
    }
    Err(format!(
        "release {} has no asset named '{asset_name}'",
        payload.tag_name
    ))
}

/// Atomically install a downloaded binary to `dest_path` (setting executable bit on Unix).
pub fn install_binary_atomic(bytes: &[u8], dest_path: &Path) -> Result<(), String> {
    if bytes.is_empty() {
        return Err("refusing to install empty binary".to_string());
    }
    write_atomic(dest_path, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(dest_path, perms)
            .map_err(|e| format!("chmod +x failed: {e}"))?;
    }
    Ok(())
}

/// Default per-user install destination (`~/.llm_harness/bin/llm_harness[.exe]`).
pub fn default_install_bin_path() -> Result<PathBuf, String> {
    let home = env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .ok_or_else(|| "cannot determine HOME/USERPROFILE".to_string())?;
    let bin = if cfg!(windows) { "llm_harness.exe" } else { "llm_harness" };
    Ok(PathBuf::from(home).join(".llm_harness").join("bin").join(bin))
}

/// Fetch raw bytes from `file://` (local/offline testing) or `https://` via system `curl`.
pub fn fetch_url_bytes(url: &str) -> Result<Vec<u8>, String> {
    if let Some(raw_path) = url.strip_prefix("file://") {
        return fs::read(raw_path).map_err(|e| format!("cannot read local asset '{raw_path}': {e}"));
    }
    let out = Command::new("curl")
        .args(["-fsSL", "-H", "User-Agent: llm_harness-updater", url])
        .output()
        .map_err(|e| format!("failed to run curl for '{url}': {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "curl failed for '{url}': {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(out.stdout)
}

/// Resolve the latest GitHub Release asset for the current OS/arch and atomically install it.
pub fn run_self_update(
    repo: &str,
    dest_path: &Path,
    release_json_override: Option<&str>,
    dry_run: bool,
) -> Result<String, String> {
    let asset = release_asset_name(std::env::consts::OS, std::env::consts::ARCH)?;
    let release_json = match release_json_override {
        Some(raw) => raw.to_string(),
        None => {
            let api_url = format!("https://api.github.com/repos/{repo}/releases/latest");
            let bytes = fetch_url_bytes(&api_url)?;
            String::from_utf8(bytes).map_err(|e| format!("release API response not UTF-8: {e}"))?
        }
    };
    let (tag, url) = select_asset_url(&release_json, asset)?;
    if dry_run {
        return Ok(format!(
            "dry-run: would install {tag} ({asset}) from {url} -> {}",
            dest_path.display()
        ));
    }
    let bytes = fetch_url_bytes(&url)?;
    install_binary_atomic(&bytes, dest_path)?;
    Ok(format!(
        "updated {} to {tag} ({} bytes)",
        dest_path.display(),
        bytes.len()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn resolves_platform_asset_and_parses_release_json() {
        assert_eq!(
            release_asset_name("windows", "x86_64").unwrap(),
            "llm_harness-windows-x86_64.exe"
        );
        assert_eq!(
            release_asset_name("linux", "x86_64").unwrap(),
            "llm_harness-linux-x86_64"
        );
        let json = r#"{
            "tag_name": "v3.22.0",
            "assets": [
                {"name": "llm_harness-linux-x86_64", "browser_download_url": "https://example.invalid/linux"},
                {"name": "llm_harness-windows-x86_64.exe", "browser_download_url": "https://example.invalid/win.exe"}
            ]
        }"#;
        let (tag, url) = select_asset_url(json, "llm_harness-windows-x86_64.exe").unwrap();
        assert_eq!(tag, "v3.22.0");
        assert_eq!(url, "https://example.invalid/win.exe");
    }

    #[test]
    fn self_update_installs_from_local_file_url() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let tmp = env::temp_dir().join(format!("lh_upd_{nanos}"));
        fs::create_dir_all(&tmp).unwrap();
        let src = tmp.join("fake_bin");
        let dst = tmp.join("installed_bin");
        fs::write(&src, b"ELF_FAKE_BINARY_PAYLOAD").unwrap();
        let asset = release_asset_name(std::env::consts::OS, std::env::consts::ARCH).unwrap();
        let json = format!(
            r#"{{"tag_name":"v3.22.0","assets":[{{"name":"{asset}","browser_download_url":"file://{}"}}]}}"#,
            src.display().to_string().replace('\\', "/")
        );
        let dry = run_self_update("Vipxpert/Terminal-Only", &dst, Some(&json), true).unwrap();
        assert!(dry.contains("dry-run:") && dry.contains("v3.22.0"));
        assert!(!dst.exists());
        let msg = run_self_update("Vipxpert/Terminal-Only", &dst, Some(&json), false).unwrap();
        assert!(msg.contains("v3.22.0"));
        assert_eq!(fs::read(&dst).unwrap(), b"ELF_FAKE_BINARY_PAYLOAD");
        let _ = fs::remove_dir_all(&tmp);
    }
}
