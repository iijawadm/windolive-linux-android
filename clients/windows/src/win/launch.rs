//! `open "..."` on Windows: lists Start menu shortcuts and running windows,
//! lets `crate::launch::resolve` pick, then starts or switches to it with
//! ShellExecute / SetForegroundWindow. Never runs a path or command line.

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{ERROR_SUCCESS, HWND};
use windows::Win32::System::Registry::{HKEY_CLASSES_ROOT, RRF_RT_ANY, RegGetValueW};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_MENU,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Videos,
    KF_FLAG_DEFAULT, SHGetKnownFolderPath, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{IsIconic, SW_RESTORE, SW_SHOWNORMAL, SetForegroundWindow, ShowWindow};
use windows::core::{HSTRING, PCWSTR, w};

use super::probe;
use crate::keys::EXTRA_INFO;
use crate::launch::{self, KnownFolder, Launch};

const MAX_SHORTCUTS: usize = 3000;
const MAX_DEPTH: usize = 6;

fn start_menu_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for (var, tail) in [
        ("ProgramData", r"Microsoft\Windows\Start Menu\Programs"),
        ("APPDATA", r"Microsoft\Windows\Start Menu\Programs"),
    ] {
        if let Some(base) = std::env::var_os(var) {
            dirs.push(Path::new(&base).join(tail));
        }
    }
    dirs
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<(String, PathBuf)>) {
    if depth > MAX_DEPTH || out.len() >= MAX_SHORTCUTS {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let path = e.path();
        let Ok(kind) = e.file_type() else { continue };
        if kind.is_dir() {
            walk(&path, depth + 1, out);
        } else if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
            let name = path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            if !name.to_lowercase().contains("uninstall") {
                out.push((name, path));
            }
        }
        if out.len() >= MAX_SHORTCUTS {
            return;
        }
    }
}

/// Visible top-level windows of other apps: (hwnd, exe file name, title).
fn running() -> Vec<(isize, String, String)> {
    let me = std::process::id();
    probe::windows()
        .into_iter()
        .filter(|(_, w)| w.on_screen && w.owner.pid != me)
        .filter_map(|(h, w)| {
            let exe = probe::image_path(w.owner.pid)?;
            let exe = Path::new(&exe).file_name()?.to_string_lossy().to_string();
            Some((h, exe, probe::title(h)))
        })
        .filter(|(_, _, title)| !title.is_empty())
        .collect()
}

fn shell_open_now(target: &HSTRING) -> Result<(), String> {
    // SAFETY: a COM apartment for this thread (the shell needs one), then a
    // plain ShellExecute of a link, folder or shortcut; strings live for the call.
    let r = unsafe {
        let _ =
            windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        ShellExecuteW(None, w!("open"), target, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL)
    };
    if r.0 as isize > 32 {
        Ok(())
    } else {
        Err(format!("open: Windows could not open it (code {})", r.0 as isize))
    }
}

/// ShellExecute can take many seconds (a browser starting, a link handed to
/// a running browser): it runs on a thread of its own, and after
/// `OPEN_WAIT` the step reports success while the app keeps starting, so
/// the session is never blocked (a blocked session missed the brain's
/// keepalive and the Live conversation dropped).
const OPEN_WAIT: std::time::Duration = std::time::Duration::from_millis(1500);

fn shell_open(target: &HSTRING) -> Result<(), String> {
    let target = target.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(shell_open_now(&target));
    });
    rx.recv_timeout(OPEN_WAIT).unwrap_or(Ok(()))
}

fn known_folder(f: KnownFolder) -> Result<HSTRING, String> {
    let id = match f {
        KnownFolder::Downloads => &FOLDERID_Downloads,
        KnownFolder::Documents => &FOLDERID_Documents,
        KnownFolder::Desktop => &FOLDERID_Desktop,
        KnownFolder::Pictures => &FOLDERID_Pictures,
        KnownFolder::Music => &FOLDERID_Music,
        KnownFolder::Videos => &FOLDERID_Videos,
    };
    // SAFETY: the returned string is copied, then freed by the PWSTR's owner below.
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).map_err(|e| format!("open: folder: {e}"))?;
        let s = p.to_hstring();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
        Ok(s)
    }
}

/// Bring `h` to the front. Windows lets only the foreground app do that, so
/// a tagged Alt tap (ignored by Windolive's own takeover check) unlocks it.
fn switch_to(h: HWND) -> Result<(), String> {
    // SAFETY: plain window calls on a window listed a moment ago.
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        if SetForegroundWindow(h).as_bool() {
            return Ok(());
        }
        let key = |flags: KEYBD_EVENT_FLAGS| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_MENU,
                    wScan: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: EXTRA_INFO,
                },
            },
        };
        SendInput(
            &[key(KEYBD_EVENT_FLAGS(0)), key(KEYEVENTF_KEYUP)],
            size_of::<INPUT>() as i32,
        );
        if SetForegroundWindow(h).as_bool() {
            Ok(())
        } else {
            Err("open: Windows did not bring the window to the front".into())
        }
    }
}

/// Has Windows an app for links of this scheme ("whatsapp", "spotify")? An
/// app registers one under HKEY_CLASSES_ROOT\<scheme> with a "URL Protocol"
/// value; without it ShellExecute would only ask which app to look for.
fn scheme_registered(scheme: &str) -> bool {
    if scheme.is_empty()
        || !scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
    {
        return false;
    }
    let key = HSTRING::from(scheme);
    // SAFETY: a read of one value's presence; no buffer is passed.
    let r = unsafe {
        RegGetValueW(
            HKEY_CLASSES_ROOT,
            PCWSTR(key.as_ptr()),
            w!("URL Protocol"),
            RRF_RT_ANY,
            None,
            None,
            None,
        )
    };
    r == ERROR_SUCCESS
}

/// Start or switch to `target` (see `crate::launch`). Returns `observed.via`.
pub fn open(target: &str) -> Result<&'static str, String> {
    let windows = running();
    let named: Vec<(String, String)> = windows.iter().map(|(_, e, t)| (e.clone(), t.clone())).collect();
    let mut shortcuts = Vec::new();
    for dir in start_menu_dirs() {
        walk(&dir, 0, &mut shortcuts);
    }
    let names: Vec<String> = shortcuts.iter().map(|(n, _)| n.clone()).collect();
    match launch::resolve_with(target, &named, &names, &scheme_registered)? {
        Launch::Link(url) => shell_open(&HSTRING::from(url)).map(|()| "open-link"),
        Launch::Folder(f) => shell_open(&known_folder(f)?).map(|()| "open-folder"),
        Launch::Shortcut(i) => shell_open(&HSTRING::from(shortcuts[i].1.as_os_str())).map(|()| "open-app"),
        Launch::System(exe) => shell_open(&HSTRING::from(exe)).map(|()| "open-app"),
        Launch::Switch(i) => switch_to(probe::hwnd(windows[i].0)).map(|()| "open-switch"),
    }
}
