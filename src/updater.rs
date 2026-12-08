use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const DEFAULT_REPO: &str = "agnogad/ohmybrain";

#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

#[derive(Debug, Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct UpdateCache {
    checked_at: u64,
    latest_version: String,
    release_url: String,
}

fn parse_semver(v: &str) -> (u64, u64, u64) {
    let clean = v.trim().trim_start_matches('v');
    let mut parts = clean.split('.').map(|p| {
        p.split('-')
            .next()
            .unwrap_or("0")
            .parse::<u64>()
            .unwrap_or(0)
    });
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    parse_semver(latest) > parse_semver(current)
}

fn platform_asset_name() -> &'static str {
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        "ohmybrain-linux-x86_64"
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        "ohmybrain-linux-aarch64"
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        "ohmybrain-macos-x86_64"
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        "ohmybrain-macos-aarch64"
    }
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        "ohmybrain-windows-x86_64.exe"
    }
    #[cfg(not(any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "aarch64"),
        all(target_os = "macos", target_arch = "x86_64"),
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "windows", target_arch = "x86_64"),
    )))]
    {
        "ohmybrain-unknown"
    }
}

fn http_get_text(url: &str) -> Result<String, String> {
    let out = Command::new("curl")
        .args([
            "-fsSL",
            "--max-time",
            "10",
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            "User-Agent: ohmybrain-updater",
            url,
        ])
        .output()
        .map_err(|e| format!("curl unavailable: {}", e))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    String::from_utf8(out.stdout).map_err(|e| e.to_string())
}

fn http_download_file(url: &str, dest: &Path) -> Result<(), String> {
    let out = Command::new("curl")
        .args([
            "-fsSL",
            "--max-time",
            "60",
            "-H",
            "User-Agent: ohmybrain-updater",
            "-o",
            &dest.to_string_lossy(),
            url,
        ])
        .output()
        .map_err(|e| format!("curl unavailable: {}", e))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(())
}

pub type ReleaseInfo = (String, String, Vec<(String, String)>);

pub fn check_latest_release(repo: Option<&str>) -> Result<ReleaseInfo, String> {
    let target_repo = repo.unwrap_or(DEFAULT_REPO);
    let url = format!("https://api.github.com/repos/{}/releases/latest", target_repo);
    let body = http_get_text(&url)?;
    let rel: GitHubRelease =
        serde_json::from_str(&body).map_err(|e| format!("Invalid release JSON: {}", e))?;
    let assets = rel
        .assets
        .into_iter()
        .map(|a| (a.name, a.browser_download_url))
        .collect();
    Ok((rel.tag_name, rel.html_url, assets))
}

pub fn maybe_notify_update(root: &Path) {
    let cache_path = root.join(".ohmybrain/update-check.json");
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    if let Ok(raw) = fs::read_to_string(&cache_path) {
        if let Ok(c) = serde_json::from_str::<UpdateCache>(&raw) {
            if now.saturating_sub(c.checked_at) < 86_400 {
                if is_newer(&c.latest_version, env!("CARGO_PKG_VERSION")) {
                    eprintln!(
                        "Update available: {} -> {} (run `ohmybrain update`)",
                        env!("CARGO_PKG_VERSION"),
                        c.latest_version
                    );
                }
                return;
            }
        }
    }

    if let Ok((tag, url, _)) = check_latest_release(None) {
        let _ = fs::create_dir_all(root.join(".ohmybrain"));
        let cache = UpdateCache {
            checked_at: now,
            latest_version: tag.clone(),
            release_url: url,
        };
        let _ = fs::write(&cache_path, serde_json::to_string(&cache).unwrap_or_default());
        if is_newer(&tag, env!("CARGO_PKG_VERSION")) {
            eprintln!(
                "Update available: {} -> {} (run `ohmybrain update`)",
                env!("CARGO_PKG_VERSION"),
                tag
            );
        }
    }
}

pub fn run_update(check_only: bool, repo: Option<&str>) -> Result<(), String> {
    let current = env!("CARGO_PKG_VERSION");
    let target_repo = repo.unwrap_or(DEFAULT_REPO);
    println!("Current version: v{}", current);

    let (tag, html_url, assets) = match check_latest_release(Some(target_repo)) {
        Ok(res) => res,
        Err(e) => {
            return Err(format!(
                "Could not fetch latest release from github.com/{}: {}",
                target_repo, e
            ));
        }
    };

    if !is_newer(&tag, current) {
        println!("ohmybrain is already up to date ({}).", tag);
        return Ok(());
    }

    println!("New version available: {} ({})", tag, html_url);
    if check_only {
        println!("Run `ohmybrain update` to install.");
        return Ok(());
    }

    let asset_name = platform_asset_name();
    let Some((_, dl_url)) = assets.iter().find(|(n, _)| n == asset_name) else {
        return Err(format!(
            "No prebuilt binary '{}' found in release {}. Update via: cargo install --git https://github.com/{} --force",
            asset_name, tag, target_repo
        ));
    };

    let tmp_dir = std::env::temp_dir().join(format!("ohmybrain-upd-{}", std::process::id()));
    fs::create_dir_all(&tmp_dir).map_err(|e| e.to_string())?;
    let tmp_bin = tmp_dir.join(asset_name);

    println!("Downloading {}...", asset_name);
    http_download_file(dl_url, &tmp_bin)?;

    // Optional SHA-256 verification if .sha256 asset is published
    let sha_name = format!("{}.sha256", asset_name);
    if let Some((_, sha_url)) = assets.iter().find(|(n, _)| n == &sha_name) {
        let expected_raw = http_get_text(sha_url)?;
        let expected_hex = expected_raw
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_lowercase();
        let bytes = fs::read(&tmp_bin).map_err(|e| e.to_string())?;
        let actual_hex = hex::encode(Sha256::digest(&bytes));
        if expected_hex != actual_hex {
            let _ = fs::remove_dir_all(&tmp_dir);
            return Err(format!(
                "SHA-256 verification failed: expected {}, got {}",
                expected_hex, actual_hex
            ));
        }
        println!("SHA-256 verified.");
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&tmp_bin).map_err(|e| e.to_string())?.permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&tmp_bin, perms).map_err(|e| e.to_string())?;
    }

    let exe_path: PathBuf = std::env::current_exe().map_err(|e| e.to_string())?;
    let backup_path = exe_path.with_extension("bak");
    if backup_path.exists() {
        let _ = fs::remove_file(&backup_path);
    }

    fs::rename(&exe_path, &backup_path)
        .map_err(|e| format!("Failed to stage backup of {}: {}", exe_path.display(), e))?;

    if let Err(e) = fs::copy(&tmp_bin, &exe_path) {
        let _ = fs::rename(&backup_path, &exe_path);
        let _ = fs::remove_dir_all(&tmp_dir);
        return Err(format!("Failed to install new binary: {}", e));
    }

    let _ = fs::remove_file(&backup_path);
    let _ = fs::remove_dir_all(&tmp_dir);
    println!("Updated ohmybrain to {} at {}", tag, exe_path.display());
    Ok(())
}
