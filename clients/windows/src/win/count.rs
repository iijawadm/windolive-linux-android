//! The anonymous version count, on Windows: after the person said yes, the
//! bundled brain runs `windolive count send --version X` once the app is up
//! and then every 6 hours; the brain downloads at most one tiny GitHub file a
//! day (src/windolive/count.py says exactly which). A no or "off" runs
//! `windolive count forget`, which deletes the little it keeps on this PC.

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const NO_WINDOW: u32 = 0x0800_0000;
const EVERY: Duration = Duration::from_secs(6 * 3600);

/// The person's current answer: read by the count thread before each send,
/// so turning it off in Settings stops the next send.
static ON: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);

fn brain(python: &Path, args: &[&str]) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    let out = Command::new(python)
        .args(["-I", "-B", "-m", "windolive.cli", "count"])
        .args(args)
        .arg("--json")
        .stdin(Stdio::null())
        .creation_flags(NO_WINDOW)
        .output()
        .map_err(|e| format!("count: {e}"))?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).map_err(|_| "count: no answer".to_string())?;
    match v["status"].as_str() {
        Some("error") => Err(format!("count: {}", v["error"].as_str().unwrap_or("failed"))),
        Some(s) => Ok(s.to_string()),
        None => Err("count: no answer".into()),
    }
}

/// Apply the person's answer: on starts the count thread (once), off
/// deletes its file. `log` gets one line per send.
pub fn set(on: bool, version: &'static str, log: fn(&str)) {
    ON.store(on, Ordering::SeqCst);
    let exe = std::env::current_exe().unwrap_or_default();
    let Some(python) = crate::brain::bundled_python(&exe) else {
        return;
    };
    if !on {
        // Off the caller's thread: Settings' Save must not wait on Python.
        let _ = std::thread::Builder::new()
            .name("windolive-count-forget".into())
            .spawn(move || match brain(&python, &["forget"]) {
                Ok(_) => log("count: off, its file is deleted"),
                Err(e) => log(&e),
            });
        return;
    }
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("windolive-count".into())
        .spawn(move || {
            loop {
                if ON.load(Ordering::SeqCst) {
                    match brain(&python, &["send", "--version", version]) {
                        Ok(status) => log(&format!("count: {status} ({version})")),
                        Err(e) => log(&e),
                    }
                    // Turned off while that send ran: it may have written its file again.
                    if !ON.load(Ordering::SeqCst) {
                        let _ = brain(&python, &["forget"]);
                    }
                }
                std::thread::sleep(EVERY);
            }
        });
}
