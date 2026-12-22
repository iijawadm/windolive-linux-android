//! The user's files, moved and copied by Windows itself. A person says "put
//! this file on the desktop"; dragging it there with the mouse lands wherever
//! the mouse is let go, and nothing says whether it arrived. Here the files
//! selected in the folder in front go to one of the user's own folders with
//! the shell's file operation: a file already there is never replaced, Ctrl+Z
//! takes it back, and what arrived is looked at afterwards.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
use windows::Win32::UI::Shell::{
    FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOCONFIRMMKDIR, FOF_NOERRORUI, FOF_RENAMEONCOLLISION, FileOperation,
    IFileOperation, IShellItem, IShellItemArray, SHCreateItemFromParsingName, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI,
    SHERB_NOSOUND, SHEmptyRecycleBinW, SHQUERYRBINFO, SHQueryRecycleBinW, SIGDN_FILESYSPATH, SVGIO_ALLVIEW,
    SVGIO_SELECTION,
};
use windows::core::{HSTRING, PCWSTR};

use super::shell;
use crate::launch;

/// Looking at a selection.
const LOOK: Duration = Duration::from_secs(4);
/// A large file to another disk takes a while; Windows shows its progress.
const WORK: Duration = Duration::from_secs(40);

/// The files in `items`, by their full path. Things that are no files (This
/// PC, a phone's pictures) have none and are refused with the rest.
fn paths(items: &IShellItemArray) -> windows::core::Result<Vec<PathBuf>> {
    // SAFETY: documented calls; each name is copied, then freed once.
    unsafe {
        (0..items.GetCount()?)
            .map(|i| {
                let name = items.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?;
                let path = PathBuf::from(name.to_hstring().to_os_string());
                CoTaskMemFree(Some(name.0 as _));
                Ok(path)
            })
            .collect()
    }
}

/// What is selected in the folder in front (or on the desktop, when that is
/// in front, or no folder is open), and how many things that folder shows.
struct Selected {
    items: Option<IShellItemArray>,
    paths: Vec<PathBuf>,
    shown: i32,
}

fn selected() -> windows::core::Result<Selected> {
    let view = shell::front_folder()?;
    // SAFETY: a live view; false: nothing selected is not the folder itself.
    let (shown, items) = unsafe {
        // Counted first: with nothing selected, Explorer answers GetSelection
        // with "element not found", which reads like a failure.
        let any = view.ItemCount(SVGIO_SELECTION)? > 0;
        (
            view.ItemCount(SVGIO_ALLVIEW)?,
            any.then(|| view.GetSelection(false)).transpose()?,
        )
    };
    let paths = items.as_ref().map(paths).transpose()?.unwrap_or_default();
    Ok(Selected { items, paths, shown })
}

/// The files that are selected. A folder that could not be read is said to
/// be that, never "nothing is selected".
fn picked() -> Result<Vec<PathBuf>, String> {
    match shell::with_shell_for(LOOK, || Ok(selected().map(|s| (s.paths, s.shown)))) {
        None => Err("files_look: File Explorer did not answer in time".into()),
        Some(Err(e)) => Err(format!("files_look: the folder in front could not be read ({e})")),
        // Explorer goes on listing a file for a moment after it was moved away:
        // one that is gone is not selected.
        Some(Ok((paths, shown))) if !paths.iter().any(|p| p.exists()) => Err(format!(
            "files_none: no file is selected in the folder in front ({} in it)",
            shown
        )),
        Some(Ok((paths, _))) => Ok(paths),
    }
}

/// What the last move or copy put where, for "where is it?".
static LAST: Mutex<Option<PathBuf>> = Mutex::new(None);

fn place(name: &str) -> Result<PathBuf, String> {
    let folder = launch::folder(&crate::names::normalize(name))
        .ok_or("files_place: files go to Desktop, Downloads, Documents, Pictures, Music or Videos")?;
    Ok(PathBuf::from(super::launch::known_folder(folder)?.to_os_string()))
}

fn remember(p: Option<PathBuf>) {
    if let (Some(p), Ok(mut last)) = (p.filter(|p| p.exists()), LAST.lock()) {
        *last = Some(p);
    }
}

/// `window show_moved`: the folder the files went to, with the file selected.
pub fn show_moved() -> Result<&'static str, String> {
    let last = LAST.lock().ok().and_then(|l| l.clone()).filter(|p| p.exists());
    let last = last.ok_or("files_missing: nothing was moved, or it is not there any more")?;
    if shell::reveal(&last) {
        Ok("files-shown")
    } else {
        Err("files_look: File Explorer did not open the folder".into())
    }
}

/// `window move_files "Desktop/NAME > Downloads"`: the one thing in that
/// folder with that name, whatever is selected or in front. Nothing is moved
/// when nothing has the name, or several have.
fn send_named(what: &str, to: &str, copy: bool) -> Result<&'static str, String> {
    let (from, name) = what
        .split_once('/')
        .ok_or("files_place: say which folder it is in: \"Desktop/NAME > Downloads\"")?;
    let (from, dest) = (place(from)?, place(to)?);
    if from == dest {
        return Err("files_same: it is in that folder already".into());
    }
    let look = |dir: &Path| -> Vec<String> {
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect()
    };
    let found = crate::names::file(name, &look(&from)).map_err(|n| match n {
        0 if crate::names::file(name, &look(&dest)).is_ok() => {
            "files_same: it is not there any more, and it is in the other folder already".to_string()
        }
        0 => "files_missing: nothing in that folder has that name".to_string(),
        n => format!("files_choose: {n} things in that folder have that name"),
    });
    let file = match found {
        Ok(f) => f,
        Err(e) => {
            if e.starts_with("files_same")
                && let Ok(there) = crate::names::file(name, &look(&dest))
            {
                remember(Some(dest.join(there)));
            }
            return Err(e);
        }
    };
    let source = from.join(&file);
    let before = look(&dest);
    let (item, folder) = (HSTRING::from(source.as_os_str()), HSTRING::from(dest.as_os_str()));
    let done = shell::with_shell_for(WORK, move || {
        // SAFETY: documented shell interfaces, released when dropped.
        unsafe {
            let item: IShellItem = SHCreateItemFromParsingName(&item, None)?;
            let folder: IShellItem = SHCreateItemFromParsingName(&folder, None)?;
            let work: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            work.SetOperationFlags(
                FOF_ALLOWUNDO | FOF_RENAMEONCOLLISION | FOF_NOCONFIRMATION | FOF_NOCONFIRMMKDIR | FOF_NOERRORUI,
            )?;
            if copy {
                work.CopyItem(&item, &folder, PCWSTR::null(), None)?;
            } else {
                work.MoveItem(&item, &folder, PCWSTR::null(), None)?;
            }
            work.PerformOperations()?;
            Ok(!work.GetAnyOperationsAborted()?.as_bool())
        }
    });
    // A taken name got another one: what is new there is what arrived.
    let new = look(&dest).into_iter().find(|n| !before.contains(n));
    match (done, new) {
        (Some(true), Some(new)) if copy || !source.exists() => {
            remember(Some(dest.join(new)));
            Ok(if copy { "files-copy" } else { "files-move" })
        }
        _ => Err("files_failed: Windows did not finish it (the file may be open, large or protected)".into()),
    }
}

/// `window move_files "desktop"` and `window copy_files "desktop"`.
pub fn send(to: &str, copy: bool) -> Result<&'static str, String> {
    if let Some((what, to)) = to.rsplit_once(" > ") {
        return send_named(what.trim(), to.trim(), copy);
    }
    let dest = place(to)?;
    let picked = picked()?;
    if !copy && picked.iter().all(|p| p.parent() == Some(dest.as_path())) {
        return Err("files_same: it is in that folder already".into());
    }
    let (want, folder) = (picked.clone(), HSTRING::from(dest.as_os_str()));
    let done = shell::with_shell_for(WORK, move || {
        let now = selected()?;
        let Some(items) = now.items.filter(|_| now.paths == want) else {
            return Ok(false); // the selection changed in between: not these
        };
        // SAFETY: documented shell interfaces, released when dropped.
        unsafe {
            let folder: IShellItem = SHCreateItemFromParsingName(&folder, None)?;
            let work: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            // A name that is taken gets another one ("a (2).txt"), so "yes to
            // all" never replaces anything.
            work.SetOperationFlags(
                FOF_ALLOWUNDO | FOF_RENAMEONCOLLISION | FOF_NOCONFIRMATION | FOF_NOCONFIRMMKDIR | FOF_NOERRORUI,
            )?;
            if copy {
                work.CopyItems(&items, &folder)?;
            } else {
                work.MoveItems(&items, &folder)?;
            }
            work.PerformOperations()?;
            Ok(!work.GetAnyOperationsAborted()?.as_bool())
        }
    });
    let there = |p: &Path| p.file_name().is_some_and(|n| dest.join(n).exists());
    match done {
        Some(true)
            if picked
                .iter()
                .all(|p| there(p) && (copy || !p.exists() || p.parent() == Some(&dest))) =>
        {
            remember(picked[0].file_name().map(|n| dest.join(n)));
            Ok(if copy { "files-copy" } else { "files-move" })
        }
        _ => Err("files_failed: Windows did not finish it (the file may be open, large or protected)".into()),
    }
}

/// How many things are in the Recycle Bin.
pub fn in_bin() -> Option<i64> {
    let mut info = SHQUERYRBINFO {
        cbSize: size_of::<SHQUERYRBINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: a valid out structure with its size set; every drive.
    unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut info) }.ok()?;
    Some(info.i64NumItems)
}

/// Empty the Recycle Bin. The user was asked, once, before this line ran.
pub fn empty_bin() -> Result<&'static str, String> {
    if in_bin() == Some(0) {
        return Ok("bin-was-empty");
    }
    let quiet = SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND;
    // SAFETY: no window, every drive.
    let _ = shell::with_shell_for(WORK, move || unsafe { SHEmptyRecycleBinW(None, PCWSTR::null(), quiet) });
    if in_bin() == Some(0) {
        Ok("bin-empty")
    } else {
        Err("bin: Windows did not empty the Recycle Bin".into())
    }
}
