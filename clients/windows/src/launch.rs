//! `open "..."`: what a name means on Windows, decided without the OS so it
//! is tested on any OS. The Win32 side (`win::launch`) only lists Start menu
//! shortcuts and running windows, and starts or switches to what this picks.
//!
//! Allowed: web and mail links (`https:`, `http:`, `mailto:`), Windows
//! Settings pages (`ms-settings:`), the user's known folders, apps in the
//! Start menu, and a few built-in apps by their System32 name. Never a path,
//! a script, a command line or a shell: `open` cannot run arbitrary code.

/// What `open` will do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launch {
    /// A link the default browser or mail app opens.
    Link(String),
    /// One of the user's folders, opened in File Explorer.
    Folder(KnownFolder),
    /// A running app's window to bring to the front (by its index in the
    /// list the caller gave).
    Switch(usize),
    /// A Start menu shortcut (by its index in the list the caller gave).
    Shortcut(usize),
    /// A built-in app in System32, by file name.
    System(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KnownFolder {
    Downloads,
    Documents,
    Desktop,
    Pictures,
    Music,
    Videos,
}

/// Built-in apps reachable by name even without a shortcut (Windows 11's
/// Notepad and Calculator are Store apps whose System32 stub starts them).
/// No shell, terminal or script host is here on purpose.
const SYSTEM_APPS: [(&[&str], &str); 5] = [
    (&["notepad"], "notepad.exe"),
    (&["calculator", "calc"], "calc.exe"),
    (&["paint", "mspaint"], "mspaint.exe"),
    (&["file explorer", "explorer", "files", "this pc"], "explorer.exe"),
    (&["snipping tool", "snippingtool"], "SnippingTool.exe"),
];

/// Names that never start anything: shells and script hosts.
const REFUSED: [&str; 8] = [
    "cmd",
    "command prompt",
    "powershell",
    "windows powershell",
    "terminal",
    "windows terminal",
    "wscript",
    "regedit",
];

/// Words that mark a shell, script host or system editor, whatever the
/// rest of the name ("PowerShell 7 (x64)", "Developer Command Prompt for
/// VS", "Ubuntu" under WSL is caught by "wsl" and "bash" only if named so).
const RISKY_WORDS: [&str; 14] = [
    "cmd",
    "command prompt",
    "powershell",
    "pwsh",
    "terminal",
    "wscript",
    "cscript",
    "mshta",
    "regedit",
    "registry editor",
    "wsl",
    "bash",
    "git bash",
    "native tools",
];

/// A name that starts or is a shell (see RISKY_WORDS): never opened or
/// switched to, so a misheard request cannot land in a command line.
fn risky(name: &str) -> bool {
    let name = normalize(name);
    RISKY_WORDS.iter().any(|w| {
        name == *w
            || name.starts_with(&format!("{w} "))
            || name.ends_with(&format!(" {w}"))
            || name.contains(&format!(" {w} "))
            || (w.len() >= 5 && name.contains(w))
    })
}

/// Windows Settings pages by name ("wifi settings"): fast commands and the
/// planner open them without a `ms-settings:` link of their own.
const SETTINGS_PAGES: [(&[&str], &str); 10] = [
    (&["wifi settings", "wi fi settings", "wifi"], "ms-settings:network-wifi"),
    (&["bluetooth settings", "bluetooth"], "ms-settings:bluetooth"),
    (&["sound settings", "audio settings"], "ms-settings:sound"),
    (&["display settings", "brightness settings"], "ms-settings:display"),
    (&["windows update", "update settings"], "ms-settings:windowsupdate"),
    (&["network settings", "internet settings"], "ms-settings:network"),
    (&["apps settings", "installed apps"], "ms-settings:appsfeatures"),
    (&["battery settings", "power settings"], "ms-settings:batterysaver"),
    (&["notification settings"], "ms-settings:notifications"),
    (&["microphone settings"], "ms-settings:privacy-microphone"),
];

/// Apps that are often installed from the Microsoft Store (no Start menu
/// shortcut file to find) or not installed at all: their own link scheme,
/// used only when Windows has it registered, else their website. Both are
/// fixed text here, never taken from the request.
const STORE_APPS: [(&[&str], Option<&str>, Option<&str>); 17] = [
    (&["whatsapp"], Some("whatsapp:"), Some("https://web.whatsapp.com")),
    (&["telegram"], Some("tg:"), Some("https://web.telegram.org")),
    (&["spotify"], Some("spotify:"), Some("https://open.spotify.com")),
    (&["discord"], Some("discord:"), Some("https://discord.com/app")),
    (&["steam"], Some("steam:"), Some("https://store.steampowered.com")),
    (
        &["epic games launcher", "epic games"],
        Some("com.epicgames.launcher:"),
        Some("https://store.epicgames.com"),
    ),
    (&["minecraft"], Some("minecraft:"), Some("https://www.minecraft.net")),
    (&["roblox"], None, Some("https://www.roblox.com")),
    (&["capcut"], None, Some("https://www.capcut.com")),
    (&["zoom"], None, Some("https://app.zoom.us")),
    (
        &["microsoft teams", "teams"],
        Some("msteams:"),
        Some("https://teams.microsoft.com"),
    ),
    (&["camera"], Some("microsoft.windows.camera:"), None),
    (&["photos"], Some("ms-photos:"), None),
    (&["clock", "alarms"], Some("ms-clock:"), None),
    (&["microsoft store", "store"], Some("ms-windows-store:"), None),
    (&["xbox"], Some("xbox:"), None),
    (&["microsoft edge", "edge"], Some("microsoft-edge:"), None),
];

/// Office apps not installed: their web versions.
const WEB_ONLY: [(&[&str], &str); 4] = [
    (&["word"], "https://www.office.com/launch/word"),
    (&["excel"], "https://www.office.com/launch/excel"),
    (&["powerpoint"], "https://www.office.com/launch/powerpoint"),
    (&["outlook"], "https://outlook.live.com"),
];

/// Spoken or common names for apps whose shortcut is named differently.
const ALIASES: [(&str, &str); 8] = [
    ("edge", "microsoft edge"),
    ("chrome", "google chrome"),
    ("firefox", "firefox"),
    ("word", "word"),
    ("excel", "excel"),
    ("powerpoint", "powerpoint"),
    ("outlook", "outlook"),
    ("teams", "microsoft teams"),
];

pub const MAX_OPEN_CHARS: usize = 512;

/// Lowercase words only: "Google Chrome.exe" -> "google chrome".
pub fn normalize(name: &str) -> String {
    let lower = name.trim().to_lowercase();
    let lower = lower
        .strip_suffix(".exe")
        .or_else(|| lower.strip_suffix(".lnk"))
        .unwrap_or(&lower);
    lower
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn link(target: &str) -> Option<Result<Launch, String>> {
    let lower = target.to_lowercase();
    let scheme = ["https://", "http://", "mailto:", "ms-settings:"]
        .into_iter()
        .find(|s| lower.starts_with(s))?;
    let ok = target.len() > scheme.len()
        && target.len() <= MAX_OPEN_CHARS
        && !target.chars().any(|c| c.is_whitespace() || c.is_control() || c == '"');
    Some(if ok {
        Ok(Launch::Link(target.to_string()))
    } else {
        Err(format!(
            "bad_command: {scheme} link with spaces or quotes (encode spaces as %20)"
        ))
    })
}

fn folder(name: &str) -> Option<KnownFolder> {
    Some(match name {
        "downloads" | "download" => KnownFolder::Downloads,
        "documents" | "my documents" => KnownFolder::Documents,
        "desktop" => KnownFolder::Desktop,
        "pictures" | "photos folder" => KnownFolder::Pictures,
        "music" => KnownFolder::Music,
        "videos" => KnownFolder::Videos,
        _ => return None,
    })
}

/// How well `want` names `have` (both normalized): 3 exact, 2 every word of
/// `want` starts a word of `have` in order, 1 contained; 0 no match.
fn score(want: &str, have: &str) -> u8 {
    if want == have {
        return 3;
    }
    let words: Vec<&str> = have.split(' ').collect();
    if want.split(' ').all(|w| words.iter().any(|h| h.starts_with(w))) {
        return 2;
    }
    u8::from(want.len() >= 4 && have.contains(want))
}

/// A running window whose title names `want` (switch to it), refused when
/// it is a shell.
fn title_switch(want: &str, running: &[(String, String)]) -> Option<Result<Launch, String>> {
    let i = running
        .iter()
        .position(|(_, title)| want.len() >= 4 && score(want, &normalize(title)) >= 2)?;
    Some(if risky(&running[i].0) || risky(&running[i].1) {
        Err(format!(
            "denied: Windolive does not open {want} (shells and script hosts)"
        ))
    } else {
        Ok(Launch::Switch(i))
    })
}

/// Pick what `open target` does. `running`: names of apps with a window now
/// (their exe stem, e.g. "chrome", and window title); `shortcuts`: Start
/// menu shortcut names. A running app is switched to rather than started
/// again; a weak match is refused rather than starting the wrong app.
pub fn resolve(target: &str, running: &[(String, String)], shortcuts: &[String]) -> Result<Launch, String> {
    resolve_with(target, running, shortcuts, &|_| false)
}

/// `resolve`, also knowing which link schemes Windows has an app for
/// (`registered("whatsapp")`): a Store app opens through its own scheme, an
/// app that is not installed through its website (STORE_APPS, WEB_ONLY).
pub fn resolve_with(
    target: &str,
    running: &[(String, String)],
    shortcuts: &[String],
    registered: &dyn Fn(&str) -> bool,
) -> Result<Launch, String> {
    let target = target.trim();
    if target.is_empty() || target.chars().count() > MAX_OPEN_CHARS {
        return Err("bad_command: open needs an app, folder or link".into());
    }
    if let Some(l) = link(target) {
        return l;
    }
    if target.contains(['\\', '/', ':', '%', '&', '|', '<', '>', '^']) {
        return Err("bad_command: open takes an app or folder name or a link, not a path or command".into());
    }
    let want = normalize(target);
    if want == "settings" || want == "windows settings" {
        return Ok(Launch::Link("ms-settings:".into()));
    }
    if let Some((_, page)) = SETTINGS_PAGES.iter().find(|(names, _)| names.contains(&want.as_str())) {
        return Ok(Launch::Link((*page).into()));
    }
    if REFUSED.contains(&want.as_str()) || risky(&want) {
        return Err(format!(
            "denied: Windolive does not open {target} (shells and script hosts)"
        ));
    }
    if let Some(f) = folder(&want) {
        return Ok(Launch::Folder(f));
    }
    let want = ALIASES
        .iter()
        .find(|(a, _)| *a == want)
        .map_or(want.clone(), |(_, full)| full.to_string());
    // A window already open: switch to it. By exe name first, then title.
    let exe_hit = running.iter().position(|(exe, _)| {
        let exe = normalize(exe);
        exe == want || want.split(' ').any(|w| w.len() >= 4 && exe == w) || score(&want, &exe) == 3
    });
    if let Some(i) = exe_hit {
        return if risky(&running[i].0) || risky(&running[i].1) {
            Err(format!(
                "denied: Windolive does not open {target} (shells and script hosts)"
            ))
        } else {
            Ok(Launch::Switch(i))
        };
    }
    let best = shortcuts
        .iter()
        .enumerate()
        .map(|(i, s)| (score(&want, &normalize(s)), std::cmp::Reverse(s.len()), i))
        .filter(|(s, _, _)| *s >= 2)
        .max();
    if let Some((_, _, i)) = best {
        return if risky(&shortcuts[i]) {
            Err(format!(
                "denied: Windolive does not open {target} (shells and script hosts)"
            ))
        } else {
            Ok(Launch::Shortcut(i))
        };
    }
    if let Some((_, exe)) = SYSTEM_APPS.iter().find(|(names, _)| names.contains(&want.as_str())) {
        return Ok(Launch::System(exe));
    }
    if let Some((_, scheme, web)) = STORE_APPS.iter().find(|(names, _, _)| names.contains(&want.as_str())) {
        if let Some(scheme) = scheme.filter(|s| registered(s.trim_end_matches(':'))) {
            return Ok(Launch::Link(scheme.into()));
        }
        // A window of it is open (a Store app runs under another exe name).
        if let Some(i) = title_switch(&want, running) {
            return i;
        }
        if let Some(web) = web {
            return Ok(Launch::Link((*web).into()));
        }
    }
    if let Some(i) = title_switch(&want, running) {
        return i;
    }
    if let Some((_, web)) = WEB_ONLY.iter().find(|(names, _)| names.contains(&want.as_str())) {
        return Ok(Launch::Link((*web).into()));
    }
    Err(format!(
        "bad_command: no app named {target:?} in the Start menu; open it another way (the Start button)"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
    }
    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn links_open_and_paths_never_do() {
        assert_eq!(
            resolve("https://adsmanager.facebook.com", &[], &[]),
            Ok(Launch::Link("https://adsmanager.facebook.com".into()))
        );
        assert!(resolve("mailto:a@example.com?subject=Hi%20there", &[], &[]).is_ok());
        assert!(resolve("https://a.b/with space", &[], &[]).is_err());
        assert_eq!(resolve("Settings", &[], &[]), Ok(Launch::Link("ms-settings:".into())));
        for bad in [
            r"C:\Windows\System32\cmd.exe",
            "file:///C:/x.bat",
            "notepad & calc",
            "%COMSPEC%",
            "javascript:alert(1)",
        ] {
            assert!(resolve(bad, &[], &[]).is_err(), "{bad}");
        }
        // A short or partial name must not reach a shell through a fuzzy match.
        let start = names(&[
            "Windows PowerShell",
            "PowerShell 7 (x64)",
            "Developer Command Prompt for VS 2022",
            "Git Bash",
            "Registry Editor",
            "Paint",
        ]);
        for ask in ["power", "PowerShell 7", "developer command", "git", "registry", "pwsh"] {
            assert!(resolve(ask, &[], &start).unwrap_err().starts_with("denied"), "{ask}");
        }
        assert!(resolve("paint", &[], &start).is_ok());
        let term = run(&[("WindowsTerminal", "Administrator: Windows PowerShell")]);
        assert!(
            resolve("windowsterminal", &term, &[])
                .unwrap_err()
                .starts_with("denied")
        );
        assert!(resolve("administrator", &term, &[]).unwrap_err().starts_with("denied"));
        for shell in ["cmd", "PowerShell", "Windows Terminal", "regedit.exe"] {
            assert!(
                resolve(shell, &[], &names(&["Windows PowerShell"]))
                    .unwrap_err()
                    .starts_with("denied")
            );
        }
    }

    #[test]
    fn a_running_app_is_switched_to_not_started_again() {
        let running = run(&[
            ("explorer.exe", "Downloads"),
            ("chrome.exe", "Inbox - Gmail - Google Chrome"),
        ]);
        let shortcuts = names(&["Google Chrome", "Microsoft Edge"]);
        assert_eq!(resolve("Chrome", &running, &shortcuts), Ok(Launch::Switch(1)));
        assert_eq!(resolve("Google Chrome", &running, &shortcuts), Ok(Launch::Switch(1)));
        assert_eq!(resolve("Edge", &running, &shortcuts), Ok(Launch::Shortcut(1)));
    }

    #[test]
    fn start_menu_names_folders_and_built_in_apps() {
        let shortcuts = names(&["Word", "Excel", "Microsoft Teams (work or school)", "WhatsApp"]);
        assert_eq!(resolve("whatsapp", &[], &shortcuts), Ok(Launch::Shortcut(3)));
        assert_eq!(resolve("Teams", &[], &shortcuts), Ok(Launch::Shortcut(2)));
        assert_eq!(
            resolve("Downloads", &[], &shortcuts),
            Ok(Launch::Folder(KnownFolder::Downloads))
        );
        assert_eq!(resolve("Notepad", &[], &shortcuts), Ok(Launch::System("notepad.exe")));
        assert_eq!(resolve("calculator", &[], &[]), Ok(Launch::System("calc.exe")));
        assert!(
            resolve("Photoshop", &[], &shortcuts).is_err(),
            "no guess at the wrong app"
        );
    }

    #[test]
    fn settings_pages_open_by_name() {
        for (name, page) in [
            ("wifi settings", "ms-settings:network-wifi"),
            ("Bluetooth settings", "ms-settings:bluetooth"),
            ("sound settings", "ms-settings:sound"),
            ("display settings", "ms-settings:display"),
            ("Windows Update", "ms-settings:windowsupdate"),
        ] {
            assert_eq!(resolve(name, &[], &[]), Ok(Launch::Link(page.into())), "{name}");
        }
    }

    #[test]
    fn store_apps_open_through_their_scheme_or_their_website() {
        let none = |_: &str| false;
        let all = |_: &str| true;
        // Installed from the Store: no shortcut file, but the scheme is registered.
        assert_eq!(
            resolve_with("WhatsApp", &[], &[], &all),
            Ok(Launch::Link("whatsapp:".into()))
        );
        assert_eq!(
            resolve_with("Camera", &[], &[], &all),
            Ok(Launch::Link("microsoft.windows.camera:".into()))
        );
        // Not installed: the website, never a "look for an app" prompt.
        assert_eq!(
            resolve_with("WhatsApp", &[], &[], &none),
            Ok(Launch::Link("https://web.whatsapp.com".into()))
        );
        assert_eq!(
            resolve_with("Spotify", &[], &[], &none),
            Ok(Launch::Link("https://open.spotify.com".into()))
        );
        assert_eq!(
            resolve_with("Word", &[], &[], &none),
            Ok(Launch::Link("https://www.office.com/launch/word".into()))
        );
        // A Start menu shortcut still wins (the desktop installer's app).
        let shortcuts = names(&["WhatsApp"]);
        assert_eq!(resolve_with("whatsapp", &[], &shortcuts, &all), Ok(Launch::Shortcut(0)));
        // An open window of a Store app (another exe name) is switched to.
        let running = run(&[("ApplicationFrameHost.exe", "WhatsApp")]);
        assert_eq!(resolve_with("WhatsApp", &running, &[], &none), Ok(Launch::Switch(0)));
        // Camera with no scheme and no website: not guessed.
        assert!(resolve_with("Camera", &[], &[], &none).is_err());
        // Only names: a scheme or a path in the request is still refused.
        assert!(resolve_with("whatsapp:send?phone=1", &[], &[], &all).is_err());
    }
}
