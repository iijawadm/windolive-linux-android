//! Low-level keyboard and mouse hook data to the core's user events, pure.
//! The real monitor (`win::monitor`) installs WH_KEYBOARD_LL and WH_MOUSE_LL
//! on a thread of its own, never swallows an event (always CallNextHookEx),
//! and feeds these to the session: Esc twice stops everything, other user
//! input while the agent works takes over.
//!
//! The agent's own SendInput records carry `EVENT_TAG` in dwExtraInfo, so the
//! arbiter ignores them. Input injected by any other program has another tag
//! and counts as the user's, which is the safe side. Background mode posts
//! window messages that never pass through these hooks.

use windolive_client_core::safety::{UserEvent, UserEventKind};

pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_KEYUP: u32 = 0x0101;
pub const WM_SYSKEYDOWN: u32 = 0x0104;
pub const WM_SYSKEYUP: u32 = 0x0105;
pub const WM_MOUSEMOVE: u32 = 0x0200;
pub const WM_LBUTTONDOWN: u32 = 0x0201;
pub const WM_LBUTTONUP: u32 = 0x0202;
pub const WM_RBUTTONDOWN: u32 = 0x0204;
pub const WM_RBUTTONUP: u32 = 0x0205;
pub const WM_MBUTTONDOWN: u32 = 0x0207;
pub const WM_MBUTTONUP: u32 = 0x0208;
pub const WM_MOUSEWHEEL: u32 = 0x020A;
pub const WM_XBUTTONDOWN: u32 = 0x020B;
pub const WM_XBUTTONUP: u32 = 0x020C;
pub const WM_MOUSEHWHEEL: u32 = 0x020E;
pub const VK_ESCAPE: u32 = 0x1B;

/// What a GetMessageW return value means for a message loop: a message to
/// dispatch (non-zero), WM_QUIT (0), or an error (-1). Treating -1 as a
/// message, as `BOOL::as_bool` does, spins the loop forever.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pumped {
    Message,
    Quit,
    Failed,
}

pub fn pumped(get_message: i32) -> Pumped {
    match get_message {
        0 => Pumped::Quit,
        -1 => Pumped::Failed,
        _ => Pumped::Message,
    }
}

/// When the hook thread dies, Esc twice can no longer be seen: the session
/// stops as if the user pressed it (fail-safe), and the run ends.
pub fn hooks_lost(t: f64) -> [UserEvent; 2] {
    esc_twice(t)
}

/// A stop the user asked for outside the keyboard (the app's Quit, Ctrl+C
/// in the terminal): the session sees Esc twice, so it stops the same way
/// (lets go of what the agent holds, tells the brain) and nothing differs
/// between the ways to stop.
pub fn stop_asked(t: f64) -> [UserEvent; 2] {
    esc_twice(t)
}

fn esc_twice(t: f64) -> [UserEvent; 2] {
    let esc = |t| UserEvent {
        kind: UserEventKind::KeyDown { escape: true },
        tag: 0,
        t,
    };
    [esc(t), esc(t + 0.01)]
}

/// How long input the hooks never saw may stay unseen before the hooks
/// count as lost (one hook call takes microseconds; this is generous).
pub const HOOK_GRACE_S: f64 = 1.0;

/// Windows removes a low-level hook without telling anyone when one of its
/// calls runs past LowLevelHooksTimeout (a busy or paused hook thread), and
/// the message loop goes on as if nothing happened. This tells that apart:
/// GetLastInputInfo keeps the tick of the newest keyboard or mouse input in
/// the session, and the hooks keep the tick of the newest event they saw
/// (same clock). Input newer than anything the hooks saw, still unseen
/// `HOOK_GRACE_S` later, means the hooks missed it.
#[derive(Debug, Default)]
pub struct HookWatch {
    /// The unseen input's tick and when it was first noticed.
    pending: Option<(u32, f64)>,
}

/// `a` is later than `b` on the wrapping 32-bit tick clock.
fn later(a: u32, b: u32) -> bool {
    (a.wrapping_sub(b) as i32) > 0
}

impl HookWatch {
    pub const fn new() -> HookWatch {
        HookWatch { pending: None }
    }

    /// `last_input`: GetLastInputInfo's tick; `last_seen`: the newest tick a
    /// hook saw; `now`: seconds. True once, when input went unseen too long.
    pub fn missed(&mut self, last_input: u32, last_seen: u32, now: f64) -> bool {
        if let Some((tick, since)) = self.pending {
            if !later(tick, last_seen) {
                self.pending = None; // the hooks caught up with it
            } else if now - since >= HOOK_GRACE_S {
                self.pending = None;
                return true;
            } else {
                return false;
            }
        }
        if later(last_input, last_seen) {
            self.pending = Some((last_input, now));
        }
        false
    }
}

/// What the session is told when the hooks missed input: a key press by
/// the user (untagged). While the agent works it takes over, as any user
/// key would; when idle it is ignored. Not Esc twice: input in an
/// elevated window also passes the hooks by, and that is not a stop.
pub fn missed_input(t: f64) -> UserEvent {
    UserEvent {
        kind: UserEventKind::KeyDown { escape: false },
        tag: 0,
        t,
    }
}

/// Input that stops a typed line in drive mode: a key or button press or a
/// scroll by the user, not the agent's own tagged input. Releases and plain
/// pointer moves do not count.
pub fn counts_as_user_input(e: &UserEvent) -> bool {
    e.tag != windolive_client_core::safety::EVENT_TAG
        && matches!(
            e.kind,
            UserEventKind::KeyDown { .. } | UserEventKind::MouseDown | UserEventKind::Scroll
        )
}

/// KBDLLHOOKSTRUCT fields to an event. `extra` is dwExtraInfo.
pub fn keyboard(wparam: u32, vk: u32, extra: usize, t: f64) -> Option<UserEvent> {
    let kind = match wparam {
        WM_KEYDOWN | WM_SYSKEYDOWN => UserEventKind::KeyDown {
            escape: vk == VK_ESCAPE,
        },
        WM_KEYUP | WM_SYSKEYUP => UserEventKind::KeyUp,
        _ => return None,
    };
    Some(UserEvent {
        kind,
        tag: extra as i64,
        t,
    })
}

/// MSLLHOOKSTRUCT fields to an event. `extra` is dwExtraInfo.
pub fn mouse(wparam: u32, extra: usize, t: f64) -> Option<UserEvent> {
    let kind = match wparam {
        WM_MOUSEMOVE => UserEventKind::MouseMove,
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN => UserEventKind::MouseDown,
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_XBUTTONUP => UserEventKind::MouseUp,
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => UserEventKind::Scroll,
        _ => return None,
    };
    Some(UserEvent {
        kind,
        tag: extra as i64,
        t,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::EXTRA_INFO;
    use windolive_client_core::safety::{Decision, InputArbiter};

    #[test]
    fn user_escape_twice_kills_and_agent_input_is_ignored() {
        let mut a = InputArbiter::new();
        let esc = |t| keyboard(WM_KEYDOWN, VK_ESCAPE, 0, t).unwrap();
        assert_eq!(a.observe(esc(0.0), true), Decision::Interrupt);
        assert_eq!(a.observe(esc(0.4), true), Decision::KillAll);
        // The agent's own Esc (tagged) never counts toward Esc twice.
        let mut a = InputArbiter::new();
        let ours = |t| keyboard(WM_KEYDOWN, VK_ESCAPE, EXTRA_INFO, t).unwrap();
        assert_eq!(a.observe(ours(0.0), true), Decision::Ignore);
        assert_eq!(a.observe(ours(0.1), true), Decision::Ignore);
        assert!(!a.kill.stopped());
    }

    #[test]
    fn a_stop_asked_outside_the_keyboard_stops_as_esc_twice() {
        // Mid-task (while the agent acts) and between commands alike.
        for agent_acting in [true, false] {
            let mut a = InputArbiter::new();
            let d: Vec<Decision> = stop_asked(3.0)
                .into_iter()
                .map(|e| a.observe(e, agent_acting))
                .collect();
            assert_eq!(d.last(), Some(&Decision::KillAll), "{d:?}");
            assert!(a.kill.stopped());
        }
    }

    #[test]
    fn a_failed_message_loop_stops_instead_of_spinning() {
        assert_eq!(pumped(1), Pumped::Message);
        assert_eq!(pumped(0), Pumped::Quit);
        assert_eq!(pumped(-1), Pumped::Failed, "-1 is an error, not a message");
        let mut a = InputArbiter::new();
        let d: Vec<Decision> = hooks_lost(5.0).into_iter().map(|e| a.observe(e, false)).collect();
        assert_eq!(d.last(), Some(&Decision::KillAll), "losing the hooks stops the session");
    }

    #[test]
    fn user_clicks_take_over_and_unknown_messages_are_skipped() {
        let mut a = InputArbiter::new();
        assert_eq!(
            a.observe(mouse(WM_LBUTTONDOWN, 0, 1.0).unwrap(), true),
            Decision::Interrupt
        );
        assert_eq!(
            a.observe(mouse(WM_LBUTTONDOWN, EXTRA_INFO, 1.1).unwrap(), true),
            Decision::Ignore
        );
        assert_eq!(
            keyboard(WM_SYSKEYDOWN, 0x12, 0, 0.0).unwrap().kind,
            UserEventKind::KeyDown { escape: false }
        );
        assert_eq!(mouse(WM_MOUSEHWHEEL, 0, 0.0).unwrap().kind, UserEventKind::Scroll);
        assert!(mouse(0x0999, 0, 0.0).is_none());
        assert!(keyboard(0x0999, VK_ESCAPE, 0, 0.0).is_none());
    }

    #[test]
    fn only_the_users_presses_and_scrolls_stop_a_typed_line() {
        let user = |e: Option<UserEvent>| counts_as_user_input(&e.unwrap());
        assert!(user(keyboard(WM_KEYDOWN, VK_ESCAPE, 0, 0.0)));
        assert!(user(keyboard(WM_SYSKEYDOWN, 0x12, 0, 0.0)));
        assert!(user(mouse(WM_RBUTTONDOWN, 0, 0.0)));
        assert!(user(mouse(WM_MOUSEWHEEL, 0, 0.0)));
        // The agent's own typing is tagged and never stops itself.
        assert!(!user(keyboard(WM_KEYDOWN, 0x41, EXTRA_INFO, 0.0)));
        assert!(!user(mouse(WM_LBUTTONDOWN, EXTRA_INFO, 0.0)));
        // Releases and a bumped mouse do not count.
        assert!(!user(keyboard(WM_KEYUP, 0x10, 0, 0.0)));
        assert!(!user(mouse(WM_LBUTTONUP, 0, 0.0)));
        assert!(!user(mouse(WM_MOUSEMOVE, 0, 0.0)));
    }

    #[test]
    fn input_the_hooks_never_see_counts_as_missed_after_the_grace() {
        let mut w = HookWatch::default();
        assert!(!w.missed(100, 100, 0.0), "all seen");
        // Input at tick 150, not seen yet: noticed, not missed yet.
        assert!(!w.missed(150, 100, 1.0));
        assert!(!w.missed(150, 100, 1.5));
        // Still unseen a second later: the hooks missed it, said once.
        assert!(w.missed(150, 100, 2.0));
        assert!(!w.missed(150, 100, 2.1), "re-armed, not repeated at once");
        assert!(w.missed(150, 100, 3.2));
    }

    #[test]
    fn busy_typing_with_live_hooks_is_never_missed() {
        // Each check finds a fresh unseen key (in flight), but the hooks
        // always catch up with the one noticed before.
        let mut w = HookWatch::default();
        for i in 0..100u32 {
            let t = i as f64 * 0.3;
            let input = 1000 + i * 300;
            let seen = input - 5; // the newest key is a few ms behind
            assert!(!w.missed(input, seen.max(1000 + i.saturating_sub(1) * 300), t), "{i}");
        }
    }

    #[test]
    fn the_tick_clock_wraps() {
        let mut w = HookWatch::default();
        assert!(!w.missed(5, u32::MAX - 5, 0.0), "5 is after MAX-5: noticed");
        assert!(!w.missed(5, 10, 0.5), "caught up past the wrap");
        assert!(!w.missed(5, 10, 5.0));
        let e = missed_input(1.0);
        let mut a = InputArbiter::new();
        assert_eq!(a.observe(e, true), Decision::Interrupt, "takes over a working agent");
        assert_eq!(a.observe(e, false), Decision::Ignore, "nothing to stop when idle");
        assert!(counts_as_user_input(&missed_input(1.0)), "stops a typed line too");
    }
}
