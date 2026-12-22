//! Recording the screen with Windows' own Game Bar. Its shortcut
//! (Win+Alt+R) is a switch: pressed a second time "to be sure", it stops the
//! recording that had just begun. So the state is looked at before each press:
//! while Game Bar records, it holds the video it writes open.

use std::os::windows::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{FOLDERID_AppCaptures, KF_FLAG_DEFAULT, SHGetKnownFolderPath};

/// Started by us and not stopped by us: the video may be one we cannot see.
static STARTED: AtomicBool = AtomicBool::new(false);
const GAME_BAR: [&str; 3] = ["cmd", "option", "r"];
const SHOWS: Duration = Duration::from_secs(5);
const PICKS: Duration = Duration::from_secs(4);
const ENDS: Duration = Duration::from_secs(6);

fn captures() -> Option<PathBuf> {
    // SAFETY: the returned string is copied, then freed once.
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_AppCaptures, KF_FLAG_DEFAULT, None).ok()?;
        let path = PathBuf::from(p.to_hstring().to_os_string());
        CoTaskMemFree(Some(p.0 as _));
        Some(path)
    }
}

/// Is a video in `dir` being written now: changed lately, and held open?
pub fn writing_in(dir: &std::path::Path) -> bool {
    let Ok(files) = std::fs::read_dir(dir) else {
        return false;
    };
    let lately = |t: SystemTime| t.elapsed().is_ok_and(|d| d < Duration::from_secs(4 * 3600)) || t.elapsed().is_err();
    files.flatten().any(|f| {
        let path = f.path();
        path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp4"))
            && f.metadata().and_then(|m| m.modified()).is_ok_and(lately)
            // 32: another program has it open.
            && std::fs::OpenOptions::new().read(true).share_mode(0).open(&path)
                .is_err_and(|e| e.raw_os_error() == Some(32))
    })
}

fn recording() -> bool {
    captures().is_some_and(|dir| writing_in(&dir))
}

/// Windows' own Snipping Tool is up: it records a part of the screen.
fn snipping() -> bool {
    super::window::list().iter().any(|(_, w)| {
        let exe = w.exe.to_ascii_lowercase();
        !w.minimized && (exe.starts_with("snippingtool") || exe.starts_with("screenclippinghost"))
    })
}

/// Start or stop; `press` presses a shortcut once.
pub fn switch(
    on: bool,
    mut press: impl FnMut(&[&str]) -> Result<&'static str, String>,
) -> Result<&'static str, String> {
    let now = recording();
    if on {
        if now {
            STARTED.store(true, Ordering::Relaxed);
            return Ok("record-already");
        }
        if super::shell::files_in_front() {
            // Game Bar records an app, never the desktop or a folder. The
            // Snipping Tool does, once the user has marked the part they want.
            press(&["cmd", "shift", "r"])?;
            return Err(if super::window::seen(snipping, PICKS) {
                "recording_pick: the user marks the part of the screen to record, then presses Start".into()
            } else {
                "recording_unseen: Windows records an app, and none is in front".into()
            });
        }
        press(&GAME_BAR)?;
        STARTED.store(true, Ordering::Relaxed);
        if super::window::seen(recording, SHOWS) {
            return Ok("record-start");
        }
        return Err("recording_unseen: the shortcut was pressed once, and no recording was seen to begin".into());
    }
    if !now && !STARTED.load(Ordering::Relaxed) {
        return Err("recording_none: nothing is being recorded".into());
    }
    press(&GAME_BAR)?;
    STARTED.store(false, Ordering::Relaxed);
    if super::window::seen(|| !recording(), ENDS) {
        Ok("record-stop")
    } else {
        Err("recording_unseen: the shortcut was pressed once, and the recording was not seen to end".into())
    }
}
