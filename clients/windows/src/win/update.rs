//! Signed updates with automatic rollback.
//!
//! 1. [`prepare`] (the app's update thread, in the background): the bundled
//!    brain asks GitHub whether a signed newer release exists (`windolive
//!    update check`); a version that was rolled back before stops here. Then
//!    it downloads that release's installer, verified by its Ed25519-signed
//!    manifest (`windolive update download`), and this version's own signed
//!    installer (`windolive update fetch`): the copy to go back to. No
//!    rollback copy, no update. Files already downloaded and still matching
//!    the signed manifest are kept, not downloaded again.
//! 2. The person clicks "Update now": the app copies itself next to the
//!    files as the updater, starts it with `--apply-update`, and quits.
//! 3. [`apply`] (the updater): moves both installers out of the download
//!    folders (the new app checks for updates too), hashes them again (they waited in
//!    the person's own folder, and the install runs as administrator) and
//!    installs nothing unless both still match the signed manifests. Then it
//!    installs the new MSI, starts the new app and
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
    /// SHA-256 (lowercase hex) of each installer, from its signed manifest.
    pub new_sha256: String,
    pub old_sha256: String,
}

/// What a check found.
#[derive(Debug, Clone)]
pub enum Found {
    /// Downloaded and verified, with the copy to go back to.
    Ready(Ready),
    /// Nothing newer, no update key in this build, or no build for this PC.
    UpToDate,
    /// A newer version that did not start here before (it was rolled back).
    Skipped(String),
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
    skipped_in(&dir())
}

fn skipped_in(d: &Path) -> Vec<String> {
    std::fs::read_to_string(d.join("skip"))
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

/// The brain's answer to `update check`: Ok(Some(version)) when a signed
/// newer release exists, Ok(None) when there is nothing to do.
pub fn check_answer(v: &Value) -> Result<Option<String>, String> {
    match v["status"].as_str() {
        Some("available") => match v["version"].as_str() {
            Some(version) if !version.is_empty() => Ok(Some(version.to_string())),
            _ => Err("update check: no version in the answer".into()),
        },
        Some("error") => Err(v["error"].as_str().unwrap_or("update check failed").to_string()),
        Some(_) => Ok(None),
        None => Err("update check: no answer".into()),
    }
}

/// A file the brain downloaded and verified: (path, SHA-256 from the signed
/// manifest). `download` answers with `asset.sha256`, `fetch` with `sha256`.
pub fn downloaded(v: &Value) -> Result<(PathBuf, String), String> {
    if v["status"].as_str() != Some("downloaded") {
        return Err(v["error"].as_str().unwrap_or("not found").to_string());
    }
    let path = PathBuf::from(v["path"].as_str().unwrap_or_default());
    let sha = v["asset"]["sha256"]
        .as_str()
        .or_else(|| v["sha256"].as_str())
        .unwrap_or_default()
        .to_string();
    if path.as_os_str().is_empty() || !is_sha256_hex(&sha) {
        return Err("the answer names no verified file".into());
    }
    Ok((path, sha))
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Look for a signed newer release; download it with the rollback copy.
pub fn prepare(python: &Path, current: &str) -> Result<Found, String> {
    let d = dir();
    // One request first, so a version that was rolled back is not
    // downloaded again (it is hundreds of megabytes).
    let Some(version) = check_answer(&brain_json(python, &["check", "--current", current])?)? else {
        return Ok(Found::UpToDate);
    };
    let new_dir = d.join("new");
    if skipped().contains(&version) {
        let _ = std::fs::remove_dir_all(&new_dir);
        return Ok(Found::Skipped(version));
    }
    let new = brain_json(
        python,
        &["download", "--current", current, "--to", &new_dir.to_string_lossy()],
    )?;
    if new["status"].as_str() == Some("error") {
        return Err(new["error"].as_str().unwrap_or("update check failed").to_string());
    }
    if new["status"].as_str() != Some("downloaded") {
        return Ok(Found::UpToDate);
    }
    // A release published between the two requests: take what was verified.
    let version = new["version"].as_str().unwrap_or(&version).to_string();
    if skipped().contains(&version) {
        let _ = std::fs::remove_dir_all(&new_dir);
        return Ok(Found::Skipped(version));
    }
    let (new_msi, new_sha256) = downloaded(&new).map_err(|e| format!("update check: {e}"))?;
    if !new_msi.is_file() {
        return Err("update check: no file".into());
    }
    let old_dir = d.join("rollback");
    let old = brain_json(
        python,
        &["fetch", "--current", current, "--to", &old_dir.to_string_lossy()],
    )?;
    let (old_msi, old_sha256) = downloaded(&old)
        .map_err(|e| format!("no signed copy of {current} to go back to, so {version} is not installed ({e})"))?;
    Ok(Found::Ready(Ready {
        version,
        new_msi,
        old_msi,
        new_sha256,
        old_sha256,
    }))
}

/// SHA-256 of a file (lowercase hex), with Windows' own implementation.
pub fn file_sha256(path: &Path) -> Result<String, String> {
    use std::io::Read as _;
    use windows::Win32::Security::Cryptography::{
        BCRYPT_HASH_HANDLE, BCRYPT_SHA256_ALG_HANDLE, BCryptCreateHash, BCryptDestroyHash, BCryptFinishHash,
        BCryptHashData,
    };
    let mut file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut hash = BCRYPT_HASH_HANDLE::default();
    // SAFETY: the SHA-256 pseudo-handle (Windows 10+); `hash` is ours and
    // destroyed below on every path.
    let st = unsafe { BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &mut hash, None, None, 0) };
    if st.is_err() {
        return Err(format!("SHA-256 is not available ({:#x})", st.0));
    }
    let result = (|| {
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = file.read(&mut buf).map_err(|e| format!("{}: {e}", path.display()))?;
            if n == 0 {
                break;
            }
            // SAFETY: `buf[..n]` is initialised and lives for the call.
            let st = unsafe { BCryptHashData(hash, &buf[..n], 0) };
            if st.is_err() {
                return Err(format!("SHA-256 failed ({:#x})", st.0));
            }
        }
        let mut out = [0u8; 32];
        // SAFETY: SHA-256 writes exactly 32 bytes.
        let st = unsafe { BCryptFinishHash(hash, &mut out, 0) };
        if st.is_err() {
            return Err(format!("SHA-256 failed ({:#x})", st.0));
        }
        Ok(out.iter().map(|b| format!("{b:02x}")).collect())
    })();
    // SAFETY: created above.
    unsafe {
        let _ = BCryptDestroyHash(hash);
    }
    result
}

/// The installer still is the file the signed manifest names.
fn unchanged(d: &Path, msi: &Path, sha256: &str) -> bool {
    match file_sha256(msi) {
        Ok(got) if got == sha256 => true,
        Ok(got) => {
            log(
                d,
                &format!("{}: SHA-256 {got}, the signed manifest says {sha256}", msi.display()),
            );
            false
        }
        Err(e) => {
            log(d, &format!("cannot hash {}: {e}", msi.display()));
            false
        }
    }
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
        .arg(&ready.new_sha256)
        .arg(&ready.old_sha256)
        .creation_flags(NO_WINDOW | 0x0000_0008) // DETACHED_PROCESS
        .spawn()
        .map_err(|e| format!("updater: {e}"))?;
    Ok(())
}

fn log(d: &Path, line: &str) {
    use std::io::Write as _;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(d.join("update.log"))
    {
        let _ = writeln!(f, "{line}");
    }
}

fn msiexec(d: &Path, msi: &Path, what: &str) -> i32 {
    let logfile = d.join(format!("msiexec-{what}.log"));
    let code = Command::new("msiexec.exe")
        .arg("/i")
        .arg(msi)
        .args(["/qb!", "/norestart", "/l*v"])
        .arg(logfile)
        .status()
        .ok()
        .and_then(|s| s.code())
        .unwrap_or(-1);
    log(d, &format!("msiexec {what}: {code}"));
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

/// Where the updater keeps the two installers while it works.
const APPLYING: &str = "applying";

/// Move both installers into `d\applying` (same folder tree, so a rename).
fn take_installers(d: &Path, new_msi: &Path, old_msi: &Path) -> std::io::Result<(PathBuf, PathBuf)> {
    let to = d.join(APPLYING);
    let _ = std::fs::remove_dir_all(&to);
    std::fs::create_dir_all(&to)?;
    let (new, old) = (to.join("new.msi"), to.join("old.msi"));
    std::fs::rename(new_msi, &new)?;
    std::fs::rename(old_msi, &old)?;
    Ok((new, old))
}

/// The updater (`windolive-updater.exe --apply-update NEW OLD VERSION
/// CURRENT APP NEW_SHA256 OLD_SHA256`). Returns the exit code.
pub fn apply(args: &[String]) -> i32 {
    let d = dir();
    let _ = std::fs::create_dir_all(&d);
    apply_in(&d, args)
}

/// [`apply`] with its files (log, result, skip list, health mark) in `d`.
fn apply_in(d: &Path, args: &[String]) -> i32 {
    let [new_msi, old_msi, version, current, app, new_sha, old_sha] = args else {
        return 2;
    };
    let (new_msi, old_msi, app) = (PathBuf::from(new_msi), PathBuf::from(old_msi), PathBuf::from(app));
    log(d, &format!("update {current} -> {version}"));
    let start = Instant::now();
    while other_app_running() && start.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(250));
    }
    let _ = std::fs::remove_file(d.join("healthy"));
    let result = |text: String| {
        log(d, &text);
        let _ = std::fs::write(d.join("result"), text);
    };
    // The installers move out of the folders the app's update thread
    // downloads into: the new version's thread may check for updates while
    // this one waits for it, and must not replace the copy to go back to.
    let (new_msi, old_msi) = match take_installers(d, &new_msi, &old_msi) {
        Ok(both) => both,
        Err(e) => {
            log(d, &format!("cannot set the installers aside: {e}"));
            (PathBuf::new(), PathBuf::new()) // refused just below
        }
    };
    // Both installers waited in the person's folder since they were checked;
    // what runs as administrator must still be exactly what was signed. The
    // copy to go back to is checked too: without it, no update.
    if !unchanged(d, &new_msi, new_sha) || !unchanged(d, &old_msi, old_sha) {
        let _ = std::fs::remove_dir_all(d.join("new"));
        let _ = std::fs::remove_dir_all(d.join("rollback"));
        let _ = std::fs::remove_dir_all(d.join(APPLYING));
        result(format!(
            "The downloaded update to {version} changed after it was checked, so it was not installed and will be downloaded again. You are still on {current}."
        ));
        let _ = Command::new(&app).spawn();
        return 1;
    }
    let code = msiexec(d, &new_msi, "update");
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
        if std::fs::read_to_string(d.join("healthy")).is_ok_and(|v| v.trim() == version) {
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
        let _ = std::fs::remove_dir_all(d.join(APPLYING));
        return 0;
    }
    if let Some(c) = child.as_mut() {
        let _ = c.kill();
    }
    // With its brain (/T): the brain's files are about to be replaced.
    let _ = Command::new("taskkill.exe")
        .args(["/F", "/T", "/IM", "windolive-app.exe"])
        .status();
    let mut skip = skipped_in(d);
    skip.push(version.clone());
    let _ = std::fs::write(d.join("skip"), skip.join("\n"));
    let back = if unchanged(d, &old_msi, old_sha) {
        msiexec(d, &old_msi, "rollback")
    } else {
        -2 // never install a file that is not the signed one
    };
    result(if back == 0 || back == 3010 {
        format!(
            "Windolive {version} did not start, so it went back to {current} on its own. It will not be offered again."
        )
    } else {
        format!(
            "Windolive {version} did not start and going back to {current} failed (code {back}). Reinstall it from the releases page."
        )
    });
    let _ = std::fs::remove_dir_all(d.join(APPLYING));
    let _ = Command::new(&app).spawn();
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("windolive-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    const SHA_ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    const SHA_EMPTY: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

    #[test]
    fn sha256_of_a_file_matches_known_values() {
        let d = scratch("sha");
        std::fs::write(d.join("empty"), b"").unwrap();
        std::fs::write(d.join("abc"), b"abc").unwrap();
        assert_eq!(file_sha256(&d.join("empty")).unwrap(), SHA_EMPTY);
        assert_eq!(file_sha256(&d.join("abc")).unwrap(), SHA_ABC);
        // Longer than one read (1 MiB), so the hash is fed in pieces:
        // 1,000,000 times "a" is FIPS 180-2's long test vector.
        std::fs::write(d.join("million"), vec![b'a'; 1_000_000]).unwrap();
        std::fs::write(d.join("big"), vec![b'a'; 3 << 20]).unwrap();
        assert_eq!(
            file_sha256(&d.join("million")).unwrap(),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
        assert_eq!(file_sha256(&d.join("big")).unwrap().len(), 64);
        assert!(unchanged(&d, &d.join("abc"), SHA_ABC));
        assert!(!unchanged(&d, &d.join("abc"), SHA_EMPTY));
        assert!(!unchanged(&d, &d.join("missing"), SHA_EMPTY));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The updater refuses before Windows Installer runs when either file is
    /// not the one the signed manifests name, says so, and keeps neither.
    /// (A real install and rollback: packaging/check-update.ps1 on a runner.)
    #[test]
    fn a_swapped_installer_is_never_installed() {
        for swapped in ["new", "old"] {
            let d = scratch(&format!("swap-{swapped}"));
            std::fs::create_dir_all(d.join("new")).unwrap();
            std::fs::create_dir_all(d.join("rollback")).unwrap();
            let new = d.join("new").join("W.msi");
            let old = d.join("rollback").join("W.msi");
            std::fs::write(&new, if swapped == "new" { &b"evil"[..] } else { b"abc" }).unwrap();
            std::fs::write(&old, if swapped == "old" { &b"evil"[..] } else { b"abc" }).unwrap();
            let args: Vec<String> = [
                new.to_string_lossy().into_owned(),
                old.to_string_lossy().into_owned(),
                "1.0.0".into(),
                "0.9.3".into(),
                d.join("no-such-app.exe").to_string_lossy().into_owned(),
                SHA_ABC.into(),
                SHA_ABC.into(),
            ]
            .into();
            assert_eq!(apply_in(&d, &args), 1, "{swapped}");
            let said = std::fs::read_to_string(d.join("result")).unwrap();
            assert!(said.contains("changed after it was checked"), "{said}");
            assert!(said.ends_with("You are still on 0.9.3."), "{said}");
            let log = std::fs::read_to_string(d.join("update.log")).unwrap();
            assert!(!log.contains("msiexec"), "Windows Installer ran: {log}");
            for gone in ["new", "rollback", APPLYING] {
                assert!(!d.join(gone).exists(), "{gone} kept");
            }
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    #[test]
    fn the_installers_are_set_aside_before_anything_runs() {
        let d = scratch("aside");
        std::fs::create_dir_all(d.join("new")).unwrap();
        std::fs::create_dir_all(d.join("rollback")).unwrap();
        std::fs::write(d.join("new").join("W.msi"), b"abc").unwrap();
        std::fs::write(d.join("rollback").join("W.msi"), b"").unwrap();
        let (new, old) = take_installers(&d, &d.join("new").join("W.msi"), &d.join("rollback").join("W.msi")).unwrap();
        // The app's update thread downloading again cannot touch them.
        std::fs::write(d.join("rollback").join("W.msi"), b"another version").unwrap();
        assert!(unchanged(&d, &new, SHA_ABC));
        assert!(unchanged(&d, &old, SHA_EMPTY));
        // A copy that is gone: no update at all, Windows Installer never runs.
        let d2 = scratch("aside-missing");
        std::fs::create_dir_all(d2.join("new")).unwrap();
        std::fs::write(d2.join("new").join("W.msi"), b"abc").unwrap();
        let args: Vec<String> = [
            d2.join("new").join("W.msi").to_string_lossy().into_owned(),
            d2.join("rollback").join("W.msi").to_string_lossy().into_owned(),
            "1.0.0".into(),
            "0.9.3".into(),
            d2.join("no-such-app.exe").to_string_lossy().into_owned(),
            SHA_ABC.into(),
            SHA_EMPTY.into(),
        ]
        .into();
        assert_eq!(apply_in(&d2, &args), 1);
        assert!(
            !std::fs::read_to_string(d2.join("update.log"))
                .unwrap()
                .contains("msiexec")
        );
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&d2);
    }

    #[test]
    fn wrong_arguments_do_nothing() {
        let d = scratch("args");
        assert_eq!(apply_in(&d, &["a".into(), "b".into()]), 2);
        assert!(!d.join("result").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn answers_from_the_brain() {
        assert_eq!(
            check_answer(&json!({"status": "available", "version": "1.0.0"})),
            Ok(Some("1.0.0".into()))
        );
        for s in ["up_to_date", "no_key", "no_build"] {
            assert_eq!(check_answer(&json!({"status": s})), Ok(None), "{s}");
        }
        assert_eq!(
            check_answer(&json!({"status": "error", "error": "GitHub is limiting requests right now."})),
            Err("GitHub is limiting requests right now.".into())
        );
        assert!(check_answer(&json!({"status": "available"})).is_err());
        assert!(check_answer(&json!({})).is_err());

        let sha = "a".repeat(64);
        let (p, s) =
            downloaded(&json!({"status": "downloaded", "path": "C:\\u\\new\\W.msi", "asset": {"sha256": sha}}))
                .unwrap();
        assert_eq!((p, s.as_str()), (PathBuf::from("C:\\u\\new\\W.msi"), sha.as_str()));
        let (_, s) = downloaded(&json!({"status": "downloaded", "path": "C:\\old.msi", "sha256": sha})).unwrap();
        assert_eq!(s, sha);
        assert!(downloaded(&json!({"status": "downloaded", "path": "C:\\x.msi"})).is_err());
        assert!(downloaded(&json!({"status": "downloaded", "path": "C:\\x.msi", "sha256": "ABC"})).is_err());
        assert_eq!(
            downloaded(&json!({"status": "error", "error": "not found"})),
            Err("not found".into())
        );
    }
}
