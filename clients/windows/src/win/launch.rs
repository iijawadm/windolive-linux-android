//! `open "..."` on Windows: lists installed apps and open windows, lets
//! `crate::launch::resolve` pick, then starts or switches to it with
//! ShellExecute / SetForegroundWindow. Never runs a path or command line
//! that came from the request.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_ANY, RRF_RT_REG_SZ, RegGetValueW,
};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music,
    FOLDERID_Pictures, FOLDERID_Videos, IEnumShellItems, IShellItem, KF_FLAG_DEFAULT, SHGetKnownFolderItem,
    SHGetKnownFolderPath, SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, w};

use super::{probe, shell, window};
use crate::launch::{self, Browser, KnownFolder, Launch, WindowAction};

const MAX_SHORTCUTS: usize = 3000;
const MAX_DEPTH: usize = 6;

/// Where shortcut files are: the Start menu, then what the person pinned to
/// the taskbar (a pinned app may have no Start menu entry).
fn shortcut_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for (var, tail) in [
        ("ProgramData", r"Microsoft\Windows\Start Menu\Programs"),
        ("APPDATA", r"Microsoft\Windows\Start Menu\Programs"),
        (
            "APPDATA",
            r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar",
        ),
    ] {
        if let Some(base) = std::env::var_os(var) {
            dirs.push(Path::new(&base).join(tail));
        }
    }
    dirs
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<(String, HSTRING)>) {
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
            if launch::is_app_name(&name) {
                out.push((name, HSTRING::from(path.as_os_str())));
            }
        }
        if out.len() >= MAX_SHORTCUTS {
            return;
        }
    }
}

/// Every installed app as Windows itself lists it (`shell:AppsFolder`): the
/// only place Microsoft Store apps, like Claude or WhatsApp, are found by
/// name. (name, what to start.)
fn store_and_desktop_apps() -> windows::core::Result<Vec<(String, HSTRING)>> {
    let mut out = Vec::new();
    // SAFETY: a COM apartment for this thread, then shell calls on
    // interfaces that live to the end of the block; each returned string is
    // copied and freed once.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let name = |item: &IShellItem, form: SIGDN| -> windows::core::Result<String> {
            let p = item.GetDisplayName(form)?;
            let s = String::from_utf16_lossy(p.as_wide());
            CoTaskMemFree(Some(p.0 as _));
            Ok(s)
        };
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        while out.len() < MAX_SHORTCUTS {
            let mut one = [None];
            let mut got = 0u32;
            items.Next(&mut one, Some(&mut got))?;
            let Some(item) = one[0].take().filter(|_| got == 1) else {
                break;
            };
            let (Ok(shown), Ok(id)) = (
                name(&item, SIGDN_NORMALDISPLAY),
                name(&item, SIGDN_PARENTRELATIVEPARSING),
            ) else {
                continue;
            };
            if launch::is_app_name(&shown) && !launch::risky(&shown) && launch::is_app_id(&id) {
                out.push((shown, HSTRING::from(format!(r"shell:AppsFolder\{id}"))));
            }
        }
    }
    Ok(out)
}

/// Listing takes a moment, so it is kept for a while; a name that is not
/// found is looked up in a fresh list, so a new app opens at once.
const APPS_FRESH: Duration = Duration::from_secs(300);
const APPS_WAIT: Duration = Duration::from_secs(2);
type AppList = Vec<(String, HSTRING)>;
static APPS: Mutex<Option<(Instant, AppList)>> = Mutex::new(None);

/// (the installed apps, whether they were read just now).
pub fn apps(fresh: bool) -> (AppList, bool) {
    let kept = || APPS.lock().unwrap_or_else(|p| p.into_inner());
    if !fresh && let Some((at, list)) = kept().clone() {
        if at.elapsed() >= APPS_FRESH {
            // Used as it is, and read again for the next request.
            std::thread::spawn(|| apps(true));
        }
        return (list, false);
    }
    let mut list = Vec::new();
    for dir in shortcut_dirs() {
        walk(&dir, 0, &mut list);
    }
    // The shell can hang on a broken extension: never wait for it for long.
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(store_and_desktop_apps().unwrap_or_default());
    });
    match rx.recv_timeout(APPS_WAIT) {
        Ok(more) => {
            list.extend(more);
            *kept() = Some((Instant::now(), list.clone()));
        }
        // Not kept: the next request tries again.
        Err(_) => *kept() = None,
    }
    (list, true)
}

/// List the installed apps ahead of the first request, off the session's
/// thread: opening one is then a lookup in memory.
pub fn warm() {
    std::thread::spawn(|| apps(false));
}

/// A name nothing has: the brain also gets the taskbar's own names.
fn with_taskbar(error: String) -> String {
    if !error.starts_with("open_not_found") {
        return error;
    }
    let names: Vec<String> = shell::taskbar().into_iter().take(20).collect();
    if names.is_empty() {
        return error;
    }
    format!("{error}; on the taskbar: {}", names.join(" | "))
}

fn shell_open_now(target: &HSTRING, args: &HSTRING) -> Result<(), String> {
    // SAFETY: a COM apartment for this thread (the shell needs one), then a
    // plain ShellExecute of a link, folder, shortcut or listed app; strings
    // live for the call.
    let r = unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        ShellExecuteW(None, w!("open"), target, args, PCWSTR::null(), SW_SHOWNORMAL)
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
const OPEN_WAIT: Duration = Duration::from_millis(1500);
/// How long to look for the window of what was opened, from the start.
const SEEN_WAIT: Duration = Duration::from_millis(2500);

/// Open it and see it open: `via` once its window is there and in front,
/// "open-starting" when Windows took the request but no window came yet.
fn shell_open(target: &HSTRING, args: &str, via: &'static str) -> Result<&'static str, String> {
    let before: Vec<isize> = window::list().iter().map(|(h, _)| *h).collect();
    let front = window::front();
    let since = Instant::now();
    let (target, args) = (target.clone(), HSTRING::from(args));
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(shell_open_now(&target, &args));
    });
    rx.recv_timeout(OPEN_WAIT).unwrap_or(Ok(()))?;
    while since.elapsed() < SEEN_WAIT {
        let now = window::front();
        if now != front && window::list().iter().any(|(h, _)| *h == now) {
            return Ok(via);
        }
        // Opened behind the others: Windows keeps the front for the app
        // that had it.
        if let Some((h, _)) = window::list().iter().find(|(h, w)| !before.contains(h) && !w.minimized) {
            std::thread::sleep(Duration::from_millis(150));
            if window::front() != *h {
                let _ = window::switch_to(probe::hwnd(*h));
            }
            return Ok(via);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok("open-starting")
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
        CoTaskMemFree(Some(p.0 as _));
        Ok(s)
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

/// A text value of the registry ("" is the key's default value).
fn reg_text(root: HKEY, key: &str, value: &str) -> Option<String> {
    let (key, value) = (HSTRING::from(key), HSTRING::from(value));
    let mut buf = [0u16; 1024];
    let mut size = size_of_val(&buf) as u32;
    // SAFETY: `size` is the buffer's size in bytes; the strings live for the call.
    let r = unsafe {
        RegGetValueW(
            root,
            PCWSTR(key.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as _),
            Some(&mut size),
        )
    };
    if r != ERROR_SUCCESS {
        return None;
    }
    let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end])).filter(|s| !s.is_empty())
}

/// What Windows opens web links with.
fn default_browser_id() -> Option<String> {
    reg_text(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice",
        "ProgId",
    )
}

/// A browser's program file, from where Windows registers it.
fn browser_exe(b: &Browser) -> Option<String> {
    let key = format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{}", b.exe);
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .into_iter()
        .filter_map(|root| reg_text(root, &key, ""))
        .map(|p| p.trim_matches('"').to_string())
        .find(|p| {
            let p = Path::new(p);
            p.is_file() && p.file_name().is_some_and(|f| f.eq_ignore_ascii_case(b.exe))
        })
}

fn local_state(b: &Browser) -> Option<String> {
    let file = Path::new(&std::env::var_os("LOCALAPPDATA")?)
        .join(b.data)
        .join("Local State");
    (std::fs::metadata(&file).ok()?.len() < 32 * 1024 * 1024)
        .then(|| std::fs::read_to_string(&file).ok())
        .flatten()
}

/// The browser in one of its profiles; None when there is no profile to
/// choose, so it opens like any app.
fn open_profile(b: &'static Browser, asked: Option<&str>) -> Result<Option<&'static str>, String> {
    let all = local_state(b).map(|s| launch::profiles(&s)).unwrap_or_default();
    let open_now = window::list().iter().any(|(_, w)| w.exe.eq_ignore_ascii_case(b.exe));
    let Some(dir) = launch::pick_profile(b, &all, asked, open_now)? else {
        return Ok(None);
    };
    let Some(exe) = browser_exe(b) else { return Ok(None) };
    // `dir` is one of the browser's own folders, letters and digits only.
    shell_open(
        &HSTRING::from(exe),
        &format!("--profile-directory=\"{dir}\""),
        "open-app",
    )
    .map(Some)
}

/// The default browser when it is none of `launch::BROWSERS`: its own
/// program file as Windows registers it, or a blank search page.
fn open_other_browser(id: Option<String>) -> Result<&'static str, String> {
    let exe = id
        .filter(|id| {
            id.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        })
        .and_then(|id| reg_text(HKEY_CLASSES_ROOT, &format!(r"{id}\shell\open\command"), ""))
        .and_then(|c| launch::program_of(&c))
        .filter(|p| Path::new(p).is_file());
    let Some(exe) = exe else {
        return shell_open(&HSTRING::from("https://www.google.com"), "", "open-link");
    };
    let file = Path::new(&exe).file_name().map(|f| f.to_string_lossy().to_string());
    if let Some((h, _)) = window::list().iter().find(|(_, w)| Some(&w.exe) == file.as_ref()) {
        return window::switch_to(probe::hwnd(*h)).map(|()| "open-switch");
    }
    shell_open(&HSTRING::from(exe), "", "open-app")
}

/// Start or switch to `target` (see `crate::launch`). Returns `observed.via`.
pub fn open(target: &str) -> Result<&'static str, String> {
    if let Some((at, words)) = launch::file_search(target) {
        let path = match at {
            Some(f) => known_folder(f)?.to_string(),
            None => std::env::var("USERPROFILE").map_err(|_| "open: no user folder".to_string())?,
        };
        let link = launch::search_link(&path, words);
        return shell_open(&HSTRING::from(link), "", "open-folder");
    }
    let (name, profile) = launch::split_profile(target);
    let mut target = target;
    let browser = if launch::is_any_browser(name) {
        let id = default_browser_id();
        match id.as_deref().and_then(launch::browser_by_prog_id) {
            Some(b) => Some(b),
            None => return open_other_browser(id),
        }
    } else {
        launch::browser_named(name)
    };
    if let Some(b) = browser {
        if let Some(via) = open_profile(b, profile)? {
            return Ok(via);
        }
        target = b.name;
    } else if profile == Some("?") {
        target = name;
    }
    let windows = window::list();
    // A folder that is open already is shown, not opened a second time.
    if let Some(i) = launch::open_folder_window(target, &windows.iter().map(|(_, w)| w.clone()).collect::<Vec<_>>()) {
        return window::act(probe::hwnd(windows[i].0), WindowAction::Front).map(|_| "open-switch");
    }
    let named: Vec<(String, String)> = windows.iter().map(|(_, w)| (w.exe.clone(), w.title.clone())).collect();
    let (mut installed, just_read) = apps(false);
    let pick = |installed: &AppList| {
        let names: Vec<String> = installed.iter().map(|(n, _)| n.clone()).collect();
        launch::resolve_with(target, &named, &names, &scheme_registered)
    };
    let mut found = pick(&installed);
    if !just_read && matches!(&found, Err(e) if e.starts_with("open_not_found")) {
        installed = apps(true).0;
        found = pick(&installed);
    }
    match found.map_err(with_taskbar)? {
        Launch::Link(url) => shell_open(&HSTRING::from(url), "", "open-link"),
        Launch::Folder(f) => shell_open(&known_folder(f)?, "", "open-folder"),
        Launch::Shortcut(i) => shell_open(&installed[i].1, "", "open-app"),
        Launch::System(exe) => shell_open(&HSTRING::from(exe), "", "open-app"),
        Launch::Switch(i) => window::switch_to(probe::hwnd(windows[i].0)).map(|()| "open-switch"),
    }
}
