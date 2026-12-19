//! Signed updates with automatic rollback.
//!
//! 1. [`prepare`] (the app's worker, in the background): the bundled brain
//!    downloads the newer release's installer, verified by its Ed25519-signed
//!    manifest (`windolive update download`), and this version's own signed
//!    installer (`windolive update fetch`): the copy to go back to. No
//!    rollback copy, no update.
//! 2. The person clicks "Update now": the app copies itself next to the
//!    files as the updater, starts it with `--apply-update`, and quits.
//! 3. [`apply`] (the updater): installs the new MSI, starts the new app and
//!    waits for it to say it works (it writes `healthy` once its brain is
//!    up). If the install fails, nothing changed. If the new app does not
//!    get there in time, the old MSI is installed again, that version is
//!    never offered again, and the old app starts and says what happened.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

const HEALTH_WAIT: Duration = Duration::from_secs(150);
const NO_WINDOW: u32 = 0x0800_0000;
pub const APPLY_ARG: &str = "--apply-update";

/// %LOCALAPPDATA%\Windolive\updates
pub fn dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Windolive")
        .join("updates")
}

/// A verified update, ready to install, with the copy to go back to.
#[derive(Debug, Clone)]
pub struct Ready {
    pub version: String,
    pub new_msi: PathBuf,
    pub old_msi: PathBuf,
}

fn brain_json(python: &Path, args: &[&str]) -> Result<Value, String> {
    use std::os::windows::process::CommandExt;
    let out = Command::new(python)
        .args(["-I", "-B", "-m", "windolive.cli", "update"])
        .args(args)
        .arg("--json")
        .stdin(Stdio::null())
        .creation_flags(NO_WINDOW)
        .output()
        .map_err(|e| format!("update check: {e}"))?;
    serde_json::from_slice(&out.stdout).map_err(|_| {
        format!(
            "update check: {}",
            String::from_utf8_lossy(&out.stderr)
                .trim()
                .chars()
                .take(200)
                .collect::<String>()
        )
    })
}

fn skipped() -> Vec<String> {
    std::fs::read_to_string(dir().join("skip"))
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

/// Look for a signed newer release and download it with the rollback copy.
/// Ok(None): up to date, no key, a version that was rolled back, or no build.
pub fn prepare(python: &Path, current: &str) -> Result<Option<Ready>, String> {
    let d = dir();
    let new_dir = d.join("new");
    let _ = std::fs::remove_dir_all(&new_dir);
    let new = brain_json(
        python,
        &["download", "--current", current, "--to", &new_dir.to_string_lossy()],
    )?;
    match new["status"].as_str() {
        Some("downloaded") => {}
        Some("error") => return Err(new["error"].as_str().unwrap_or("update check failed").to_string()),
        _ => return Ok(None),
    }
    let version = new["version"].as_str().unwrap_or_default().to_string();
    let new_msi = PathBuf::from(new["path"].as_str().unwrap_or_default());
    if version.is_empty() || !new_msi.is_file() {
        return Err("update check: no file".into());
    }
    if skipped().contains(&version) {
        let _ = std::fs::remove_dir_all(&new_dir);
        return Ok(None);
    }
    let old_dir = d.join("rollback");
    let _ = std::fs::remove_dir_all(&old_dir);
    let old = brain_json(
        python,
        &["fetch", "--current", current, "--to", &old_dir.to_string_lossy()],
    )?;
    if old["status"].as_str() != Some("downloaded") {
        let _ = std::fs::remove_dir_all(&new_dir);
        return Err(format!(
            "no signed copy of {current} to go back to, so {version} is not installed ({})",
            old["error"].as_str().unwrap_or("not found")
        ));
    }
    let old_msi = PathBuf::from(old["path"].as_str().unwrap_or_default());
    Ok(Some(Ready {
        version,
        new_msi,
        old_msi,
    }))
}

/// The app works (its brain is up): tell a waiting updater.
pub fn mark_healthy(version: &str) {
    let _ = std::fs::create_dir_all(dir());
    let _ = std::fs::write(dir().join("healthy"), version);
}

/// What the last update did, once (shown on the bar at start).
pub fn take_result() -> Option<String> {
    let p = dir().join("result");
    let r = std::fs::read_to_string(&p).ok()?;
    let _ = std::fs::remove_file(p);
    Some(r)
}

/// Start the updater for `ready` (a copy of this exe, so the install can
/// replace the original) and return; the caller quits right after.
pub fn launch(ready: &Ready, current: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let updater = dir().join("windolive-updater.exe");
    std::fs::copy(&exe, &updater).map_err(|e| format!("updater: {e}"))?;
    Command::new(&updater)
        .arg(APPLY_ARG)
        .arg(&ready.new_msi)
        .arg(&ready.old_msi)
        .arg(&ready.version)
        .arg(current)
        .arg(&exe)
        .creation_flags(NO_WINDOW | 0x0000_0008) // DETACHED_PROCESS
        .spawn()
        .map_err(|e| format!("updater: {e}"))?;
    Ok(())
}

fn log(line: &str) {
    use std::io::Write as _;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir().join("update.log"))
    {
        let _ = writeln!(f, "{line}");
    }
}

fn msiexec(msi: &Path, what: &str) -> i32 {
    let logfile = dir().join(format!("msiexec-{what}.log"));
    let code = Command::new("msiexec.exe")
        .arg("/i")
        .arg(msi)
        .args(["/qb!", "/norestart", "/l*v"])
        .arg(logfile)
        .status()
        .ok()
        .and_then(|s| s.code())
        .unwrap_or(-1);
    log(&format!("msiexec {what}: {code}"));
    code
}

fn other_app_running() -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
    // SAFETY: opening a named mutex only to see whether it exists.
    match unsafe {
        OpenMutexW(
            SYNCHRONIZATION_SYNCHRONIZE,
            false,
            windows::core::w!("Local\\WindoliveApp"),
        )
    } {
        Ok(h) => {
            // SAFETY: our own handle.
            unsafe {
                let _ = CloseHandle(h);
            }
            true
        }
        Err(_) => false,
    }
}

/// The updater (`windolive-updater.exe --apply-update NEW OLD VERSION
/// CURRENT APP`). Returns the exit code.
pub fn apply(args: &[String]) -> i32 {
    let [new_msi, old_msi, version, current, app] = args else {
        return 2;
    };
    let (new_msi, old_msi, app) = (PathBuf::from(new_msi), PathBuf::from(old_msi), PathBuf::from(app));
    log(&format!("update {current} -> {version}"));
    let start = Instant::now();
    while other_app_running() && start.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(250));
    }
    let _ = std::fs::remove_file(dir().join("healthy"));
    let result = |text: String| {
        log(&text);
        let _ = std::fs::write(dir().join("result"), text);
    };
    let code = msiexec(&new_msi, "update");
    if code != 0 && code != 3010 {
        // Windows Installer undid the failed install: the old version is still there.
        result(format!(
            "The update to {version} did not install (code {code}); you are still on {current}."
        ));
        let _ = Command::new(&app).spawn();
        return 1;
    }
    let mut child = Command::new(&app).spawn().ok();
    let start = Instant::now();
    let healthy = loop {
        if std::fs::read_to_string(dir().join("healthy")).is_ok_and(|v| v.trim() == version) {
            break true;
        }
        let exited = child.as_mut().is_none_or(|c| c.try_wait().ok().flatten().is_some());
        if start.elapsed() > HEALTH_WAIT || (exited && start.elapsed() > Duration::from_secs(20)) {
            break false;
        }
        std::thread::sleep(Duration::from_millis(500));
    };
    if healthy {
        result(format!("Updated to Windolive {version}."));
        let _ = std::fs::remove_dir_all(dir().join("new"));
        return 0;
    }
    if let Some(c) = child.as_mut() {
        let _ = c.kill();
    }
    let _ = Command::new("taskkill.exe")
        .args(["/F", "/IM", "windolive-app.exe"])
        .status();
    let mut skip = skipped();
    skip.push(version.clone());
    let _ = std::fs::write(dir().join("skip"), skip.join("\n"));
    let back = msiexec(&old_msi, "rollback");
    result(if back == 0 || back == 3010 {
        format!(
            "Windolive {version} did not start, so it went back to {current} on its own. It will not be offered again."
        )
    } else {
        format!(
            "Windolive {version} did not start and going back to {current} failed (code {back}). Reinstall it from the releases page."
        )
    });
    let _ = Command::new(&app).spawn();
    1
}
