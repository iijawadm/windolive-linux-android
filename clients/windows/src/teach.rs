//! Teach mode: the person does a job once while Windolive watches; their
//! clicks, typing and keys become command lines Live can follow next time
//! (`windolive memory learn`). Pure: `crate::win::teach` records the events.
//!
//! What is never kept: anything typed in a password field (the field is
//! still clicked, and the step says the person types the password there),
//! Windolive's own windows, and the Esc presses that end the recording.

/// One thing the person did.
#[derive(Debug, Clone, PartialEq)]
pub enum Ev {
    /// A left click on the element under the pointer: its UI Automation
    /// name and control type ("Send", "button"), the app in front.
    Click {
        name: String,
        kind: String,
        app: String,
        password: bool,
        double: bool,
    },
    /// A typed character (after the keyboard layout: Arabic works).
    Char(char),
    /// A key that is not text, with the modifiers held ("ctrl", "shift"...).
    Key { name: String, mods: Vec<&'static str> },
    /// The wheel over an element; `dy` positive is down, in notches.
    Scroll { name: String, kind: String, dy: i32 },
}

/// The most steps one recording keeps (memory keeps 12 per way: the last ones).
pub const MAX_STEPS: usize = 40;
const MAX_TEXT: usize = 200;

fn quote(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// How the element is named in a step: `"Send button"`, `"Search box"`.
/// An element with no name is described by its kind and app.
fn target(name: &str, kind: &str, app: &str) -> String {
    let name: String = name
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(60)
        .collect();
    let kind = kind.trim().to_lowercase();
    let t = match (name.is_empty(), kind.is_empty()) {
        (false, false) if !name.to_lowercase().ends_with(&kind) => format!("{name} {kind}"),
        (false, _) => name,
        (true, false) if !app.is_empty() => format!("{kind} in {app}"),
        (true, false) => kind,
        (true, true) => format!("the spot clicked in {app}"),
    };
    quote(&t)
}

/// The command lines for a recording, in order. Clicks become
/// `click @"target"` (UI Automation names, never coordinates: windows move),
/// a switch to another app becomes `open "App"`, runs of characters become one
/// `type "..."`, other keys `press ...`.
pub fn steps(events: &[Ev]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut text = String::new();
    let mut secret = false; // typing goes into a password field
    let mut app_now = String::new();
    let flush = |out: &mut Vec<String>, text: &mut String, secret: bool| {
        if !text.is_empty() {
            if !secret {
                let t: String = text.chars().take(MAX_TEXT).collect();
                out.push(format!("type \"{}\"", quote(&t)));
            }
            text.clear();
        }
    };
    for e in events {
        match e {
            Ev::Click {
                name,
                kind,
                app,
                password,
                double,
            } => {
                flush(&mut out, &mut text, secret);
                if !app.is_empty() && !app_now.is_empty() && !app.eq_ignore_ascii_case(&app_now) {
                    out.push(format!("open \"{}\"", quote(app)));
                }
                if !app.is_empty() {
                    app_now = app.clone();
                }
                let verb = if *double { "double" } else { "click" };
                let line = format!("{verb} @\"{}\"", target(name, kind, app));
                // Two quick clicks on the same thing: one double click.
                if *double && out.last().is_some_and(|l| l == &line.replacen("double", "click", 1)) {
                    out.pop();
                }
                out.push(line);
                secret = *password;
                if *password {
                    out.push("say \"Type your password here, then say continue\"".into());
                }
            }
            Ev::Char(c) => {
                if !c.is_control() {
                    text.push(*c);
                }
            }
            Ev::Key { name, mods } => {
                let shortcut = mods.iter().any(|m| *m != "shift");
                if name == "backspace" && !shortcut && !text.is_empty() {
                    text.pop();
                    continue;
                }
                flush(&mut out, &mut text, secret);
                let mut keys: Vec<&str> = mods.to_vec();
                keys.push(name);
                out.push(format!("press {}", keys.join("+")));
                if name == "return" || name == "tab" {
                    secret = false;
                }
            }
            Ev::Scroll { name, kind, dy } => {
                flush(&mut out, &mut text, secret);
                let t = target(name, kind, &app_now);
                let prefix = format!("scroll @\"{t}\" 0 ");
                // Wheel notches in a row on the same element: one scroll.
                if let Some(last) = out.last_mut()
                    && let Some(n) = last.strip_prefix(&prefix).and_then(|n| n.parse::<i32>().ok())
                {
                    *last = format!("{prefix}{}", n + dy * 3);
                    continue;
                }
                out.push(format!("{prefix}{}", dy * 3));
            }
        }
    }
    flush(&mut out, &mut text, secret);
    if out.len() > MAX_STEPS {
        out.drain(..out.len() - MAX_STEPS);
    }
    out
}

/// The name of a non-text key for `press`, or None for keys that only
/// modify (shift, ctrl...) or that the recording ignores.
pub fn key_name(vk: u32) -> Option<&'static str> {
    Some(match vk {
        0x08 => "backspace",
        0x09 => "tab",
        0x0D => "return",
        0x1B => "escape",
        0x21 => "pageup",
        0x22 => "pagedown",
        0x23 => "end",
        0x24 => "home",
        0x25 => "left",
        0x26 => "up",
        0x27 => "right",
        0x28 => "down",
        0x2E => "delete",
        0x70..=0x7B => [
            "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12",
        ][(vk - 0x70) as usize],
        _ => return None,
    })
}

/// A letter or digit key pressed with ctrl or alt: `press ctrl+c`.
pub fn shortcut_char(vk: u32) -> Option<char> {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(vk).map(|c| c.to_ascii_lowercase()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn click(name: &str, kind: &str, app: &str) -> Ev {
        Ev::Click {
            name: name.into(),
            kind: kind.into(),
            app: app.into(),
            password: false,
            double: false,
        }
    }
    fn chars(s: &str) -> Vec<Ev> {
        s.chars().map(Ev::Char).collect()
    }
    fn key(name: &str, mods: &[&'static str]) -> Ev {
        Ev::Key {
            name: name.into(),
            mods: mods.to_vec(),
        }
    }

    #[test]
    fn a_search_becomes_click_type_press() {
        let mut ev = vec![click("Search", "edit", "Chrome")];
        ev.extend(chars("windolive\"s"));
        ev.push(key("backspace", &[]));
        ev.push(key("backspace", &[]));
        ev.push(key("return", &[]));
        ev.push(click("", "button", "Chrome"));
        ev.push(click("Mail", "list item", "Outlook"));
        ev.push(key("c", &["ctrl"]));
        assert_eq!(
            steps(&ev),
            vec![
                "click @\"Search edit\"",
                "type \"windolive\"",
                "press return",
                "click @\"button in Chrome\"",
                "open \"Outlook\"",
                "click @\"Mail list item\"",
                "press ctrl+c",
            ]
        );
    }

    #[test]
    fn passwords_are_never_kept() {
        let mut ev = vec![Ev::Click {
            name: "Password".into(),
            kind: "edit".into(),
            app: "Edge".into(),
            password: true,
            double: false,
        }];
        ev.extend(chars("hunter2"));
        ev.push(key("return", &[]));
        ev.extend(chars("after"));
        let s = steps(&ev);
        assert!(s.iter().all(|l| !l.contains("hunter2")), "{s:?}");
        assert_eq!(s.last().unwrap(), "type \"after\"");
        assert!(s.iter().any(|l| l.starts_with("say ")));
    }

    #[test]
    fn scrolls_merge_and_double_clicks_replace_the_click() {
        let ev = vec![
            Ev::Scroll {
                name: "Results".into(),
                kind: "list".into(),
                dy: 1,
            },
            Ev::Scroll {
                name: "Results".into(),
                kind: "list".into(),
                dy: 2,
            },
            click("Report.xlsx", "list item", "Explorer"),
            Ev::Click {
                name: "Report.xlsx".into(),
                kind: "list item".into(),
                app: "Explorer".into(),
                password: false,
                double: true,
            },
        ];
        assert_eq!(
            steps(&ev),
            vec!["scroll @\"Results list\" 0 9", "double @\"Report.xlsx list item\""]
        );
    }

    #[test]
    fn keys_and_caps() {
        assert_eq!(key_name(0x0D), Some("return"));
        assert_eq!(key_name(0x10), None); // shift
        assert_eq!(shortcut_char(0x43), Some('c'));
        let ev: Vec<Ev> = (0..60).map(|i| click(&format!("b{i}"), "button", "A")).collect();
        let s = steps(&ev);
        assert_eq!(s.len(), MAX_STEPS);
        assert_eq!(s.last().unwrap(), "click @\"b59 button\"");
    }
}
