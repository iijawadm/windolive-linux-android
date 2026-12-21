//! Background mode for raw lines (click X Y, type, press): window messages
//! posted to the bound target only, pure. The user's pointer never moves and
//! nothing goes to the foreground app: each message is posted to a window
//! the real backend has checked belongs to the target instance (the window
//! under the point for mouse messages, the target's focused window for keys).
//!
//! Element lines (press #N, type #N, focus #N) do not come here: they go
//! through UI Automation patterns ([`crate::uia`]), which is the preferred
//! path. Posted messages do not change the keyboard state, so shortcuts with
//! modifiers (ctrl+s) are refused here: they need drive mode.

use windolive_client_core::lines::Button;
use windolive_client_core::plan::PlannedEvent;

use crate::keys::{self, Vk};

pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_KEYUP: u32 = 0x0101;
pub const WM_CHAR: u32 = 0x0102;
pub const WM_LBUTTONDOWN: u32 = 0x0201;
pub const WM_LBUTTONUP: u32 = 0x0202;
pub const WM_RBUTTONDOWN: u32 = 0x0204;
pub const WM_RBUTTONUP: u32 = 0x0205;
pub const WM_MBUTTONDOWN: u32 = 0x0207;
pub const WM_MBUTTONUP: u32 = 0x0208;
pub const WM_MOUSEWHEEL: u32 = 0x020A;
pub const WM_MOUSEHWHEEL: u32 = 0x020E;
pub const MK_LBUTTON: usize = 0x0001;
pub const MK_RBUTTON: usize = 0x0002;
pub const MK_MBUTTON: usize = 0x0010;

/// One message to post. Mouse messages carry the global point; the backend
/// finds the window under it, checks its owner and converts to client
/// coordinates (wheel messages keep screen coordinates, as Windows does).
#[derive(Debug, Clone, PartialEq)]
pub enum Msg {
    Mouse { msg: u32, x: f64, y: f64, wparam: usize },
    Wheel { msg: u32, x: f64, y: f64, delta: i16 },
    Key { msg: u32, vk: u16 },
    Char { unit: u16 },
    Sleep { ms: u64 },
}

fn button_msgs(b: Button) -> (u32, u32, usize) {
    match b {
        Button::Left => (WM_LBUTTONDOWN, WM_LBUTTONUP, MK_LBUTTON),
        Button::Right => (WM_RBUTTONDOWN, WM_RBUTTONUP, MK_RBUTTON),
        Button::Middle => (WM_MBUTTONDOWN, WM_MBUTTONUP, MK_MBUTTON),
    }
}

const MODIFIER_NAMES: [&str; 12] = [
    "cmd",
    "win",
    "rightcmd",
    "shift",
    "rightshift",
    "control",
    "ctrl",
    "rightcontrol",
    "option",
    "alt",
    "rightoption",
    "fn",
];

/// The messages for planned events. Mouse events need a point first (every
/// planned click starts with a move); modifier keys are refused.
pub fn messages(events: &[PlannedEvent]) -> Result<Vec<Msg>, String> {
    let mut out = Vec::new();
    let mut at: Option<(f64, f64)> = None;
    let mut buttons = 0usize;
    for e in events {
        match e {
            PlannedEvent::MouseMove { x, y } => at = Some((*x, *y)),
            PlannedEvent::MouseDown { button } | PlannedEvent::MouseUp { button } => {
                let (x, y) = at.ok_or("bad_command: no point for the click")?;
                let (down, up, mk) = button_msgs(*button);
                let msg = if matches!(e, PlannedEvent::MouseDown { .. }) {
                    buttons |= mk;
                    down
                } else {
                    buttons &= !mk;
                    up
                };
                out.push(Msg::Mouse {
                    msg,
                    x,
                    y,
                    wparam: buttons,
                });
            }
            PlannedEvent::Scroll { dx, dy } => {
                let (x, y) = at.ok_or("bad_command: no point for the scroll")?;
                // Same units and signs as drive mode's SendInput records (keys::records).
                let (Some(up), Some(left)) = (keys::wheel_units(*dy), keys::wheel_units(*dx)) else {
                    return Err("scroll distance exceeds the Windows wheel range".into());
                };
                // i16::MIN has no positive twin: refused like any distance out of range.
                let right = left
                    .checked_neg()
                    .ok_or("scroll distance exceeds the Windows wheel range")?;
                for (msg, delta) in [(WM_MOUSEWHEEL, up), (WM_MOUSEHWHEEL, right)] {
                    if delta != 0 {
                        out.push(Msg::Wheel { msg, x, y, delta });
                    }
                }
            }
            PlannedEvent::KeyDown { key } | PlannedEvent::KeyUp { key } => {
                if MODIFIER_NAMES.contains(&key.to_ascii_lowercase().as_str()) {
                    return Err("bad_command: shortcuts with modifiers need drive mode on Windows".into());
                }
                let vk = match keys::virtual_key(key)? {
                    Vk::Code(vk) => vk,
                    Vk::NeedsLayout(c) => {
                        // A punctuation key in background: its character, typed.
                        if matches!(e, PlannedEvent::KeyDown { .. }) {
                            out.extend(
                                keys::utf16_units(&c.to_string())
                                    .into_iter()
                                    .map(|unit| Msg::Char { unit }),
                            );
                        }
                        continue;
                    }
                };
                let msg = if matches!(e, PlannedEvent::KeyDown { .. }) {
                    WM_KEYDOWN
                } else {
                    WM_KEYUP
                };
                out.push(Msg::Key { msg, vk });
            }
            PlannedEvent::Unicode { text } => {
                for piece in keys::typed(text) {
                    match piece {
                        keys::Typed::Key(vk) => {
                            out.push(Msg::Key { msg: WM_KEYDOWN, vk });
                            out.push(Msg::Key { msg: WM_KEYUP, vk });
                        }
                        keys::Typed::Unit(unit) => out.push(Msg::Char { unit }),
                    }
                }
            }
            PlannedEvent::Sleep { ms } => out.push(Msg::Sleep { ms: *ms }),
        }
    }
    Ok(out)
}

/// What [`deliver`] needs from the OS, so the rules below are tested
/// without Windows. `W` is a window handle.
pub trait Windows {
    type W: Copy + PartialEq + std::fmt::Debug;
    /// The window under a global point now (WindowFromPoint), if any.
    fn at(&mut self, x: f64, y: f64) -> Option<Self::W>;
    /// Whether the window belongs to the bound app instance now (same pid
    /// and same process start time).
    fn owned(&mut self, w: Self::W) -> bool;
    /// The target's window that takes keys.
    fn focus(&mut self) -> Result<Self::W, String>;
    /// Post one message to `w` (a mouse point goes to w's client area).
    fn post(&mut self, w: Self::W, m: &Msg) -> Result<(), String>;
    fn sleep(&mut self, ms: u64);
}

/// The button-up message that ends a button-down one.
fn up_for(down: u32) -> Option<u32> {
    match down {
        WM_LBUTTONDOWN => Some(WM_LBUTTONUP),
        WM_RBUTTONDOWN => Some(WM_RBUTTONUP),
        WM_MBUTTONDOWN => Some(WM_MBUTTONUP),
        _ => None,
    }
}

/// The bound app's window under a point, checked now.
fn owned_at<O: Windows>(os: &mut O, x: f64, y: f64) -> Result<O::W, String> {
    match os.at(x, y) {
        Some(w) if os.owned(w) => Ok(w),
        _ => Err("off_target_window".into()),
    }
}

/// Post `msgs` to the bound app only. Every window is checked right before
/// its own message, not once for the command: the window under a point,
/// or the one taking keys, may close, change hands or be covered by
/// another app's window between two messages. The first message that has
/// no window of the target stops the rest.
///
/// A button-up goes to the window its button-down went to while that window
/// is still the target's, as Windows' own mouse capture does: a window that
/// came up under the point in between neither gets a stray up nor leaves
/// the target with a button it thinks is still down.
pub fn deliver<O: Windows>(msgs: &[Msg], os: &mut O) -> Result<(), String> {
    let mut focus: Option<O::W> = None;
    let mut pressed: Vec<(u32, O::W)> = Vec::new();
    for m in msgs {
        let w = match *m {
            Msg::Mouse { msg, x, y, .. } => match pressed.iter().position(|(up, _)| *up == msg) {
                Some(i) => {
                    let (_, w) = pressed.remove(i);
                    if os.owned(w) { w } else { owned_at(os, x, y)? }
                }
                None => {
                    let w = owned_at(os, x, y)?;
                    if let Some(up) = up_for(msg) {
                        pressed.push((up, w));
                    }
                    w
                }
            },
            Msg::Wheel { x, y, .. } => owned_at(os, x, y)?,
            Msg::Key { .. } | Msg::Char { .. } => {
                let w = match focus {
                    Some(w) => w,
                    None => *focus.insert(os.focus()?),
                };
                if !os.owned(w) {
                    return Err("off_target_window".into());
                }
                w
            }
            Msg::Sleep { ms } => {
                os.sleep(ms);
                continue;
            }
        };
        os.post(w, m)?;
    }
    Ok(())
}

/// lParam of a WM_KEYDOWN or WM_KEYUP: repeat count 1, the scan code, and
/// for key up the previous-state and transition bits.
pub fn key_lparam(msg: u32, scan: u32, extended: bool) -> isize {
    let mut l = 1u32 | ((scan & 0xFF) << 16);
    if extended {
        l |= 1 << 24;
    }
    if msg == WM_KEYUP {
        l |= (1 << 30) | (1 << 31);
    }
    l as i32 as isize
}

/// lParam with a point: x in the low word, y in the high word, both signed.
pub fn point_lparam(x: i32, y: i32) -> isize {
    (((y as u16 as u32) << 16) | (x as u16 as u32)) as i32 as isize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_is_down_and_up_at_the_planned_point() {
        let ev = [
            PlannedEvent::MouseMove { x: 120.5, y: 40.5 },
            PlannedEvent::MouseDown { button: Button::Left },
            PlannedEvent::MouseUp { button: Button::Left },
        ];
        assert_eq!(
            messages(&ev).unwrap(),
            vec![
                Msg::Mouse {
                    msg: WM_LBUTTONDOWN,
                    x: 120.5,
                    y: 40.5,
                    wparam: MK_LBUTTON
                },
                Msg::Mouse {
                    msg: WM_LBUTTONUP,
                    x: 120.5,
                    y: 40.5,
                    wparam: 0
                },
            ]
        );
        assert!(
            messages(&[PlannedEvent::MouseDown { button: Button::Left }]).is_err(),
            "no point"
        );
    }

    #[test]
    fn text_is_chars_and_named_keys_are_key_messages() {
        let ev = [
            PlannedEvent::Unicode { text: "é😀".into() },
            PlannedEvent::KeyDown { key: "return".into() },
            PlannedEvent::KeyUp { key: "return".into() },
            PlannedEvent::KeyDown { key: ";".into() },
            PlannedEvent::KeyUp { key: ";".into() },
        ];
        let m = messages(&ev).unwrap();
        assert_eq!(m.len(), 3 + 2 + 1);
        assert_eq!(
            m[3],
            Msg::Key {
                msg: WM_KEYDOWN,
                vk: 0x0D
            }
        );
        assert_eq!(m[5], Msg::Char { unit: ';' as u16 });
    }

    #[test]
    fn modifier_shortcuts_are_refused_in_background() {
        let ev = [
            PlannedEvent::KeyDown { key: "control".into() },
            PlannedEvent::KeyDown { key: "s".into() },
        ];
        assert!(messages(&ev).unwrap_err().contains("drive mode"));
    }

    #[test]
    fn wheel_deltas_match_drive_mode() {
        let ev = [
            PlannedEvent::MouseMove { x: 1.0, y: 2.0 },
            PlannedEvent::Scroll { dx: -1, dy: -2 },
        ];
        // Lines, positive up and left: 2 lines down, 1 line right.
        assert_eq!(
            messages(&ev).unwrap(),
            vec![
                Msg::Wheel {
                    msg: WM_MOUSEWHEEL,
                    x: 1.0,
                    y: 2.0,
                    delta: -80
                },
                Msg::Wheel {
                    msg: WM_MOUSEHWHEEL,
                    x: 1.0,
                    y: 2.0,
                    delta: 40
                },
            ]
        );
        // The same numbers drive mode sends through SendInput.
        let drive = keys::records(&ev, [0, 0, 100, 100]).unwrap();
        assert_eq!(
            drive[1],
            keys::Record::Mouse {
                dx: 0,
                dy: 0,
                data: -80,
                flags: keys::MOUSEEVENTF_WHEEL
            }
        );
        assert_eq!(
            drive[2],
            keys::Record::Mouse {
                dx: 0,
                dy: 0,
                data: 40,
                flags: keys::MOUSEEVENTF_HWHEEL
            }
        );
    }

    #[test]
    fn lparams_pack_like_win32() {
        assert_eq!(point_lparam(10, 20), 0x0014_000A);
        assert_eq!(point_lparam(-1, 0), 0x0000_FFFF);
        assert_eq!(key_lparam(WM_KEYDOWN, 0x1C, false), 0x001C_0001);
        assert_eq!(key_lparam(WM_KEYUP, 0x1C, false) as u32, 0xC01C_0001);
    }

    #[test]
    fn unicode_newlines_and_tabs_emit_key_messages() {
        let got = messages(&[PlannedEvent::Unicode {
            text: "a\r\nb\tc".into(),
        }])
        .unwrap();
        let key = |msg, vk| Msg::Key { msg, vk };
        assert_eq!(
            got,
            vec![
                Msg::Char { unit: b'a' as u16 },
                key(WM_KEYDOWN, keys::VK_RETURN),
                key(WM_KEYUP, keys::VK_RETURN),
                Msg::Char { unit: b'b' as u16 },
                key(WM_KEYDOWN, keys::VK_TAB),
                key(WM_KEYUP, keys::VK_TAB),
                Msg::Char { unit: b'c' as u16 },
            ]
        );
    }

    // ---- deliver: each window checked right before its own message ----

    /// A fake desktop: `windows` maps a point's x to a window (pid, start
    /// time) per step; each posted message advances the step, so a test can
    /// change what is under a point or who owns a window between two
    /// messages, the race a single up-front check misses.
    struct Desk {
        target: (u32, u64),
        /// Window id under x < 100 and under x >= 100, per step.
        under: Vec<[u32; 2]>,
        /// Owner of each window id, per step.
        owner: Vec<Vec<(u32, (u32, u64))>>,
        focus: u32,
        step: usize,
        posted: Vec<(u32, Msg)>,
    }

    impl Desk {
        fn now<T: Clone>(v: &[T], step: usize) -> T {
            v[step.min(v.len() - 1)].clone()
        }
    }

    impl Windows for Desk {
        type W = u32;
        fn at(&mut self, x: f64, _y: f64) -> Option<u32> {
            let u = Desk::now(&self.under, self.step);
            Some(if x < 100.0 { u[0] } else { u[1] })
        }
        fn owned(&mut self, w: u32) -> bool {
            Desk::now(&self.owner, self.step)
                .iter()
                .any(|(id, who)| *id == w && *who == self.target)
        }
        fn focus(&mut self) -> Result<u32, String> {
            Ok(self.focus)
        }
        fn post(&mut self, w: u32, m: &Msg) -> Result<(), String> {
            self.posted.push((w, m.clone()));
            self.step += 1;
            Ok(())
        }
        fn sleep(&mut self, _ms: u64) {}
    }

    const APP: (u32, u64) = (10, 99);
    const OTHER: (u32, u64) = (20, 5);

    fn desk(under: Vec<[u32; 2]>, owner: Vec<Vec<(u32, (u32, u64))>>) -> Desk {
        Desk {
            target: APP,
            under,
            owner,
            focus: 1,
            step: 0,
            posted: Vec::new(),
        }
    }

    fn click(x: f64) -> Vec<Msg> {
        messages(&[
            PlannedEvent::MouseMove { x, y: 5.0 },
            PlannedEvent::MouseDown { button: Button::Left },
            PlannedEvent::MouseUp { button: Button::Left },
        ])
        .unwrap()
    }

    #[test]
    fn a_window_of_another_app_under_the_point_gets_nothing() {
        let mut d = desk(vec![[1, 2]], vec![vec![(1, APP), (2, OTHER)]]);
        assert_eq!(deliver(&click(150.0), &mut d).unwrap_err(), "off_target_window");
        assert!(d.posted.is_empty());
        deliver(&click(50.0), &mut d).unwrap();
        assert_eq!(d.posted.iter().map(|(w, _)| *w).collect::<Vec<_>>(), [1, 1]);
    }

    #[test]
    fn the_button_up_goes_where_the_down_went_when_another_window_comes_up() {
        // After the down, another app's window (3) appears under the point.
        let mut d = desk(vec![[1, 2], [3, 2]], vec![vec![(1, APP), (3, OTHER)]]);
        deliver(&click(50.0), &mut d).unwrap();
        assert_eq!(
            d.posted.iter().map(|(w, _)| *w).collect::<Vec<_>>(),
            [1, 1],
            "the up is not lost and does not go to the other app"
        );
    }

    #[test]
    fn a_press_after_the_target_window_changes_hands_is_refused() {
        // Window 1 is the target's for the first message only: the app
        // closed and window id 1 was reused by another process, or the same
        // pid now belongs to a new start (the app restarted).
        for later in [(1, OTHER), (1, (10, 100))] {
            let ev = messages(&[
                PlannedEvent::MouseMove { x: 50.0, y: 5.0 },
                PlannedEvent::Scroll { dx: 0, dy: -2 },
                PlannedEvent::MouseDown { button: Button::Left },
            ])
            .unwrap();
            let mut d = desk(vec![[1, 2]], vec![vec![(1, APP)], vec![later]]);
            assert_eq!(deliver(&ev, &mut d).unwrap_err(), "off_target_window");
            assert_eq!(d.posted.len(), 1, "the scroll went, the click did not");
        }
    }

    #[test]
    fn an_up_whose_down_window_is_gone_goes_to_the_targets_window_under_the_point_or_nowhere() {
        // The down's window closed; the target's window 4 is under the point now.
        let mut d = desk(vec![[1, 2], [4, 2]], vec![vec![(1, APP)], vec![(4, APP)]]);
        deliver(&click(50.0), &mut d).unwrap();
        assert_eq!(d.posted.iter().map(|(w, _)| *w).collect::<Vec<_>>(), [1, 4]);
        // Nothing of the target's is there: the up is refused, not sent to another app.
        let mut d = desk(vec![[1, 2], [3, 2]], vec![vec![(1, APP)], vec![(3, OTHER)]]);
        assert_eq!(deliver(&click(50.0), &mut d).unwrap_err(), "off_target_window");
        assert_eq!(d.posted.len(), 1);
    }

    #[test]
    fn typing_stops_at_the_character_whose_window_left_the_target() {
        let ev = messages(&[PlannedEvent::Unicode { text: "abc".into() }]).unwrap();
        // The focused window belongs to the target for two characters only.
        let mut d = desk(vec![[1, 2]], vec![vec![(1, APP)], vec![(1, APP)], vec![(1, OTHER)]]);
        assert_eq!(deliver(&ev, &mut d).unwrap_err(), "off_target_window");
        assert_eq!(
            d.posted,
            vec![(1, Msg::Char { unit: 'a' as u16 }), (1, Msg::Char { unit: 'b' as u16 })]
        );
    }
}
