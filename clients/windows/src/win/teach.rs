//! Teach mode's recorder (see `crate::teach`): low-level hooks on a thread of
//! their own pass the person's own input (never injected input) to a worker,
//! which looks up the element under each click with UI Automation and turns
//! keys into characters with the keyboard layout of the app in front.
//! Esc twice ends the recording; so does [`stop`], or 10 minutes.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetDoubleClickTime, GetKeyState, GetKeyboardLayout, ToUnicodeEx, VK_CAPITAL, VK_CONTROL, VK_LCONTROL, VK_LMENU,
    VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, HC_ACTION,
    KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLMHF_INJECTED, MSG, MSLLHOOKSTRUCT, PostThreadMessageW, SetWindowsHookExW,
    TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEWHEEL,
    WM_QUIT, WM_SYSKEYDOWN,
};

use super::probe;
use crate::teach::{Ev, key_name, shortcut_char};

const MAX_TIME: Duration = Duration::from_secs(600);
const MAX_EVENTS: usize = 600;
const ESC_TWICE: Duration = Duration::from_millis(800);

enum Raw {
    Click(i32, i32),
    Wheel(i32, i32, i32),
    Key(u32, u32),
}

static SINK: OnceLock<Mutex<Option<Sender<Raw>>>> = OnceLock::new();
static STOP: AtomicBool = AtomicBool::new(false);
static ON: AtomicBool = AtomicBool::new(false);
static HOOK_THREAD: AtomicU32 = AtomicU32::new(0);

fn send(r: Raw) {
    if let Some(sink) = SINK.get()
        && let Ok(g) = sink.lock()
        && let Some(tx) = g.as_ref()
    {
        let _ = tx.send(r);
    }
}

unsafe extern "system" fn keyboard(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for HC_ACTION, lparam points to a KBDLLHOOKSTRUCT.
        let k = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let down = wparam.0 as u32 == WM_KEYDOWN || wparam.0 as u32 == WM_SYSKEYDOWN;
        if down && (k.flags.0 & LLKHF_INJECTED.0) == 0 {
            send(Raw::Key(k.vkCode, k.scanCode));
        }
    }
    // SAFETY: always pass the event on.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for HC_ACTION, lparam points to an MSLLHOOKSTRUCT.
        let m = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        if (m.flags & LLMHF_INJECTED) == 0 {
            match wparam.0 as u32 {
                WM_LBUTTONDOWN => send(Raw::Click(m.pt.x, m.pt.y)),
                WM_MOUSEWHEEL => {
                    let delta = (m.mouseData >> 16) as i16 as i32;
                    send(Raw::Wheel(m.pt.x, m.pt.y, -delta / 120));
                }
                _ => {}
            }
        }
    }
    // SAFETY: always pass the event on.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Whether a recording is running.
pub fn recording() -> bool {
    ON.load(Ordering::SeqCst)
}

/// End the running recording (the tray's "Stop teaching").
pub fn stop() {
    STOP.store(true, Ordering::SeqCst);
}

fn held(vk: u16) -> bool {
    // SAFETY: plain key-state query.
    (unsafe { GetKeyState(vk as i32) }) < 0
}

/// The app's display name for a process: its exe stem ("chrome" -> "Chrome").
fn app_of(pid: u32) -> String {
    let stem = probe::image_path(pid)
        .and_then(|p| {
            std::path::Path::new(&p)
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
        })
        .unwrap_or_default();
    let mut c = stem.chars();
    c.next()
        .map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}

struct Look {
    uia: IUIAutomation,
    me: u32,
}

impl Look {
    /// (name, kind, app, password) of the element at a screen point; None
    /// for Windolive's own windows.
    fn at(&self, x: i32, y: i32) -> Option<(String, String, String, bool)> {
        // SAFETY: COM calls on this thread's apartment; strings are copied out.
        unsafe {
            let e = self.uia.ElementFromPoint(POINT { x, y }).ok()?;
            let pid = e.CurrentProcessId().unwrap_or(0) as u32;
            if pid == self.me {
                return None;
            }
            let name = e.CurrentName().map(|b| b.to_string()).unwrap_or_default();
            let kind = e
                .CurrentLocalizedControlType()
                .map(|b| b.to_string())
                .unwrap_or_default();
            let password = e.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(false);
            Some((name, kind, app_of(pid), password))
        }
    }
}

/// The characters a key makes with the layout of the app in front.
fn chars_of(vk: u32, scan: u32) -> String {
    let mut state = [0u8; 256];
    if held(VK_SHIFT.0) {
        state[VK_SHIFT.0 as usize] = 0x80;
    }
    // SAFETY: plain key-state query.
    if (unsafe { GetKeyState(VK_CAPITAL.0 as i32) }) & 1 == 1 {
        state[VK_CAPITAL.0 as usize] = 0x01;
    }
    let mut buf = [0u16; 8];
    // SAFETY: valid buffers; flag 4 keeps the keyboard's dead-key state as is.
    let n = unsafe {
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        ToUnicodeEx(vk, scan, &state, &mut buf, 4, Some(GetKeyboardLayout(thread)))
    };
    if n > 0 {
        String::from_utf16_lossy(&buf[..n as usize])
    } else {
        String::new()
    }
}

const MODIFIER_KEYS: [u16; 12] = [
    VK_SHIFT.0,
    VK_LSHIFT.0,
    VK_RSHIFT.0,
    VK_CONTROL.0,
    VK_LCONTROL.0,
    VK_RCONTROL.0,
    VK_MENU.0,
    VK_LMENU.0,
    VK_RMENU.0,
    VK_LWIN.0,
    VK_RWIN.0,
    VK_CAPITAL.0,
];

/// Record until Esc twice, [`stop`] or 10 minutes; `progress` is told each
/// step count. Blocks the calling thread.
pub fn record(progress: impl Fn(usize)) -> Result<Vec<Ev>, String> {
    if ON.swap(true, Ordering::SeqCst) {
        return Err("Already watching.".into());
    }
    STOP.store(false, Ordering::SeqCst);
    let out = record_inner(progress);
    ON.store(false, Ordering::SeqCst);
    out
}

fn record_inner(progress: impl Fn(usize)) -> Result<Vec<Ev>, String> {
    // SAFETY: a COM apartment for UI Automation on this thread.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    // SAFETY: creating the UI Automation object.
    let uia: IUIAutomation = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }
        .map_err(|e| format!("UI Automation: {e}"))?;
    let look = Look {
        uia,
        me: std::process::id(),
    };
    let (tx, rx) = channel();
    *SINK.get_or_init(|| Mutex::new(None)).lock().map_err(|_| "poisoned")? = Some(tx);
    let (ready_tx, ready_rx) = channel::<Result<(), String>>();
    let hooks = std::thread::spawn(move || {
        // SAFETY: hooks installed and removed on this thread, which runs their message loop.
        unsafe {
            HOOK_THREAD.store(GetCurrentThreadId(), Ordering::SeqCst);
            let module = GetModuleHandleW(None)
                .ok()
                .map(|m| windows::Win32::Foundation::HINSTANCE(m.0));
            let kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), module, 0);
            let ms = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), module, 0);
            let (Ok(kb), Ok(ms)) = (kb, ms) else {
                let _ = ready_tx.send(Err("Could not watch the keyboard and mouse.".into()));
                return;
            };
            let _ = ready_tx.send(Ok(()));
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let _ = UnhookWindowsHookEx(kb);
            let _ = UnhookWindowsHookEx(ms);
        }
    });
    ready_rx.recv().map_err(|_| "the watcher did not start".to_string())??;
    // SAFETY: plain query.
    let dbl = Duration::from_millis(unsafe { GetDoubleClickTime() } as u64);
    let start = Instant::now();
    let mut events: Vec<Ev> = Vec::new();
    let mut last_click: Option<(Instant, i32, i32)> = None;
    let mut esc_at: Option<Instant> = None;
    let mut shown = 0;
    while !STOP.load(Ordering::SeqCst) && start.elapsed() < MAX_TIME && events.len() < MAX_EVENTS {
        // A single Esc that was not followed by a second one is a real key.
        if let Some(t) = esc_at
            && t.elapsed() > ESC_TWICE
        {
            events.push(Ev::Key {
                name: "escape".into(),
                mods: vec![],
            });
            esc_at = None;
        }
        let Ok(raw) = rx.recv_timeout(Duration::from_millis(100)) else {
            continue;
        };
        match raw {
            Raw::Click(x, y) => {
                let double = last_click
                    .is_some_and(|(t, lx, ly)| t.elapsed() <= dbl && (lx - x).abs() <= 4 && (ly - y).abs() <= 4);
                last_click = if double { None } else { Some((Instant::now(), x, y)) };
                if let Some((name, kind, app, password)) = look.at(x, y) {
                    events.push(Ev::Click {
                        name,
                        kind,
                        app,
                        password,
                        double,
                    });
                }
            }
            Raw::Wheel(x, y, dy) => {
                if dy != 0
                    && let Some((name, kind, _, _)) = look.at(x, y)
                {
                    events.push(Ev::Scroll { name, kind, dy });
                }
            }
            Raw::Key(vk, scan) => {
                if MODIFIER_KEYS.contains(&(vk as u16)) {
                    continue;
                }
                if vk == 0x1B {
                    if esc_at.is_some_and(|t| t.elapsed() <= ESC_TWICE) {
                        break; // Esc twice: done
                    }
                    esc_at = Some(Instant::now());
                    continue;
                }
                let mut mods: Vec<&'static str> = Vec::new();
                if held(VK_CONTROL.0) {
                    mods.push("ctrl");
                }
                if held(VK_MENU.0) {
                    mods.push("alt");
                }
                if held(VK_LWIN.0) || held(VK_RWIN.0) {
                    mods.push("win");
                }
                if !mods.is_empty() {
                    if held(VK_SHIFT.0) {
                        mods.push("shift");
                    }
                    if let Some(c) = shortcut_char(vk) {
                        events.push(Ev::Key {
                            name: c.to_string(),
                            mods,
                        });
                    } else if let Some(n) = key_name(vk) {
                        events.push(Ev::Key { name: n.into(), mods });
                    }
                } else if let Some(n) = key_name(vk) {
                    let mods = if held(VK_SHIFT.0) && n != "backspace" {
                        vec!["shift"]
                    } else {
                        vec![]
                    };
                    events.push(Ev::Key { name: n.into(), mods });
                } else {
                    events.extend(chars_of(vk, scan).chars().map(Ev::Char));
                }
            }
        }
        let n = crate::teach::steps(&events).len();
        if n != shown {
            shown = n;
            progress(n);
        }
    }
    let t = HOOK_THREAD.load(Ordering::SeqCst);
    // SAFETY: ends the hook thread's message loop.
    unsafe {
        let _ = PostThreadMessageW(t, WM_QUIT, WPARAM(0), LPARAM(0));
    }
    let _ = hooks.join();
    if let Some(sink) = SINK.get()
        && let Ok(mut g) = sink.lock()
    {
        *g = None;
    }
    Ok(events)
}
