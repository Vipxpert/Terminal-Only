// /llm_harness/rust/crates/harness-desk/src/updater.rs
//! Self-updater helpers for downloading and atomically replacing the prebuilt
//! OS-specific `llm_harness` binary from GitHub Releases (Batch 2).

use harness_core::hunk::write_atomic;
use serde::Deserialize;
use std::path::Path;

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

#[cfg(test)]
mod tests {
    use super::*;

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
}
