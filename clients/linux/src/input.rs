//! Linux input backend via `tine-input.sock` (`/dev/uinput` + visual cursor),
//! `tine`, `wl-copy`/`wl-paste`, and `ydotool`/`xdotool` fallbacks.
//!
//! Honors the user's Vivaldi rule: `http://` / `https://` links open inside the
//! existing `flatpak run com.vivaldi.Vivaldi <url>` session detached.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::Write;
#[cfg(unix)]
use std::io::{BufRead, BufReader};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use serde_json::json;

use windolive_client_core::backend::Input;
use windolive_client_core::lines::Button;
use windolive_client_core::plan::{Held, PlannedEvent};
use windolive_client_core::privacy::TargetBinding;
use windolive_client_core::protocol::Mode;

pub struct LinuxInput {
    held: Held,
    cursor: (f64, f64),
    #[cfg_attr(not(unix), allow(dead_code))]
    tine_sock: Option<PathBuf>,
}

impl LinuxInput {
    pub fn new() -> Self {
        let sock = std::env::var("XDG_RUNTIME_DIR")
            .ok()
            .map(|r| PathBuf::from(r).join("tine-input.sock"));
        Self {
            held: Held::default(),
            cursor: (0.0, 0.0),
            tine_sock: sock,
        }
    }

    #[cfg(unix)]
    fn send_tine_sock(&self, payload: &serde_json::Value) -> bool {
        let Some(ref path) = self.tine_sock else {
            return false;
        };
        if !path.exists() {
            return false;
        }
        let Ok(mut stream) = UnixStream::connect(path) else {
            return false;
        };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
        let line = format!("{payload}\n");
        if stream.write_all(line.as_bytes()).is_err() {
            return false;
        }
        let mut resp = String::new();
        let mut reader = BufReader::new(stream);
        if reader.read_line(&mut resp).is_err() {
            return false;
        }
        resp.contains("\"ok\": true") || resp.contains("\"ok\":true")
    }

    #[cfg(not(unix))]
    fn send_tine_sock(&self, _payload: &serde_json::Value) -> bool {
        false
    }

    fn norm_key(key: &str) -> String {
        match key.trim().to_lowercase().as_str() {
            "control" | "ctrl" => "ctrl",
            "cmd" | "super" | "win" | "meta" => "super",
            "option" | "alt" => "alt",
            "shift" => "shift",
            "return" | "enter" => "enter",
            "escape" | "esc" => "esc",
            "backspace" => "backspace",
            "forwarddelete" | "delete" => "delete",
            "tab" => "tab",
            "space" => "space",
            other => return other.to_string(),
        }
        .to_string()
    }

    fn button_name(b: Button) -> &'static str {
        match b {
            Button::Left => "left",
            Button::Right => "right",
            Button::Middle => "middle",
        }
    }

    fn do_click(&self, x: f64, y: f64, button: Button) -> Result<(), String> {
        let (xi, yi) = (x.round() as i64, y.round() as i64);
        let bname = Self::button_name(button);
        if self.send_tine_sock(&json!({"action": "click", "x": xi, "y": yi, "button": bname})) {
            return Ok(());
        }
        let status = Command::new("tine")
            .args(["click", &format!("{xi},{yi}"), "--button", bname])
            .status();
        if status.is_ok_and(|s| s.success()) {
            return Ok(());
        }
        let xbtn = match button {
            Button::Left => "1",
            Button::Middle => "2",
            Button::Right => "3",
        };
        let xst = Command::new("xdotool")
            .args(["mousemove", &xi.to_string(), &yi.to_string(), "click", xbtn])
            .status();
        if xst.is_ok_and(|s| s.success()) {
            return Ok(());
        }
        Err("mouse click failed via tine-input.sock, tine, and xdotool".into())
    }

    fn do_move(&self, x: f64, y: f64) {
        let (xi, yi) = (x.round() as i64, y.round() as i64);
        if !self.send_tine_sock(&json!({"action": "move", "x": xi, "y": yi})) {
            let _ = Command::new("xdotool")
                .args(["mousemove", &xi.to_string(), &yi.to_string()])
                .status();
        }
    }

    fn do_key_combo(&self, keys: &[String]) -> Result<(), String> {
        let combo = keys.iter().map(|k| Self::norm_key(k)).collect::<Vec<_>>().join("+");
        if combo.is_empty() {
            return Ok(());
        }
        if self.send_tine_sock(&json!({"action": "key", "combo": combo})) {
            return Ok(());
        }
        if Command::new("tine")
            .args(["key", &combo])
            .status()
            .is_ok_and(|s| s.success())
        {
            return Ok(());
        }
        if Command::new("xdotool")
            .args(["key", &combo])
            .status()
            .is_ok_and(|s| s.success())
        {
            return Ok(());
        }
        Err(format!("key combo failed: {combo}"))
    }

    fn do_unicode(&self, text: &str) -> Result<(), String> {
        if text.is_empty() {
            return Ok(());
        }
        // Fast, layout-independent path for Arabic, Unicode, and multiline strings.
        if !text.is_ascii() || text.contains('\n') {
            let mut child = Command::new("wl-copy")
                .arg("--")
                .stdin(Stdio::piped())
                .spawn()
                .map_err(|e| format!("wl-copy failed: {e}"))?;
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            if child.wait().is_ok_and(|s| s.success()) {
                thread::sleep(Duration::from_millis(30));
                return self.do_key_combo(&["ctrl".into(), "v".into()]);
            }
        }
        if self.send_tine_sock(&json!({"action": "type", "text": text})) {
            return Ok(());
        }
        if Command::new("tine")
            .args(["type", text])
            .status()
            .is_ok_and(|s| s.success())
        {
            return Ok(());
        }
        if Command::new("ydotool")
            .args(["type", "--", text])
            .status()
            .is_ok_and(|s| s.success())
        {
            return Ok(());
        }
        if Command::new("xdotool")
            .args(["type", "--clearmodifiers", "--", text])
            .status()
            .is_ok_and(|s| s.success())
        {
            return Ok(());
        }
        Err("text typing failed".into())
    }

    fn launch_desktop_app(name: &str) -> bool {
        let lower = name.trim().to_lowercase();
        let desktop_id = match lower.as_str() {
            "vivaldi" | "browser" | "chrome" => {
                return Command::new("flatpak")
                    .args(["run", "com.vivaldi.Vivaldi"])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .is_ok();
            }
            "files" | "nautilus" | "file manager" => "org.gnome.Nautilus",
            "terminal" | "console" => "org.gnome.Ptyxis",
            "settings" | "system settings" => "org.gnome.Settings",
            "calculator" | "calc" => "org.gnome.Calculator",
            "text editor" | "editor" | "notepad" => "org.gnome.TextEditor",
            "system monitor" => "org.gnome.SystemMonitor",
            _ => "",
        };
        if !desktop_id.is_empty()
            && Command::new("gtk-launch")
                .arg(desktop_id)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .is_ok()
        {
            return true;
        }
        let binary = match lower.as_str() {
            "opencode" => "opencode",
            "code" | "vscode" => "code",
            "firefox" => "firefox",
            other => other,
        };
        if !binary.contains('/')
            && !binary.contains(' ')
            && Command::new(binary)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .is_ok()
        {
            return true;
        }
        false
    }
}

impl Default for LinuxInput {
    fn default() -> Self {
        Self::new()
    }
}

impl Input for LinuxInput {
    fn name(&self) -> &'static str {
        "linux-tine-uinput"
    }

    fn open(&mut self, target: &str) -> Result<&'static str, String> {
        let t = target.trim();
        if t.is_empty() {
            return Err("bad_command: empty open target".into());
        }
        if t.starts_with("http://") || t.starts_with("https://") {
            Command::new("flatpak")
                .args(["run", "com.vivaldi.Vivaldi", t])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("failed to open URL in Vivaldi: {e}"))?;
            return Ok("open-url");
        }
        if t.starts_with("mailto:") || t.starts_with('/') || t.starts_with('~') {
            let expanded = if let Some(rest) = t.strip_prefix("~/") {
                format!("{}/{}", std::env::var("HOME").unwrap_or_default(), rest)
            } else {
                t.to_string()
            };
            Command::new("xdg-open")
                .arg(expanded)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("xdg-open failed: {e}"))?;
            return Ok("open-path");
        }
        // Try focusing an existing window first for speed.
        if Command::new("tine")
            .args(["focus", t])
            .status()
            .is_ok_and(|s| s.success())
        {
            return Ok("open-focus");
        }
        if Self::launch_desktop_app(t) {
            return Ok("open-starting");
        }
        Err(format!("could not open app {t:?}"))
    }

    fn window(&mut self, action: &str, name: &str) -> Result<&'static str, String> {
        match action {
            "focus" | "switch" | "raise" | "show" => {
                if name.trim().is_empty() {
                    return Ok("window-noop");
                }
                let ok = Command::new("tine")
                    .args(["focus", name.trim()])
                    .status()
                    .is_ok_and(|s| s.success());
                if ok {
                    Ok("window-focus")
                } else {
                    Err(format!("window not found: {name}"))
                }
            }
            _ => Err(format!("bad_command: unsupported window action {action}")),
        }
    }

    fn post(
        &mut self,
        events: &[PlannedEvent],
        mode: Mode,
        _target: Option<TargetBinding>,
    ) -> Result<&'static str, String> {
        if mode.posts_nothing() {
            return Err("bad_command: input refused in dry-run/guide mode".into());
        }
        let mut pending_keys: Vec<String> = Vec::new();
        let mut pending_down_pos: Option<(f64, f64, Button)> = None;

        for ev in events {
            self.held.apply(ev);
            match ev {
                PlannedEvent::MouseMove { x, y } => {
                    self.cursor = (*x, *y);
                    if pending_down_pos.is_none() {
                        self.do_move(*x, *y);
                    }
                }
                PlannedEvent::MouseDown { button } => {
                    pending_down_pos = Some((self.cursor.0, self.cursor.1, *button));
                }
                PlannedEvent::MouseUp { button } => {
                    if let Some((sx, sy, btn)) = pending_down_pos.take() {
                        let dx = (self.cursor.0 - sx).abs();
                        let dy = (self.cursor.1 - sy).abs();
                        if dx > 6.0 || dy > 6.0 {
                            let ok = self.send_tine_sock(&json!({
                                "action": "drag",
                                "x1": sx.round() as i64,
                                "y1": sy.round() as i64,
                                "x2": self.cursor.0.round() as i64,
                                "y2": self.cursor.1.round() as i64,
                                "button": Self::button_name(btn),
                            }));
                            if !ok {
                                self.do_click(self.cursor.0, self.cursor.1, *button)?;
                            }
                        } else {
                            self.do_click(sx, sy, btn)?;
                        }
                    } else {
                        self.do_click(self.cursor.0, self.cursor.1, *button)?;
                    }
                }
                PlannedEvent::Scroll { dx: _, dy } => {
                    let count = dy.abs().clamp(1, 10);
                    let btn = if *dy > 0 { "4" } else { "5" };
                    let _ = Command::new("xdotool")
                        .args(["click", "--repeat", &count.to_string(), btn])
                        .status();
                }
                PlannedEvent::KeyDown { key } => {
                    pending_keys.push(key.clone());
                }
                PlannedEvent::KeyUp { key } => {
                    if !pending_keys.is_empty() {
                        let combo = std::mem::take(&mut pending_keys);
                        self.do_key_combo(&combo)?;
                    } else {
                        self.do_key_combo(std::slice::from_ref(key))?;
                    }
                }
                PlannedEvent::Unicode { text } => {
                    self.do_unicode(text)?;
                }
                PlannedEvent::Sleep { ms } => {
                    thread::sleep(Duration::from_millis(*ms));
                }
            }
        }
        Ok("linux-tine-uinput")
    }

    fn clipboard_count(&mut self) -> Option<u32> {
        let out = Command::new("wl-paste").arg("-n").output().ok()?;
        if !out.status.success() {
            return None;
        }
        let mut hasher = DefaultHasher::new();
        out.stdout.hash(&mut hasher);
        Some(hasher.finish() as u32)
    }

    fn held(&self) -> Vec<String> {
        self.held.names()
    }

    fn release_all(&mut self) -> Result<Vec<String>, String> {
        let names = self.held.names();
        self.held = Held::default();
        Ok(names)
    }

    fn let_go(&mut self) -> Result<Vec<String>, String> {
        self.release_all()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_input_in_dry_run_and_guide_modes() {
        let mut inp = LinuxInput::new();
        let evs = [PlannedEvent::Unicode { text: "hi".into() }];
        assert!(inp.post(&evs, Mode::DryRun, None).is_err());
        assert!(inp.post(&evs, Mode::Guide, None).is_err());
    }

    #[test]
    fn releases_tracked_held_keys() {
        let mut inp = LinuxInput::new();
        inp.held.apply(&PlannedEvent::KeyDown { key: "control".into() });
        assert!(!inp.held().is_empty());
        let released = inp.release_all().unwrap();
        assert_eq!(released, vec!["control"]);
        assert!(inp.held().is_empty());
    }
}
