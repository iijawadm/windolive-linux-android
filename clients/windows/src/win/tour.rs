//! The welcome tour: five short pages on the first start (where Windolive
//! lives, how to talk to it, the control bar and its colors, staying in
//! charge, and the key), then Settings. Seen once; Settings and the icon's
//! menu open it again. Drawn in full by the app (no child controls): Back,
//! Next and Skip are drawn buttons, and the arrow keys, Enter and Esc work.

use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, Ordering};

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, DT_CENTER, DT_LEFT, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DeleteObject, EndPaint, GetLayout,
    HFONT, InvalidateRect, LAYOUT_BITMAPORIENTATIONPRESERVED, LAYOUT_RTL, PAINTSTRUCT, SRCCOPY, SetLayout,
};
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

use super::ui::{self, Dib, color, wide};
use crate::bar::Phase;
use crate::i18n::{self, tr};
use crate::paint::{Canvas, Rgba};

/// Posted to the main window when the tour closes (`wparam` 1: read to
/// the end; 0: skipped or closed).
pub const WM_TOUR_DONE: u32 = WM_APP + 22;

static INSTANCE: AtomicIsize = AtomicIsize::new(0);
static WINDOW: AtomicIsize = AtomicIsize::new(0);
static MAIN: AtomicIsize = AtomicIsize::new(0);

const PAGES: usize = 5;
// Logical sizes (96 DPI).
const W: i32 = 640;
const ART: i32 = 190;

struct Tour {
    page: usize,
    hotkey: String,
    /// The last page's button opens Settings (no key yet) or just closes.
    setup: bool,
    hover: Option<Spot>,
    k: f32,
    height: i32,
    title: HFONT,
    body: HFONT,
    button: HFONT,
    key: HFONT,
    glyph: HFONT,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Spot {
    Back,
    Next,
    Skip,
}

thread_local! {
    static TOUR: RefCell<Option<Tour>> = const { RefCell::new(None) };
}

pub fn create(instance: HINSTANCE) -> Result<(), String> {
    INSTANCE.store(instance.0 as isize, Ordering::SeqCst);
    // SAFETY: a window class of this process.
    unsafe {
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(proc_),
            hInstance: instance,
            hIcon: super::app::app_icon(32),
            hIconSm: super::app::app_icon(16),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: w!("WindoliveTour"),
            ..Default::default()
        };
        if RegisterClassExW(&class) == 0 {
            return Err("tour: cannot register the window class".into());
        }
    }
    Ok(())
}

/// The tour's window, if open (for the screenshot check).
pub fn window() -> Option<HWND> {
    let v = WINDOW.load(Ordering::SeqCst);
    (v != 0).then_some(HWND(v as _))
}

/// The page's title and text.
fn words(page: usize, hotkey: &str, setup: bool) -> (String, String) {
    let (t, b) = match page {
        0 => (
            "Welcome to Windolive".to_string(),
            "Your assistant that sees the screen and does the work for you. It lives next to the clock: \
if you do not see its icon, click the ^ arrow there."
                .to_string(),
        ),
        1 if hotkey.is_empty() => (
            "Just ask".to_string(),
            "Click the Windolive icon next to the clock and type what you want done.".to_string(),
        ),
        1 => (
            "Just talk".to_string(),
            // Translated with {hotkey} in it, then the shortcut put in.
            tr(
                "Press {hotkey} once and talk. Windolive answers out loud and works on the PC while you watch. \
Press {hotkey} again to end. You can also click the icon and type.",
            )
            .replace("{hotkey}", hotkey),
        ),
        2 => (
            "The control bar".to_string(),
            "It appears when you talk, and you can drag it anywhere. Its color says what Windolive is doing. \
Its buttons mute the microphone, stop, switch to typing and end."
                .to_string(),
        ),
        3 => (
            "You stay in charge".to_string(),
            "Windolive asks before anything risky: sending, deleting or paying. Press Esc twice, or Stop on \
the bar, and it stops at once."
                .to_string(),
        ),
        _ if setup => (
            "One last step".to_string(),
            "Pick your AI company in Settings and paste its key. Google Gemini's key is free.".to_string(),
        ),
        _ => (
            "You're all set".to_string(),
            "Everything is ready. You can change any choice later in Settings.".to_string(),
        ),
    };
    (tr(&t), tr(&b))
}

/// Opens the tour at its first page. `setup`: its last button opens
/// Settings (a key or a first choice is missing).
pub fn open(hotkey: &str, setup_done: bool) {
    let setup = !setup_done;
    if let Some(h) = window() {
        // SAFETY: our own window.
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
    // SAFETY: windows of this thread; strings live for each call.
    unsafe {
        let k = GetDpiForSystem().max(96) as f32 / 96.0;
        let px = |v: i32| (v as f32 * k).round() as i32;
        let body = ui::font(px(16), 400, "Segoe UI");
        // As tall as its longest page needs.
        let text_w = px(W - 2 * 44);
        let tallest = (0..PAGES)
            .map(|p| ui::measure(body, &words(p, hotkey, setup).1, text_w))
            .max()
            .unwrap_or(0);
        let height = px(ART) + px(36) + px(34) + px(12) + tallest + px(30) + px(76);
        let tour = Tour {
            page: 0,
            hotkey: hotkey.to_string(),
            setup,
            hover: None,
            k,
            height,
            title: ui::font(px(26), 600, "Segoe UI"),
            body,
            button: ui::font(px(15), 600, "Segoe UI"),
            key: ui::font(px(20), 600, "Segoe UI"),
            glyph: ui::icon_font(px(64)),
        };
        TOUR.with(|t| *t.borrow_mut() = Some(tour));
        let ex = if i18n::arabic() {
            WS_EX_LAYOUTRTL | WS_EX_DLGMODALFRAME
        } else {
            WS_EX_DLGMODALFRAME
        };
        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU;
        let mut frame = RECT {
            left: 0,
            top: 0,
            right: px(W),
            bottom: height,
        };
        let _ = AdjustWindowRectEx(&mut frame, style, false, ex);
        let (fw, fh) = (frame.right - frame.left, frame.bottom - frame.top);
        let work = ui::work_area_at(0, 0);
        let title = wide(&tr("Welcome to Windolive"));
        let instance = HINSTANCE(INSTANCE.load(Ordering::SeqCst) as _);
        let Ok(win) = CreateWindowExW(
            ex,
            w!("WindoliveTour"),
            PCWSTR(title.as_ptr()),
            style,
            work[0] + ((work[2] - work[0]) - fw).max(0) / 2,
            work[1] + ((work[3] - work[1]) - fh).max(0) / 2,
            fw,
            fh,
            None,
            None,
            Some(instance),
            None,
        ) else {
            return;
        };
        WINDOW.store(win.0 as isize, Ordering::SeqCst);
        let _ = ShowWindow(win, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(win);
    }
}

/// Tells the main window where to send the tour's end.
pub fn notify(main: HWND) {
    MAIN.store(main.0 as isize, Ordering::SeqCst);
}

/// Shows page `n` (the screenshot check walks them).
pub fn page(n: usize) {
    TOUR.with(|t| {
        if let Some(t) = t.borrow_mut().as_mut() {
            t.page = n.min(PAGES - 1);
        }
    });
    if let Some(h) = window() {
        // SAFETY: our own window.
        unsafe {
            let _ = InvalidateRect(Some(h), None, false);
        }
    }
}

fn spots(t: &Tour, w: i32) -> [(Spot, RECT); 3] {
    let px = |v: f32| (v * t.k).round() as i32;
    let y = t.height - px(60.0);
    let h = px(40.0);
    let next_w = px(150.0);
    let back_w = px(110.0);
    let r = |x: i32, ww: i32| RECT {
        left: x,
        top: y,
        right: x + ww,
        bottom: y + h,
    };
    [
        (Spot::Skip, r(px(32.0), px(120.0))),
        (Spot::Back, r(w - px(32.0) - next_w - px(10.0) - back_w, back_w)),
        (Spot::Next, r(w - px(32.0) - next_w, next_w)),
    ]
}

fn spot_at(h: HWND, x: i32, y: i32) -> Option<Spot> {
    let mut rc = RECT::default();
    // SAFETY: our own window.
    unsafe {
        let _ = GetClientRect(h, &mut rc);
    }
    TOUR.with(|t| {
        let t = t.borrow();
        let t = t.as_ref()?;
        spots(t, rc.right)
            .into_iter()
            .find(|(s, r)| (*s != Spot::Back || t.page > 0) && x >= r.left && x < r.right && y >= r.top && y < r.bottom)
            .map(|(s, _)| s)
    })
}

/// The art band at the top of each page.
fn art(c: &mut Canvas, t: &Tour, w: i32) -> Vec<(String, RECT, HFONT, Rgba)> {
    let k = t.k;
    let px = |v: f32| v * k;
    let band = px(ART as f32);
    c.round_rect(0.0, 0.0, w as f32, band, 0.0, color::NAVY);
    c.gradient(0, 0, w, band as i32, color::NAVY_2, color::NAVY);
    let mid = w as f32 / 2.0;
    let cy = band / 2.0;
    let mut texts = Vec::new();
    match t.page {
        0 => {
            c.glow(mid, cy, px(44.0), px(46.0), color::CYAN.with_alpha(90));
        }
        1 => {
            // The shortcut as keys.
            let mut keys: Vec<String> = if t.hotkey.is_empty() {
                vec![tr("Type")]
            } else {
                t.hotkey.split('+').map(|s| s.trim().to_string()).collect()
            };
            // The window is mirrored in Arabic; a shortcut still reads Ctrl + Space.
            if i18n::arabic() {
                keys.reverse();
            }
            let kw = |s: &str| px(28.0) + ui::width_of(t.key, s) as f32;
            let plus = px(34.0);
            let total: f32 = keys.iter().map(|s| kw(s)).sum::<f32>() + plus * (keys.len() as f32 - 1.0);
            let mut x = mid - total / 2.0;
            let (kh, ky) = (px(56.0), cy - px(28.0));
            for (i, key) in keys.iter().enumerate() {
                let wk = kw(key);
                c.round_rect(x, ky + px(4.0), wk, kh, px(10.0), Rgba(0, 0, 0, 90));
                c.round_rect(x, ky, wk, kh, px(10.0), Rgba::rgb(30, 42, 70));
                c.round_rect_line(x, ky, wk, kh, px(10.0), px(1.0), Rgba(255, 255, 255, 50));
                texts.push((
                    key.clone(),
                    RECT {
                        left: x as i32,
                        top: ky as i32,
                        right: (x + wk) as i32,
                        bottom: (ky + kh) as i32,
                    },
                    t.key,
                    color::ON_DARK,
                ));
                x += wk;
                if i + 1 < keys.len() {
                    texts.push((
                        "+".into(),
                        RECT {
                            left: x as i32,
                            top: ky as i32,
                            right: (x + plus) as i32,
                            bottom: (ky + kh) as i32,
                        },
                        t.key,
                        color::ON_DARK_MUTED,
                    ));
                    x += plus;
                }
            }
        }
        2 => {
            // The bar's colors, each with its word.
            let phases = [Phase::Listening, Phase::Thinking, Phase::Acting, Phase::Speaking];
            let cell = px(128.0);
            let start = mid - cell * phases.len() as f32 / 2.0;
            for (i, p) in phases.iter().enumerate() {
                let x = start + cell * i as f32 + cell / 2.0;
                c.glow(x, cy - px(14.0), px(14.0), px(16.0), p.color().with_alpha(120));
                c.circle(x, cy - px(14.0), px(14.0), p.color());
                texts.push((
                    tr(p.word()),
                    RECT {
                        left: (x - cell / 2.0) as i32,
                        top: (cy + px(10.0)) as i32,
                        right: (x + cell / 2.0) as i32,
                        bottom: (cy + px(40.0)) as i32,
                    },
                    t.button,
                    p.color().mix(Rgba::rgb(255, 255, 255), 0.2),
                ));
            }
        }
        3 => {
            c.glow(mid, cy, px(40.0), px(36.0), Phase::Done.color().with_alpha(70));
            texts.push((
                '\u{EA18}'.to_string(),
                RECT {
                    left: (mid - px(60.0)) as i32,
                    top: (cy - px(60.0)) as i32,
                    right: (mid + px(60.0)) as i32,
                    bottom: (cy + px(60.0)) as i32,
                },
                t.glyph,
                Phase::Done.color(),
            ));
        }
        _ => {
            c.glow(mid, cy, px(40.0), px(36.0), color::CYAN.with_alpha(70));
            texts.push((
                '\u{E8D7}'.to_string(), // Permissions (a key)
                RECT {
                    left: (mid - px(60.0)) as i32,
                    top: (cy - px(60.0)) as i32,
                    right: (mid + px(60.0)) as i32,
                    bottom: (cy + px(60.0)) as i32,
                },
                t.glyph,
                color::CYAN,
            ));
        }
    }
    texts
}

fn paint(h: HWND) {
    TOUR.with(|t| {
        let t = t.borrow();
        let Some(t) = t.as_ref() else { return };
        let k = t.k;
        let px = |v: f32| (v * k).round() as i32;
        let mut ps = PAINTSTRUCT::default();
        // SAFETY: painting our own window between BeginPaint and EndPaint.
        unsafe {
            let dc = BeginPaint(h, &mut ps);
            let mut rc = RECT::default();
            let _ = GetClientRect(h, &mut rc);
            let (w, hh) = (rc.right, rc.bottom);
            let mut c = Canvas::new(w, hh);
            c.fill(color::CARD);
            let texts = art(&mut c, t, w);
            // Page dots.
            let dots_y = (t.height - px(80.0)) as f32 + px(20.0) as f32 - px(30.0) as f32;
            let gap = px(16.0) as f32;
            let x0 = w as f32 / 2.0 - gap * (PAGES as f32 - 1.0) / 2.0;
            for i in 0..PAGES {
                let on = i == t.page;
                let ink = if on { color::ACCENT } else { Rgba::rgb(205, 212, 226) };
                c.circle(x0 + gap * i as f32, dots_y, if on { 4.5 * k } else { 3.5 * k }, ink);
            }
            for (s, r) in spots(t, w) {
                if s == Spot::Back && t.page == 0 {
                    continue;
                }
                let hover = t.hover == Some(s);
                let (x, y, bw, bh) = (
                    r.left as f32,
                    r.top as f32,
                    (r.right - r.left) as f32,
                    (r.bottom - r.top) as f32,
                );
                match s {
                    Spot::Next => {
                        let fill = if hover { color::ACCENT_HOVER } else { color::ACCENT };
                        c.round_rect(x, y, bw, bh, 10.0 * k, fill);
                    }
                    Spot::Back => {
                        c.round_rect(x, y, bw, bh, 10.0 * k, if hover { color::PAGE } else { color::CARD });
                        c.round_rect_line(x, y, bw, bh, 10.0 * k, 1.0 * k, Rgba::rgb(200, 208, 222));
                    }
                    Spot::Skip => {
                        if hover {
                            c.round_rect(x, y, bw, bh, 10.0 * k, color::PAGE);
                        }
                    }
                }
            }
            // Everything, text too, is drawn on a plain (unmirrored) memory
            // DC, laid out right to left by hand, and copied unflipped: GDI
            // text drawn on the window's mirrored DC came out as a mirror
            // image (seen on Windows). The bar draws the same way.
            let layout = GetLayout(dc);
            let mirror = layout & LAYOUT_RTL.0 != 0;
            let c = if mirror { c.mirrored() } else { c };
            let Some(mut dib) = Dib::new(w, hh) else {
                let _ = EndPaint(h, &ps);
                return;
            };
            dib.load(&c);
            let mdc = dib.dc();
            if t.page == 0 {
                // The logo, centered: the same either way.
                let s = px(72.0);
                let icon = super::app::app_icon(s);
                let _ = DrawIconEx(
                    mdc,
                    (w - s) / 2,
                    (px(ART as f32) - s) / 2,
                    icon,
                    s,
                    s,
                    0,
                    None,
                    DI_NORMAL,
                );
            }
            let at = |r: RECT| {
                if mirror {
                    RECT {
                        left: w - r.right,
                        right: w - r.left,
                        ..r
                    }
                } else {
                    r
                }
            };
            for (text, r, font, ink) in texts {
                ui::text(mdc, font, &text, at(r), ink, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            }
            let start = if mirror { DT_RIGHT } else { DT_LEFT };
            let (title, body) = words(t.page, &t.hotkey, t.setup);
            let left = px(44.0);
            let right = w - px(44.0);
            let ty = px(ART as f32) + px(30.0);
            let th = ui::measure(t.title, &title, right - left);
            ui::text(
                mdc,
                t.title,
                &title,
                at(RECT {
                    left,
                    top: ty,
                    right,
                    bottom: ty + th,
                }),
                color::INK,
                start | ui::WRAP,
            );
            let by = ty + th + px(12.0);
            ui::text(
                mdc,
                t.body,
                &body,
                at(RECT {
                    left,
                    top: by,
                    right,
                    bottom: t.height - px(90.0),
                }),
                color::MUTED,
                start | ui::WRAP,
            );
            let last = t.page + 1 == PAGES;
            for (s, r) in spots(t, w) {
                let (label, ink) = match s {
                    Spot::Back if t.page == 0 => continue,
                    Spot::Back => (tr("Back"), color::INK),
                    Spot::Next if last && t.setup => (tr("Open Settings"), Rgba::rgb(255, 255, 255)),
                    Spot::Next if last => (tr("Done"), Rgba::rgb(255, 255, 255)),
                    Spot::Next => (tr("Next"), Rgba::rgb(255, 255, 255)),
                    Spot::Skip => (tr("Skip"), color::MUTED),
                };
                ui::text(
                    mdc,
                    t.button,
                    &label,
                    at(r),
                    ink,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
            }
            if mirror {
                SetLayout(
                    dc,
                    windows::Win32::Graphics::Gdi::DC_LAYOUT(layout | LAYOUT_BITMAPORIENTATIONPRESERVED.0),
                );
            }
            let _ = BitBlt(dc, 0, 0, w, hh, Some(mdc), 0, 0, SRCCOPY);
            SetLayout(dc, windows::Win32::Graphics::Gdi::DC_LAYOUT(layout));
            let _ = EndPaint(h, &ps);
        }
    });
}

fn go(h: HWND, s: Spot) {
    let done = TOUR.with(|t| {
        let mut t = t.borrow_mut();
        let t = t.as_mut()?;
        match s {
            Spot::Back => {
                t.page = t.page.saturating_sub(1);
                None
            }
            Spot::Next if t.page + 1 < PAGES => {
                t.page += 1;
                None
            }
            Spot::Next => Some(true),
            Spot::Skip => Some(false),
        }
    });
    match done {
        Some(finished) => close(h, finished),
        None => {
            // SAFETY: our own window.
            unsafe {
                let _ = InvalidateRect(Some(h), None, false);
            }
        }
    }
}

fn close(h: HWND, finished: bool) {
    let main = MAIN.load(Ordering::SeqCst);
    // SAFETY: our own windows.
    unsafe {
        let _ = DestroyWindow(h);
        if main != 0 {
            let _ = PostMessageW(
                Some(HWND(main as _)),
                WM_TOUR_DONE,
                WPARAM(finished as usize),
                LPARAM(0),
            );
        }
    }
}

unsafe extern "system" fn proc_(h: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match std::panic::catch_unwind(|| inner(h, msg, wparam, lparam)) {
        Ok(r) => r,
        // SAFETY: default handling.
        Err(_) => unsafe { DefWindowProcW(h, msg, wparam, lparam) },
    }
}

fn point(lparam: LPARAM) -> (i32, i32) {
    (
        (lparam.0 & 0xffff) as i16 as i32,
        ((lparam.0 >> 16) & 0xffff) as i16 as i32,
    )
}

fn inner(h: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            paint(h);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = point(lparam);
            let s = spot_at(h, x, y);
            let changed = TOUR.with(|t| {
                t.borrow_mut()
                    .as_mut()
                    .is_some_and(|t| std::mem::replace(&mut t.hover, s) != s)
            });
            if changed {
                // SAFETY: our own window.
                unsafe {
                    let _ = InvalidateRect(Some(h), None, false);
                }
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let mut p = windows::Win32::Foundation::POINT::default();
            // SAFETY: plain reads and a system cursor.
            unsafe {
                let _ = GetCursorPos(&mut p);
                let _ = windows::Win32::Graphics::Gdi::ScreenToClient(h, &mut p);
                if (lparam.0 & 0xffff) as u32 == HTCLIENT && spot_at(h, p.x, p.y).is_some() {
                    if let Ok(hand) = LoadCursorW(None, IDC_HAND) {
                        SetCursor(Some(hand));
                    }
                    return LRESULT(1);
                }
                DefWindowProcW(h, msg, wparam, lparam)
            }
        }
        WM_LBUTTONUP => {
            let (x, y) = point(lparam);
            if let Some(s) = spot_at(h, x, y) {
                go(h, s);
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            // In Arabic the pages run right to left: the left arrow goes on.
            let ar = i18n::arabic();
            let (forward, back) = if ar {
                (VK_LEFT.0, VK_RIGHT.0)
            } else {
                (VK_RIGHT.0, VK_LEFT.0)
            };
            if vk == forward || vk == VK_RETURN.0 || vk == VK_SPACE.0 {
                go(h, Spot::Next);
            } else if vk == back {
                go(h, Spot::Back);
            } else if vk == VK_ESCAPE.0 {
                go(h, Spot::Skip);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            close(h, false);
            LRESULT(0)
        }
        WM_DESTROY => {
            WINDOW.store(0, Ordering::SeqCst);
            TOUR.with(|t| {
                if let Some(t) = t.borrow_mut().take() {
                    // SAFETY: fonts we made; the window is going.
                    unsafe {
                        for f in [t.title, t.body, t.button, t.key, t.glyph] {
                            let _ = DeleteObject(f.into());
                        }
                    }
                }
            });
            LRESULT(0)
        }
        // SAFETY: default handling.
        _ => unsafe { DefWindowProcW(h, msg, wparam, lparam) },
    }
}
