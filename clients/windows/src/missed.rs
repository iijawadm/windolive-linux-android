//! "ما فهمني": requests Windolive got wrong, kept on this PC only.
//!
//! One press on the bar writes down the last request and what was done for
//! it, in words. Text that was typed into an app is left out, no picture is
//! kept, and nothing is ever sent: the person copies the report themselves
//! if they want to show it to someone.

use std::path::Path;

use crate::cmdlog::{Entry, Kind};

/// Requests kept; the oldest go first.
pub const KEEP: usize = 50;
const GAP: &str = "\r\n\r\n";

/// The last request in the command log and everything done for it. None
/// when nothing was asked yet.
pub fn last_request(entries: &[Entry], arabic: bool) -> Option<String> {
    let task = entries.iter().rposition(|e| e.kind == Kind::Task);
    let you = entries.iter().rposition(|e| e.kind == Kind::You);
    // In a conversation the words said come before the task made of them.
    let from = match (you, task) {
        (Some(y), Some(t)) if y < t => entries[..t].iter().rposition(|e| e.kind == Kind::You).unwrap_or(t),
        (Some(y), _) => y,
        (None, Some(t)) => t,
        (None, None) => return None,
    };
    let lines: Vec<String> = entries[from..].iter().map(|e| line(e, arabic)).collect();
    Some(lines.join("\r\n"))
}

fn line(e: &Entry, arabic: bool) -> String {
    let text = match e.kind {
        Kind::Step(_) => without_typed(&e.text),
        _ => e.text.clone(),
    };
    format!("{}   {}{}", e.at, crate::cmdlog::lead(&e.kind, arabic), text)
}

/// A step without the text it typed (it may be a message or a password).
fn without_typed(step: &str) -> String {
    for lead in ["كتابة: ", "Type "] {
        if let Some(t) = step.strip_prefix(lead) {
            return format!("{lead}({})", t.chars().count());
        }
    }
    step.to_string()
}

fn split(all: &str) -> Vec<&str> {
    all.split(GAP).map(str::trim).filter(|b| !b.is_empty()).collect()
}

pub fn count(all: &str) -> usize {
    split(all).len()
}

/// `all` with `one` added under `day`, the oldest dropped past [`KEEP`].
/// The same request twice in a row is kept once.
pub fn added(all: &str, day: &str, one: &str) -> String {
    let block = format!("[{day}]\r\n{one}");
    let mut blocks = split(all);
    if blocks.last() != Some(&block.trim()) {
        blocks.push(block.trim());
    }
    let from = blocks.len().saturating_sub(KEEP);
    blocks[from..].join(GAP)
}

/// What the person copies: the version, then the requests.
pub fn report(all: &str, version: &str, model: &str) -> String {
    format!("Windolive {version}, {model}{GAP}{}\r\n", split(all).join(GAP))
}

/// Where "Send to the developer" goes. Empty: not decided yet, and the menu
/// does not offer it.
pub const DEVELOPER: &str = "";
/// Mail apps and Windows cut or refuse longer addresses.
const MAX_LINK: usize = 1900;

/// The link that opens the person's own mail app with the requests written
/// in. A long report does not fit in a link: it is on the clipboard, and the
/// message says to paste it. Nothing is sent until they press Send.
pub fn mail(to: &str, version: &str, report: &str, paste_here: &str) -> String {
    let subject = encoded(&format!("Windolive {version}"));
    let link = |body: &str| format!("mailto:{to}?subject={subject}&body={}", encoded(body));
    let whole = link(report);
    if whole.len() <= MAX_LINK {
        whole
    } else {
        link(paste_here)
    }
}

fn encoded(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

pub fn save(path: &Path, day: &str, one: &str) -> Result<usize, String> {
    let all = added(&read(path), day, one);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(path, &all).map_err(|e| format!("The request could not be saved: {e}"))?;
    Ok(count(&all))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cmdlog::Log;

    fn log(lines: &[&str]) -> Log {
        let mut l = Log::default();
        for x in lines {
            l.push(x, "10:00:00", true);
        }
        l
    }

    #[test]
    fn the_last_request_and_what_was_done_without_typed_text() {
        let l = log(&[
            "you: افتح المفكرة",
            "task: افتح المفكرة",
            "step 1: open notepad (done)",
            "you: اكتب لأحمد",
            "task: اكتب لأحمد مرحبا",
            "step 1: type my secret (done)",
            "say: كتبتها",
        ]);
        let one = last_request(&l.entries(), true).unwrap();
        assert!(one.contains("اكتب لأحمد") && one.contains("كتبتها"), "{one}");
        assert!(!one.contains("secret") && one.contains("كتابة: (9)"), "{one}");
        assert!(!one.contains("المفكرة"), "only the last request: {one}");
        // Typed requests have no "you" line; nothing asked is nothing to keep.
        let one = last_request(&log(&["task: Open Word", "error: x"]).entries(), false).unwrap();
        assert!(one.contains("Open Word"));
        assert_eq!(last_request(&log(&["say: hi"]).entries(), true), None);
    }

    #[test]
    fn the_mail_holds_the_report_or_asks_to_paste_it() {
        let m = mail("dev@example.com", "1.0", "افتح & احذف\r\nb", "paste");
        assert!(
            m.starts_with("mailto:dev@example.com?subject=Windolive%201.0&body=%D8%A7"),
            "{m}"
        );
        assert!(m.ends_with("%0D%0Ab") && m.matches('&').count() == 1, "{m}");
        let m = mail("dev@example.com", "1.0", &"طلب ".repeat(400), "paste here");
        assert!(m.ends_with("body=paste%20here") && m.len() < MAX_LINK);
    }

    #[test]
    fn kept_on_this_pc_and_never_more_than_fifty() {
        let mut all = String::new();
        for i in 0..KEEP + 7 {
            all = added(&all, "2026-01-01", &format!("a{i}\r\nb"));
        }
        assert_eq!(count(&all), KEEP);
        assert!(!all.contains("a6\r") && all.contains("a7\r"));
        assert_eq!(added(&all, "2026-01-01", &format!("a{}\r\nb", KEEP + 6)), all, "once");
        let r = report(&all, "0.9.7", "Gemini");
        assert!(r.starts_with("Windolive 0.9.7, Gemini\r\n\r\n[2026-01-01]"));

        let dir = std::env::temp_dir().join(format!("windolive-missed-{}", std::process::id()));
        let path = dir.join("missed.txt");
        assert_eq!(save(&path, "d", "x"), Ok(1));
        assert_eq!(save(&path, "d", "y"), Ok(2));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
