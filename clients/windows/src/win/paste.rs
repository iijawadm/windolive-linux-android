//! Typed text as one paste (0.9.17, his choice on the card).
//!
//! Keys sent one after another reach the app through a queue, and Windows 11
//! Notepad on a busy PC read some as a later one: 15 ms between them
//! (`keys::TYPE_GAP_MS`) and waiting for the window to answer (0.9.13) both
//! depend on how fast the app is, and both failed on the owner's laptop. A
//! paste hands the text over whole, so there is no order to lose.
//!
//! The clipboard is the person's: what it held is read first and put back
//! after the paste, and the pasted text is marked so that Windows keeps it
//! out of the clipboard history (Win+V) and off the cloud clipboard. When
//! what it held cannot be kept whole, nothing is pasted and the text is
//! typed with keys as before.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, OpenClipboard, RegisterClipboardFormatW,
    SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::core::{PCWSTR, w};

use crate::keys::{CF_UNICODETEXT, KEEP_MOST, keeps_format};

/// What the clipboard held: each format with its bytes.
pub struct Kept(Vec<(u32, Vec<u8>)>);

impl Kept {
    /// The plain text among what was held, if there is any.
    pub fn text(&self) -> Option<String> {
        let (_, bytes) = self.0.iter().find(|(format, _)| *format == CF_UNICODETEXT)?;
        let units: Vec<u16> = bytes
            .as_chunks()
            .0
            .iter()
            .map(|b| u16::from_le_bytes(*b))
            .take_while(|&u| u != 0)
            .collect();
        Some(String::from_utf16_lossy(&units))
    }
}

/// The clipboard, open; closed when dropped.
struct Open;

impl Open {
    /// Another program may hold it for a moment: tried for a fifth of a second.
    fn new() -> Option<Open> {
        for _ in 0..10 {
            // SAFETY: no owner window; closed by Drop.
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Some(Open);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        None
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: this thread opened it.
        let _ = unsafe { CloseClipboard() };
    }
}

/// Everything on the clipboard now. None: it cannot be opened, or it holds
/// more than [`KEEP_MOST`] bytes, or a part of it cannot be copied; the
/// caller then leaves the clipboard alone.
pub fn keep() -> Option<Kept> {
    let _open = Open::new()?;
    let mut out = Vec::new();
    let mut total = 0usize;
    let mut format = 0u32;
    loop {
        // SAFETY: the clipboard is open; 0 ends the list.
        format = unsafe { EnumClipboardFormats(format) };
        if format == 0 {
            break;
        }
        if !keeps_format(format) {
            continue; // a handle Windows makes again from another format (a bitmap from its DIB)
        }
        // SAFETY: the clipboard is open; the handle is the clipboard's and is
        // only read, locked for the copy and unlocked again.
        unsafe {
            let handle = GetClipboardData(format).ok()?;
            let mem = HGLOBAL(handle.0);
            let size = GlobalSize(mem);
            total += size;
            if total > KEEP_MOST {
                return None;
            }
            let p = GlobalLock(mem) as *const u8;
            if p.is_null() {
                return None;
            }
            out.push((format, std::slice::from_raw_parts(p, size).to_vec()));
            let _ = GlobalUnlock(mem);
        }
    }
    Some(Kept(out))
}

/// Replaces what the clipboard holds with `formats`. False: it was not set.
fn set(formats: &[(u32, Vec<u8>)]) -> bool {
    let Some(_open) = Open::new() else {
        return false;
    };
    // SAFETY: the clipboard is open. Each block is allocated here, filled
    // and handed to the clipboard, which owns it once SetClipboardData
    // succeeds; one it refuses is freed.
    unsafe {
        if EmptyClipboard().is_err() {
            return false;
        }
        let mut ok = true;
        for (format, bytes) in formats {
            let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)) else {
                ok = false;
                continue;
            };
            let p = GlobalLock(mem) as *mut u8;
            if p.is_null() {
                let _ = GlobalFree(Some(mem));
                ok = false;
                continue;
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
            let _ = GlobalUnlock(mem);
            if SetClipboardData(*format, Some(HANDLE(mem.0))).is_err() {
                let _ = GlobalFree(Some(mem));
                ok = false;
            }
        }
        ok
    }
}

/// Puts `text` on the clipboard for one paste, marked as not to be kept:
/// the three formats Windows' clipboard history and cloud sync look for.
pub fn put(text: &str) -> bool {
    let units: Vec<u8> = text
        .encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect();
    let no = 0u32.to_le_bytes().to_vec();
    // SAFETY: constant, null-terminated names.
    let named = |name: PCWSTR| unsafe { RegisterClipboardFormatW(name) };
    let mut formats = vec![(CF_UNICODETEXT, units)];
    for name in [
        w!("ExcludeClipboardContentFromMonitorProcessing"),
        w!("CanIncludeInClipboardHistory"),
        w!("CanUploadToCloudClipboard"),
    ] {
        match named(name) {
            0 => return false, // without the marks the text would be kept: not pasted at all
            format => formats.push((format, no.clone())),
        }
    }
    set(&formats)
}

/// Puts back what the clipboard held.
pub fn restore(kept: &Kept) -> bool {
    set(&kept.0)
}

/// How long an app whose field can be read is waited for to show the paste,
/// and how long one whose field cannot be read is given.
const SHOWN_MOST: Duration = Duration::from_secs(3);
const UNREAD_WAIT: Duration = Duration::from_millis(700);

/// Waits until the app has taken the paste, so that the person's own
/// clipboard is not put back under it: the focused field's text is no longer
/// what it was `before`. A field that cannot be read (None) is given
/// [`UNREAD_WAIT`]. Whether the text is right is checked by the caller
/// afterwards, as for typed keys.
pub fn taken(before: Option<&str>) {
    let Some(before) = before else {
        std::thread::sleep(UNREAD_WAIT);
        return;
    };
    let began = Instant::now();
    while began.elapsed() < SHOWN_MOST {
        std::thread::sleep(Duration::from_millis(30));
        match super::ax::focused_text() {
            Some(now) if now == before => {}
            _ => break,
        }
    }
    // The field shows it; the app's own read of the clipboard is over.
    std::thread::sleep(Duration::from_millis(30));
}
