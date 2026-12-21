//! Jobs the Windows shell does itself, asked for through its own interfaces
//! instead of clicks: show the desktop, put every window back, sort an open
//! folder, and read what is on the taskbar. Each runs on a thread of its
//! own with a time limit, so a busy Explorer never holds the session.

use std::time::Duration;

use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Storage::EnhancedStorage::{PKEY_DateModified, PKEY_ItemNameDisplay, PKEY_ItemTypeText, PKEY_Size};
use windows::Win32::System::Com::{
    CLSCTX_ALL, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, IServiceProvider,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, TreeScope_Descendants, UIA_ButtonControlTypeId, UIA_ControlTypePropertyId,
};
use windows::Win32::UI::Shell::{
    IFolderView2, IShellBrowser, IShellDispatch, IShellWindows, IWebBrowser2, SID_STopLevelBrowser, SORT_ASCENDING,
    SORT_DESCENDING, SORTCOLUMN, Shell, ShellWindows,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, IsWindowVisible};
use windows::core::{Interface, w};

use crate::launch::WindowAction;

const WAIT: Duration = Duration::from_secs(3);

/// Run `job` on its own thread with a COM apartment; None when it takes too
/// long (it goes on alone and its answer is dropped).
fn with_shell<T: Send + 'static>(job: impl FnOnce() -> windows::core::Result<T> + Send + 'static) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        // SAFETY: a COM apartment for this new thread, once.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let _ = tx.send(job());
    });
    rx.recv_timeout(WAIT).ok()?.ok()
}

/// Minimize every window, or put back what that minimized.
pub fn all_windows(back: bool) -> bool {
    with_shell(move || {
        // SAFETY: documented calls on the shell's automation object.
        unsafe {
            let shell: IShellDispatch = CoCreateInstance(&Shell, None, CLSCTX_ALL)?;
            if back {
                shell.UndoMinimizeALL()
            } else {
                shell.MinimizeAll()
            }
        }
    })
    .is_some()
}

fn column(action: WindowAction) -> Option<SORTCOLUMN> {
    let (propkey, direction): (PROPERTYKEY, _) = match action {
        WindowAction::SortDate => (PKEY_DateModified, SORT_DESCENDING),
        WindowAction::SortSize => (PKEY_Size, SORT_DESCENDING),
        WindowAction::SortName => (PKEY_ItemNameDisplay, SORT_ASCENDING),
        WindowAction::SortType => (PKEY_ItemTypeText, SORT_ASCENDING),
        _ => return None,
    };
    Some(SORTCOLUMN { propkey, direction })
}

/// Sort the folder shown in the File Explorer window `hwnd`; true once the
/// folder itself says it is sorted that way.
pub fn sort(hwnd: isize, action: WindowAction) -> bool {
    let Some(by) = column(action) else { return false };
    with_shell(move || {
        // SAFETY: documented shell interfaces; every one is released when dropped.
        unsafe {
            let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
            for i in 0..windows.Count()? {
                let Ok(item) = windows.Item(&VARIANT::from(i)) else {
                    continue;
                };
                let Ok(browser) = item.cast::<IWebBrowser2>() else {
                    continue;
                };
                if browser.HWND().map(|h| h.0).unwrap_or(0) != hwnd {
                    continue;
                }
                let top: IShellBrowser = item.cast::<IServiceProvider>()?.QueryService(&SID_STopLevelBrowser)?;
                let view = top.QueryActiveShellView()?;
                // Tabs share one window: only the one that shows counts.
                if !IsWindowVisible(view.GetWindow()?).as_bool() {
                    continue;
                }
                let view: IFolderView2 = view.cast()?;
                view.SetSortColumns(&[by])?;
                let mut now = [SORTCOLUMN::default()];
                view.GetSortColumns(&mut now)?;
                return Ok(now[0] == by);
            }
        }
        Ok(false)
    })
    .unwrap_or(false)
}

/// The names on the taskbar's buttons (pinned and running apps), read from
/// its UI Automation tree: what "the one on the taskbar" can mean.
pub fn taskbar() -> Vec<String> {
    with_shell(|| {
        let mut names = Vec::new();
        // SAFETY: read-only UI Automation calls on the taskbar's window.
        unsafe {
            let bar = FindWindowW(w!("Shell_TrayWnd"), None)?;
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let buttons =
                uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ButtonControlTypeId.0))?;
            let found = uia.ElementFromHandle(bar)?.FindAll(TreeScope_Descendants, &buttons)?;
            for i in 0..found.Length()?.min(60) {
                let name = found.GetElement(i)?.CurrentName()?.to_string();
                if !name.trim().is_empty() && !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        Ok(names)
    })
    .unwrap_or_default()
}
