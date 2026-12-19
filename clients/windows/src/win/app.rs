//! The Windows app: an icon next to the clock, hold Ctrl+Space and speak (or
//! click the icon and type), a small bar at the top of the screen says what
//! Windolive heard and does. Every decision lives in [`crate::app`]; this
//! module only draws, listens and asks.
//!
//! Threads: the UI thread owns the windows, the tray icon, the hotkey and the
//! microphone. One worker thread owns the bundled brain and runs one task at a
//! time with the real backends (`run_on_desktop`), posting what happens to
//! the UI thread.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windolive_client_core::consent::{self, Gate};
use windows::Win32::Foundation::{
    COLORREF, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, COLOR_BTNFACE, CreateFontW, CreateRoundRectRgn,
    CreateSolidBrush, DEFAULT_CHARSET, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteObject,
    DrawTextW, Ellipse, EndPaint, FillRect, HBRUSH, HFONT, HGDIOBJ, InvalidateRect, OUT_DEFAULT_PRECIS, PAINTSTRUCT,
    SelectObject, SetBkMode, SetTextColor, SetWindowRgn, TRANSPARENT,
};
use windows::Win32::Media::Audio::{
    CALLBACK_NULL, HWAVEIN, WAVE_FORMAT_PCM, WAVE_MAPPER, WAVEFORMATEX, WAVEHDR, WHDR_DONE, waveInAddBuffer,
    waveInClose, waveInOpen, waveInPrepareHeader, waveInReset, waveInStart, waveInStop, waveInUnprepareHeader,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, SetFocus, UnregisterHotKey, VK_CONTROL,
    VK_MENU, VK_SPACE,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE, NOTIFY_ICON_MESSAGE, NOTIFYICONDATAW,
    Shell_NotifyIconW, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, PSTR, w};

use crate::app::{self, Request, Settings};

const WM_TRAY: u32 = WM_APP + 1;
const WM_OVERLAY: u32 = WM_APP + 2;
const WM_DONE: u32 = WM_APP + 3;

const HOTKEY_ID: i32 = 1;
const TIMER_TALK: usize = 1;
const TIMER_HIDE: usize = 2;

const ID_TYPE: usize = 10;
const ID_DRIVE: usize = 11;
const ID_KEYS: usize = 12;
const ID_LOG: usize = 13;
const ID_QUIT: usize = 14;
const ID_EDIT: i32 = 100;

const TITLE: PCWSTR = w!("Windolive");

/// How the bar's dot is colored.
#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Listening,
    Working,
    Done,
    Problem,
}

/// What the bar shows; written by both threads.
static BAR: Mutex<(String, Tone)> = Mutex::new((String::new(), Tone::Working));
/// A task runs (the worker owns it).
static BUSY: AtomicBool = AtomicBool::new(false);
/// The UI thread's main window, for the worker's posts.
static MAIN: OnceLock<isize> = OnceLock::new();
static LOG: OnceLock<Mutex<Option<std::fs::File>>> = OnceLock::new();
/// WINDOLIVE_APP_TRACE=1: log every window message (the install check sets it).
static TRACE: AtomicBool = AtomicBool::new(false);

enum Job {
    /// Start the brain early, so the first request does not wait for it.
    Warm,
    Run(Request, bool),
}

struct Ui {
    main: HWND,
    bar: HWND,
    ask: HWND,
    edit: HWND,
    jobs: Sender<Job>,
    recorder: Option<Recorder>,
    hotkey: &'static str,
    taskbar_created: u32,
    icon: HICON,
    font: HFONT,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

fn home() -> Option<PathBuf> {
    consent::default_path().and_then(|p| p.parent()?.parent().map(PathBuf::from))
}

fn settings_path() -> Option<PathBuf> {
    home().map(|h| app::settings_path(&h))
}

fn log_path() -> PathBuf {
    let base = env("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("Windolive").join("app.log")
}

fn log(line: &str) {
    let file = LOG.get_or_init(|| {
        let path = log_path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        Mutex::new(std::fs::File::create(path).ok())
    });
    if let Ok(mut f) = file.lock()
        && let Some(f) = f.as_mut()
    {
        let _ = writeln!(f, "{line}");
    }
}

fn message(text: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    log(&format!("dialog: {}", text.lines().next().unwrap_or_default()));
    let text = wide(text);
    // SAFETY: both strings outlive the call.
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(text.as_ptr()),
            TITLE,
            style | MB_TOPMOST | MB_SETFOREGROUND,
        )
    }
}

fn yes(text: &str, style: MESSAGEBOX_STYLE) -> bool {
    message(text, MB_YESNO | style) == IDYES
}

/// Show `text` on the bar (from any thread).
fn show(text: &str, tone: Tone) {
    log(&format!("bar: {text}"));
    if let Ok(mut bar) = BAR.lock() {
        *bar = (text.to_string(), tone);
    }
    if let Some(&main) = MAIN.get() {
        // SAFETY: posting to our own window; a closed window only drops it.
        unsafe {
            let _ = PostMessageW(Some(HWND(main as _)), WM_OVERLAY, WPARAM(0), LPARAM(0));
        }
    }
}

/// The app. Returns the process exit code.
pub fn run() -> i32 {
    // SAFETY: process-wide setting, before any window.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    // One Windolive at a time: a second one would start a second brain.
    // SAFETY: a named mutex; the handle lives until the process exits.
    let _single: HANDLE = match unsafe { CreateMutexW(None, true, w!("Local\\WindoliveApp")) } {
        Ok(h) if unsafe { GetLastError() } != ERROR_ALREADY_EXISTS => h,
        _ => {
            message(
                "Windolive is already running. Look for its icon next to the clock (you may need to click the ^ arrow).",
                MB_ICONINFORMATION,
            );
            return 0;
        }
    };
    log(&format!("Windolive app {}", env!("CARGO_PKG_VERSION")));
    TRACE.store(env("WINDOLIVE_APP_TRACE").as_deref() == Some("1"), Ordering::Relaxed);
    // No console: a panic's message goes to the log instead.
    std::panic::set_hook(Box::new(|info| log(&format!("panic: {info}"))));
    match start() {
        Ok(()) => {}
        Err(e) => {
            log(&format!("cannot start: {e}"));
            message(&format!("Windolive cannot start: {e}"), MB_ICONERROR);
            return 1;
        }
    }
    let mut msg = MSG::default();
    // SAFETY: the standard message loop of this thread's windows.
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let ask = UI.with(|ui| ui.borrow().as_ref().map(|u| u.ask));
            if let Some(ask) = ask
                && IsDialogMessageW(ask, &msg).as_bool()
            {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    0
}

fn start() -> Result<(), String> {
    // SAFETY: window classes and windows of this thread; every pointer
    // passed lives for the call.
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None).map_err(|e| e.to_string())?.into();
        let icon = load_icon(32);
        let small = load_icon(16);
        let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        let procs: [(PCWSTR, WNDPROC, HBRUSH); 3] = [
            (
                w!("WindoliveMain"),
                Some(main_proc as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT),
                HBRUSH::default(),
            ),
            (
                w!("WindoliveBar"),
                Some(bar_proc as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT),
                HBRUSH::default(),
            ),
            (
                w!("WindoliveAsk"),
                Some(ask_proc as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT),
                HBRUSH((COLOR_BTNFACE.0 + 1) as isize as _),
            ),
        ];
        for (name, proc_, bg) in procs {
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: proc_,
                hInstance: instance,
                hIcon: icon,
                hIconSm: small,
                hCursor: cursor,
                hbrBackground: bg,
                lpszClassName: name,
                ..Default::default()
            };
            if RegisterClassExW(&class) == 0 {
                return Err("cannot register the window class".into());
            }
        }
        let main = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("WindoliveMain"),
            TITLE,
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )
        .map_err(|e| format!("main window: {e}"))?;
        let _ = MAIN.set(main.0 as isize);
        let bar = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
            w!("WindoliveBar"),
            TITLE,
            WS_POPUP,
            0,
            0,
            10,
            10,
            None,
            None,
            Some(instance),
            None,
        )
        .map_err(|e| format!("bar window: {e}"))?;
        let _ = SetLayeredWindowAttributes(bar, COLORREF(0), 238, LWA_ALPHA);
        // The bar is never in a screenshot the brain gets (Windows 10 2004+).
        let _ = SetWindowDisplayAffinity(bar, WDA_EXCLUDEFROMCAPTURE);
        let (ask, edit, go) = ask_window(instance)?;
        let font = CreateFontW(
            -scaled(main, 17),
            0,
            0,
            0,
            500,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            w!("Segoe UI"),
        );
        for control in [edit, go] {
            SendMessageW(control, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        }
        // Ctrl+Space; Ctrl+Alt+Space when another program holds it.
        let hotkey = if RegisterHotKey(Some(main), HOTKEY_ID, MOD_CONTROL | MOD_NOREPEAT, VK_SPACE.0 as u32).is_ok() {
            app::HOTKEY
        } else if RegisterHotKey(
            Some(main),
            HOTKEY_ID,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            VK_SPACE.0 as u32,
        )
        .is_ok()
        {
            app::HOTKEY_FALLBACK
        } else {
            log("no hotkey: Ctrl+Space and Ctrl+Alt+Space are both taken");
            ""
        };
        let (jobs, rx) = channel();
        std::thread::Builder::new()
            .name("windolive-worker".into())
            .spawn(move || worker(rx))
            .map_err(|e| format!("worker: {e}"))?;
        let _ = jobs.send(Job::Warm);
        let taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
        UI.with(|ui| {
            *ui.borrow_mut() = Some(Ui {
                main,
                bar,
                ask,
                edit,
                jobs,
                recorder: None,
                hotkey,
                taskbar_created,
                icon: small,
                font,
            })
        });
        tray(NIM_ADD, true);
        log(&format!("ready: hotkey {hotkey:?}"));
    }
    if !app::model_ready(&env) {
        message(app::NO_KEY, MB_ICONINFORMATION);
    }
    Ok(())
}

/// The app icon at `size` pixels, from the icon file built into the app.
fn load_icon(size: i32) -> HICON {
    let Some(image) = app::ico_image(app::ICON, size as u32) else {
        return HICON::default();
    };
    // SAFETY: reads `image` for the call only.
    unsafe { CreateIconFromResourceEx(image, true, 0x0003_0000, size, size, LR_DEFAULTCOLOR).unwrap_or_default() }
}

fn scaled(hwnd: HWND, px: i32) -> i32 {
    // SAFETY: a window of this thread.
    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96) as i32;
    px * dpi / 96
}

/// Add, refresh or remove the tray icon. `hello`: say how to start, once.
fn tray(message: NOTIFY_ICON_MESSAGE, hello: bool) {
    UI.with(|ui| {
        let ui = ui.borrow();
        let Some(ui) = ui.as_ref() else { return };
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: ui.main,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_TRAY,
            hIcon: ui.icon,
            ..Default::default()
        };
        let tip = if ui.hotkey.is_empty() {
            "Windolive: click to type a request".to_string()
        } else {
            format!("Windolive: hold {} and speak, or click to type", ui.hotkey)
        };
        copy(&mut data.szTip, &tip);
        if hello {
            data.uFlags |= NIF_INFO;
            data.dwInfoFlags = NIIF_INFO;
            copy(&mut data.szInfoTitle, "Windolive is ready");
            let how = if ui.hotkey.is_empty() {
                "Click this icon and type what you want done.".to_string()
            } else {
                format!(
                    "Hold {} and say what you want done, or click this icon and type it. Esc twice stops a task.",
                    ui.hotkey
                )
            };
            copy(&mut data.szInfo, &how);
        }
        // SAFETY: `data` lives for the call.
        unsafe {
            let _ = Shell_NotifyIconW(message, &data);
        }
    });
}

fn copy(dst: &mut [u16], s: &str) {
    let src: Vec<u16> = s.encode_utf16().take(dst.len() - 1).collect();
    dst[..src.len()].copy_from_slice(&src);
    dst[src.len()] = 0;
}

fn ask_window(instance: HINSTANCE) -> Result<(HWND, HWND, HWND), String> {
    // SAFETY: windows of this thread.
    unsafe {
        let k = |px: i32| px * GetDpiForSystem().max(96) as i32 / 96;
        let (w, h) = (k(520), k(110));
        let sx = GetSystemMetrics(SM_CXSCREEN);
        let sy = GetSystemMetrics(SM_CYSCREEN);
        let ask = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("WindoliveAsk"),
            w!("Windolive: what should I do?"),
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            (sx - w) / 2,
            sy / 3,
            w,
            h,
            None,
            None,
            Some(instance),
            None,
        )
        .map_err(|e| format!("type window: {e}"))?;
        let edit = CreateWindowExW(
            WS_EX_CLIENTEDGE,
            w!("EDIT"),
            None,
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            k(12),
            k(16),
            k(400),
            k(32),
            Some(ask),
            Some(HMENU(ID_EDIT as isize as _)),
            Some(instance),
            None,
        )
        .map_err(|e| format!("type box: {e}"))?;
        let go = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("BUTTON"),
            w!("Go"),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_DEFPUSHBUTTON as u32),
            k(420),
            k(16),
            k(80),
            k(32),
            Some(ask),
            Some(HMENU(IDOK.0 as isize as _)),
            Some(instance),
            None,
        )
        .map_err(|e| format!("type button: {e}"))?;
        Ok((ask, edit, go))
    }
}

/// A window procedure body that panics must not take the app down (a panic
/// cannot unwind out of a window procedure): it is logged, and Windows'
/// default handling answers the message.
fn guarded(
    name: &str,
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    body: fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
) -> LRESULT {
    let trace = TRACE.load(Ordering::Relaxed);
    if trace {
        log(&format!("trace: {name} {msg:#x} w={:#x} l={:#x}", wparam.0, lparam.0));
    }
    match std::panic::catch_unwind(|| body(hwnd, msg, wparam, lparam)) {
        Ok(r) => {
            if trace {
                log(&format!("trace: {name} {msg:#x} done"));
            }
            r
        }
        Err(_) => {
            log(&format!("{name}: message {msg:#x} failed (panic above)"));
            // SAFETY: default handling of our own window's message.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

/// Ask once whether Windolive may use the mouse and keyboard; the answer is
/// kept. Returns whether this request may drive.
fn drive_allowed() -> bool {
    let path = settings_path();
    let mut settings = path.as_deref().map(Settings::load).unwrap_or_default();
    if let Some(drive) = settings.drive {
        return drive;
    }
    let drive = yes(app::DRIVE_QUESTION, MB_ICONQUESTION);
    settings.drive = Some(drive);
    if let Some(path) = path
        && let Err(e) = settings.save(&path)
    {
        log(&e);
    }
    drive
}

fn submit(request: Request) {
    if BUSY.load(Ordering::SeqCst) {
        show(
            "Still working on the last task. Press Esc twice to stop it.",
            Tone::Problem,
        );
        hide_later(4000);
        return;
    }
    let drive = drive_allowed();
    BUSY.store(true, Ordering::SeqCst);
    show("Starting…", Tone::Working);
    UI.with(|ui| {
        if let Some(ui) = ui.borrow().as_ref() {
            let _ = ui.jobs.send(Job::Run(request, drive));
        }
    });
}

fn hide_later(ms: u32) {
    UI.with(|ui| {
        if let Some(ui) = ui.borrow().as_ref() {
            // SAFETY: a timer on our own window.
            unsafe {
                SetTimer(Some(ui.main), TIMER_HIDE, ms, None);
            }
        }
    });
}

fn show_ask() {
    UI.with(|ui| {
        if let Some(ui) = ui.borrow().as_ref() {
            // SAFETY: windows of this thread.
            unsafe {
                let _ = SetWindowTextW(ui.edit, w!(""));
                let _ = ShowWindow(ui.ask, SW_SHOW);
                let _ = SetForegroundWindow(ui.ask);
                let _ = SetFocus(Some(ui.edit));
            }
        }
    });
}

fn menu(hwnd: HWND) {
    let drive = settings_path().map(|p| Settings::load(&p)).unwrap_or_default().drive == Some(true);
    // SAFETY: a menu of this thread, destroyed after use.
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let _ = AppendMenuW(menu, MF_STRING, ID_TYPE, w!("Type a request…"));
        let flags = if drive { MF_STRING | MF_CHECKED } else { MF_STRING };
        let _ = AppendMenuW(menu, flags, ID_DRIVE, w!("Real control (mouse and keyboard)"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, ID_KEYS, w!("How to set up keys and voice"));
        let _ = AppendMenuW(menu, MF_STRING, ID_LOG, w!("Open the log"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, ID_QUIT, w!("Quit Windolive"));
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        // The menu closes when clicked elsewhere only if we are in front.
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(menu, TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, at.x, at.y, None, hwnd, None);
        let _ = DestroyMenu(menu);
    }
}

fn command(hwnd: HWND, id: usize) {
    match id {
        ID_TYPE => show_ask(),
        ID_DRIVE => {
            if let Some(path) = settings_path() {
                let mut s = Settings::load(&path);
                s.drive = Some(s.drive != Some(true));
                if let Err(e) = s.save(&path) {
                    message(&e, MB_ICONERROR);
                }
                show(
                    if s.drive == Some(true) {
                        "Real control is on: Windolive clicks and types. Esc twice stops it."
                    } else {
                        "Preview only: Windolive shows each step and does nothing."
                    },
                    Tone::Done,
                );
                hide_later(4000);
            }
        }
        ID_KEYS => {
            let voice = if app::voice_ready(&env) {
                "Voice is ready."
            } else {
                app::NO_VOICE
            };
            message(&format!("{}\n\n{voice}", app::NO_KEY), MB_ICONINFORMATION);
        }
        ID_LOG => {
            let path = wide(&log_path().to_string_lossy());
            // SAFETY: strings live for the call.
            unsafe {
                ShellExecuteW(None, w!("open"), PCWSTR(path.as_ptr()), None, None, SW_SHOWNORMAL);
            }
        }
        ID_QUIT => {
            // SAFETY: our own window.
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
        _ => {}
    }
}

fn talk_start(hwnd: HWND) {
    if BUSY.load(Ordering::SeqCst) {
        show(
            "Still working on the last task. Press Esc twice to stop it.",
            Tone::Problem,
        );
        hide_later(4000);
        return;
    }
    if !app::voice_ready(&env) {
        message(app::NO_VOICE, MB_ICONINFORMATION);
        return;
    }
    let settings = settings_path().map(|p| Settings::load(&p)).unwrap_or_default();
    if settings.drive.is_none() {
        // Asked before the first recording, never in the middle of one.
        drive_allowed();
        show("Ready. Hold the keys again and speak.", Tone::Done);
        hide_later(4000);
        return;
    }
    match Recorder::start() {
        Ok(r) => {
            UI.with(|ui| {
                if let Some(ui) = ui.borrow_mut().as_mut() {
                    ui.recorder = Some(r);
                }
            });
            show("Listening… let go of the keys when you are done.", Tone::Listening);
            // SAFETY: a timer on our own window.
            unsafe {
                SetTimer(Some(hwnd), TIMER_TALK, 40, None);
                let _ = KillTimer(Some(hwnd), TIMER_HIDE);
            }
        }
        Err(e) => {
            show(&e, Tone::Problem);
            hide_later(6000);
        }
    }
}

fn talk_tick(hwnd: HWND) {
    // Recording lasts until every key of the shortcut is up. A request sent
    // while Ctrl is still down tells the brain Ctrl is held, and its first
    // "press space" would then be Ctrl+Space: the app's own shortcut.
    // SAFETY: reads the key state.
    let down = |vk: u16| unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000 != 0;
    let space = down(VK_SPACE.0);
    let held = space || down(VK_CONTROL.0) || down(VK_MENU.0);
    // Speech ends when Space goes up; a modifier still down only delays the send.
    UI.with(|ui| {
        if let Some(rec) = ui.borrow_mut().as_mut().and_then(|ui| ui.recorder.as_mut()) {
            if !space && !rec.space_up {
                rec.space_up = true;
                rec.stop_capture();
            }
        }
    });
    let finished = UI.with(|ui| {
        let mut ui = ui.borrow_mut();
        let rec = ui.as_mut()?.recorder.as_mut()?;
        if !rec.space_up {
            rec.poll();
        }
        let too_long = rec.started.elapsed() >= Duration::from_millis(app::MAX_SPEECH_MS);
        if held && !too_long {
            return None;
        }
        ui.as_mut()?.recorder.take().map(Recorder::finish)
    });
    let Some(pcm) = finished else { return };
    // SAFETY: our own timer.
    unsafe {
        let _ = KillTimer(Some(hwnd), TIMER_TALK);
    }
    log(&format!(
        "recorded {} ms",
        pcm.len() as u64 * 1000 / 2 / app::SAMPLE_RATE as u64
    ));
    if app::speech_long_enough(&pcm) {
        submit(Request::Speech(pcm));
    } else {
        show("Hold the keys while you speak.", Tone::Problem);
        hide_later(3000);
    }
}

fn place_bar(bar: HWND) {
    // SAFETY: a window of this thread; `work` lives for the call.
    unsafe {
        let mut work = RECT::default();
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut work as *mut RECT as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        let (w, h) = (scaled(bar, 640), scaled(bar, 52));
        let x = work.left + (work.right - work.left - w) / 2;
        let y = work.top + scaled(bar, 14);
        let _ = SetWindowPos(bar, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        let r = scaled(bar, 26);
        let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, r, r);
        SetWindowRgn(bar, Some(rgn), true);
    }
}

extern "system" fn main_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    guarded("main_proc", hwnd, msg, wparam, lparam, main_proc_inner)
}

fn main_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let taskbar_created = UI.with(|ui| ui.borrow().as_ref().map(|u| u.taskbar_created));
    match msg {
        WM_HOTKEY if wparam.0 as i32 == HOTKEY_ID => {
            let recording = UI.with(|ui| ui.borrow().as_ref().is_some_and(|u| u.recorder.is_some()));
            if !recording {
                talk_start(hwnd);
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_TALK => {
            talk_tick(hwnd);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_HIDE => {
            // SAFETY: windows of this thread.
            unsafe {
                let _ = KillTimer(Some(hwnd), TIMER_HIDE);
                UI.with(|ui| {
                    if let Some(ui) = ui.borrow().as_ref() {
                        let _ = ShowWindow(ui.bar, SW_HIDE);
                    }
                });
            }
            LRESULT(0)
        }
        WM_TRAY => {
            match (lparam.0 & 0xffff) as u32 {
                WM_LBUTTONUP => show_ask(),
                WM_RBUTTONUP | WM_CONTEXTMENU => menu(hwnd),
                _ => {}
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            command(hwnd, wparam.0 & 0xffff);
            LRESULT(0)
        }
        WM_OVERLAY => {
            UI.with(|ui| {
                if let Some(ui) = ui.borrow().as_ref() {
                    place_bar(ui.bar);
                    // SAFETY: windows of this thread.
                    unsafe {
                        let _ = InvalidateRect(Some(ui.bar), None, true);
                        let _ = KillTimer(Some(hwnd), TIMER_HIDE);
                    }
                }
            });
            LRESULT(0)
        }
        WM_DONE => {
            BUSY.store(false, Ordering::SeqCst);
            hide_later(7000);
            LRESULT(0)
        }
        WM_DESTROY => {
            tray(NIM_DELETE, false);
            // SAFETY: our own hotkey.
            unsafe {
                let _ = UnregisterHotKey(Some(hwnd), HOTKEY_ID);
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        m if Some(m) == taskbar_created => {
            // Explorer restarted: the tray icon must be added again.
            tray(NIM_ADD, false);
            LRESULT(0)
        }
        // SAFETY: default handling.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

extern "system" fn bar_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    guarded("bar_proc", hwnd, msg, wparam, lparam, bar_proc_inner)
}

fn bar_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg != WM_PAINT {
        // SAFETY: default handling.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let (text, tone) = BAR.lock().map(|b| b.clone()).unwrap_or_default_bar();
    let font = UI.with(|ui| ui.borrow().as_ref().map(|u| u.font));
    // SAFETY: painting our own window between BeginPaint and EndPaint; GDI
    // objects made here are deleted here.
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let bg = CreateSolidBrush(rgb(18, 22, 32));
        FillRect(dc, &rc, bg);
        let _ = DeleteObject(HGDIOBJ(bg.0));
        let dot = match tone {
            Tone::Listening => rgb(255, 72, 88),
            Tone::Working => rgb(0, 160, 255),
            Tone::Done => rgb(46, 204, 113),
            Tone::Problem => rgb(255, 170, 0),
        };
        let brush = CreateSolidBrush(dot);
        let old = SelectObject(dc, HGDIOBJ(brush.0));
        let d = scaled(hwnd, 12);
        let cx = scaled(hwnd, 22);
        let cy = (rc.bottom - rc.top) / 2;
        let _ = Ellipse(dc, cx - d / 2, cy - d / 2, cx + d / 2, cy + d / 2);
        SelectObject(dc, old);
        let _ = DeleteObject(HGDIOBJ(brush.0));
        if let Some(font) = font {
            SelectObject(dc, HGDIOBJ(font.0));
        }
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, rgb(240, 244, 250));
        // Never an empty slice: its pointer is dangling, and DrawTextW reads
        // it even for zero characters (the first start crashed here, painting
        // the bar before it had anything to say).
        let mut text: Vec<u16> = text.encode_utf16().collect();
        if !text.is_empty() {
            let mut area = RECT {
                left: scaled(hwnd, 40),
                right: rc.right - scaled(hwnd, 16),
                ..rc
            };
            DrawTextW(
                dc,
                &mut text,
                &mut area,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
            );
        }
        let _ = EndPaint(hwnd, &ps);
    }
    LRESULT(0)
}

trait BarOr {
    fn unwrap_or_default_bar(self) -> (String, Tone);
}

impl<E> BarOr for Result<(String, Tone), E> {
    fn unwrap_or_default_bar(self) -> (String, Tone) {
        self.unwrap_or((String::new(), Tone::Working))
    }
}

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(r as u32 | (g as u32) << 8 | (b as u32) << 16)
}

extern "system" fn ask_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    guarded("ask_proc", hwnd, msg, wparam, lparam, ask_proc_inner)
}

fn ask_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND if (wparam.0 & 0xffff) as i32 == IDOK.0 => {
            let edit = UI.with(|ui| ui.borrow().as_ref().map(|u| u.edit));
            if let Some(edit) = edit {
                let mut buf = vec![0u16; 2048];
                // SAFETY: our own edit control; `buf` lives for the call.
                let n = unsafe { GetWindowTextW(edit, &mut buf) }.max(0) as usize;
                let text = String::from_utf16_lossy(&buf[..n]).trim().to_string();
                // SAFETY: our own window.
                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                if !text.is_empty() {
                    submit(Request::Text(text));
                }
            }
            LRESULT(0)
        }
        WM_COMMAND if (wparam.0 & 0xffff) as i32 == IDCANCEL.0 => {
            // SAFETY: our own window.
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            // SAFETY: our own window.
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            LRESULT(0)
        }
        // SAFETY: default handling.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// The worker: owns the bundled brain, runs one task at a time.
fn worker(rx: Receiver<Job>) {
    if let Err(e) = super::init() {
        log(&format!("init: {e}"));
    }
    let exe = std::env::current_exe().unwrap_or_default();
    let mut brain: Option<crate::brain::Ensured> = None;
    log("worker: started");
    for job in rx {
        let (request, drive) = match job {
            Job::Warm => {
                match ensure_brain(&exe, &mut brain) {
                    Ok(b) => log(&format!("brain: ready at {}", b.url)),
                    Err(e) => log(&format!("brain: {e}")),
                }
                continue;
            }
            Job::Run(request, drive) => (request, drive),
        };
        let result = ensure_brain(&exe, &mut brain).and_then(|ensured| {
            let a = app::args(&ensured.url, request, drive);
            let gate = Gate::new(consent::default_path(), false, Box::new(ask_consent));
            let confirmer: windolive_client_core::session::Confirmer = Box::new(|summary: &str| {
                yes(
                    &format!("Windolive wants to: {summary}\n\nAllow this step?"),
                    MB_ICONWARNING,
                )
            });
            let progress: Box<dyn FnMut(String)> = Box::new(|line: String| {
                log(&line);
                if let Some(text) = app::overlay_line(&line) {
                    let tone = if line.starts_with("error:") {
                        Tone::Problem
                    } else {
                        Tone::Working
                    };
                    show(&text, tone);
                }
            });
            crate::run_on_desktop(
                &a,
                ensured.owner_token.clone(),
                gate,
                Some(confirmer),
                Some(progress),
                |line| log(&line),
            )
        });
        if let Err(e) = &result {
            log(&format!("error: {e}"));
            // A brain that died is started again on the next request.
            if let Some(b) = brain.as_mut().and_then(|b| b.started.as_mut())
                && let Some(why) = b.exited()
            {
                log(&why);
                brain = None;
            }
        }
        let tone = if result.is_ok() { Tone::Done } else { Tone::Problem };
        show(&app::finished_line(&result, drive), tone);
        if let Some(&main) = MAIN.get() {
            // SAFETY: posting to our own window.
            unsafe {
                let _ = PostMessageW(Some(HWND(main as _)), WM_DONE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

fn ensure_brain<'a>(
    exe: &std::path::Path,
    brain: &'a mut Option<crate::brain::Ensured>,
) -> Result<&'a crate::brain::Ensured, String> {
    if brain.is_none() {
        let mut extra = Vec::new();
        if let Some((spec, company)) = app::speech_service(&env) {
            log(&format!("push to talk uses {company} speech-to-text ({spec})"));
            extra.push((app::STT_ENV.to_string(), spec));
        }
        if BUSY.load(Ordering::SeqCst) {
            show(
                "Starting the Windolive brain (the first start can take a minute)…",
                Tone::Working,
            );
        }
        let ensured = crate::brain::ensure_for_app(app::brain_url(), exe, crate::brain::START_WAIT, &extra)?;
        if let Some(b) = &ensured.started {
            for note in b.notes() {
                log(&format!("brain: {note}"));
            }
        }
        *brain = Some(ensured);
    }
    Ok(brain.as_ref().expect("set above"))
}

/// The consent question as a dialog. Answers "y" or "n" as the terminal would.
fn ask_consent(question: &str) -> Option<String> {
    let question = question.split(" Press Enter").next().unwrap_or(question);
    let text = format!(
        "{question}\n\nWindows draws a yellow border around what is shared. Press Esc twice at any time to stop.\n\nAllow?"
    );
    Some(if yes(&text, MB_ICONQUESTION) { "y" } else { "n" }.into())
}

/// The microphone, PCM16 mono at the brain's rate, through the wave mapper
/// (Windows converts from the device's own format). Polled by the UI timer.
struct Recorder {
    handle: HWAVEIN,
    /// Buffers in the order Windows fills them.
    queue: VecDeque<(Box<WAVEHDR>, Vec<u8>)>,
    pcm: Vec<u8>,
    started: Instant,
    /// Space went up: speech is over, the send waits for Ctrl and Alt.
    space_up: bool,
}

const BUFFERS: usize = 10;
const BUFFER_BYTES: usize = 4800; // 100 ms

impl Recorder {
    fn start() -> Result<Recorder, String> {
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: app::SAMPLE_RATE,
            nAvgBytesPerSec: app::SAMPLE_RATE * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut handle = HWAVEIN::default();
        // SAFETY: `format` and `handle` live for the call.
        let r = unsafe { waveInOpen(Some(&mut handle), WAVE_MAPPER, &format, None, None, CALLBACK_NULL) };
        if r != 0 {
            return Err("No microphone found. Plug one in, or click the Windolive icon and type.".into());
        }
        let mut rec = Recorder {
            handle,
            queue: VecDeque::new(),
            pcm: Vec::new(),
            space_up: false,
            started: Instant::now(),
        };
        for _ in 0..BUFFERS {
            let mut data = vec![0u8; BUFFER_BYTES];
            let mut header = Box::new(WAVEHDR {
                lpData: PSTR(data.as_mut_ptr()),
                dwBufferLength: BUFFER_BYTES as u32,
                ..Default::default()
            });
            // SAFETY: the header and its data are boxed/heap and live in
            // `queue` until `finish` unprepares them.
            unsafe {
                let size = size_of::<WAVEHDR>() as u32;
                if waveInPrepareHeader(handle, &mut *header, size) != 0
                    || waveInAddBuffer(handle, &mut *header, size) != 0
                {
                    return Err("The microphone did not start.".into());
                }
            }
            rec.queue.push_back((header, data));
        }
        // SAFETY: an open device with buffers queued.
        if unsafe { waveInStart(handle) } != 0 {
            return Err("The microphone did not start.".into());
        }
        Ok(rec)
    }

    /// Take the filled buffers, in order, and give them back to Windows.
    fn poll(&mut self) {
        self.take(true);
    }

    fn take(&mut self, requeue: bool) {
        for _ in 0..self.queue.len() {
            let done = self.queue.front().is_some_and(|(h, _)| h.dwFlags & WHDR_DONE != 0);
            if !done {
                break;
            }
            let (mut header, data) = self.queue.pop_front().expect("checked");
            self.pcm.extend_from_slice(&data[..header.dwBytesRecorded as usize]);
            header.dwFlags &= !WHDR_DONE;
            header.dwBytesRecorded = 0;
            if requeue {
                // SAFETY: a prepared header of this device.
                unsafe {
                    waveInAddBuffer(self.handle, &mut *header, size_of::<WAVEHDR>() as u32);
                }
            }
            self.queue.push_back((header, data));
        }
    }

    /// Stops recording and keeps what was heard. Safe to call again.
    fn stop_capture(&mut self) {
        // SAFETY: stops the device; reset returns every queued buffer as done.
        unsafe {
            waveInStop(self.handle);
            waveInReset(self.handle);
        }
        self.take(false);
    }

    fn finish(mut self) -> Vec<u8> {
        self.stop_capture();
        std::mem::take(&mut self.pcm)
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        // SAFETY: the device is stopped and reset before its buffers go.
        unsafe {
            waveInReset(self.handle);
            for (header, _) in self.queue.iter_mut() {
                waveInUnprepareHeader(self.handle, &mut **header, size_of::<WAVEHDR>() as u32);
            }
            waveInClose(self.handle);
        }
    }
}
