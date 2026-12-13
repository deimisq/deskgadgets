//! App self-update from the GitHub releases of the project: find a newer release, download its
//! installer (verified against the SHA-256 GitHub publishes for it) and run it in update mode.
use crate::package;
use std::path::PathBuf;
use windows::core::HSTRING;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const LATEST: &str = "https://api.github.com/repos/deimisq/deskgadgets/releases/latest";
/// Installers are only taken from this project's own releases.
const DOWNLOADS: &str = "https://github.com/deimisq/deskgadgets/releases/download/";

pub struct Release {
    pub version: String,
    url: String,
    sha256: String,
}

/// The latest release, if it is newer than this build.
pub fn check() -> Result<Option<Release>, String> {
    let data = package::download(LATEST)?;
    let r: serde_json::Value = serde_json::from_slice(&data).map_err(|e| format!("respuesta inválida de GitHub: {e}"))?;
    let version = r["tag_name"].as_str().unwrap_or_default().trim_start_matches('v').to_string();
    if !newer(&version, env!("CARGO_PKG_VERSION")) {
        return Ok(None);
    }
    let asset = r["assets"].as_array().into_iter().flatten()
        .find(|a| a["name"].as_str().is_some_and(|n| n.starts_with("DeskGadgets-Setup-") && n.ends_with(".exe")))
        .ok_or("la versión nueva no trae instalador")?;
    let url = asset["browser_download_url"].as_str().unwrap_or_default().to_string();
    let sha256 = asset["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).unwrap_or_default().to_string();
    if !url.starts_with(DOWNLOADS) || sha256.len() != 64 {
        return Err("el instalador publicado no tiene un origen o un hash válidos".into());
    }
    Ok(Some(Release { version, url, sha256 }))
}

/// Downloads and verifies the installer into %APPDATA%\DeskGadgets\updates.
pub fn download(r: &Release) -> Result<PathBuf, String> {
    let data = package::download(&r.url)?;
    if !package::sha256_hex(&data).eq_ignore_ascii_case(&r.sha256) {
        return Err("el instalador descargado no coincide con su SHA-256".into());
    }
    let dir = dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("DeskGadgets-Setup-{}.exe", r.version));
    std::fs::write(&path, data).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Runs the installer for the same kind of install as this copy. It closes this app,
/// shows its progress and opens the new version (/UPDATE=1).
pub fn install(setup: &PathBuf) -> bool {
    let exe = std::env::current_exe().unwrap_or_default();
    let all_users = ["ProgramW6432", "ProgramFiles"].iter()
        .filter_map(|v| std::env::var_os(v))
        .any(|pf| exe.starts_with(pf));
    let args = format!("/SILENT /SUPPRESSMSGBOXES /NORESTART /UPDATE=1 {}", if all_users { "/ALLUSERS" } else { "/CURRENTUSER" });
    let r = unsafe { ShellExecuteW(None, &HSTRING::from("open"), &HSTRING::from(setup.as_os_str()), &HSTRING::from(args), None, SW_SHOWNORMAL) };
    r.0 as usize > 32
}

/// Installers left from earlier updates (the app only runs after they finished).
pub fn clean() {
    let _ = std::fs::remove_dir_all(dir());
}

fn dir() -> PathBuf { crate::data_dir().join("updates") }

/// Dotted version comparison ("0.10.0" > "0.9.1"); anything unparsable is not newer.
pub fn newer(candidate: &str, current: &str) -> bool {
    let parse = |v: &str| v.split('.').map(|p| p.parse::<u32>()).collect::<Result<Vec<_>, _>>();
    match (parse(candidate), parse(current)) {
        (Ok(a), Ok(b)) => a > b,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::newer;

    #[test]
    fn compares_versions() {
        assert!(newer("0.6.0", "0.5.0"));
        assert!(newer("0.10.0", "0.9.1"));
        assert!(newer("1.0.0", "0.99.0"));
        assert!(!newer("0.5.0", "0.5.0"));
        assert!(!newer("0.4.9", "0.5.0"));
        assert!(!newer("", "0.5.0"));
        assert!(!newer("0.6.0-beta", "0.5.0"));
    }
}
