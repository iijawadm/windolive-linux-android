//! The Windows app (`windolive-app.exe`): an icon next to the clock, hold
//! Ctrl+Space and speak, a small bar at the top of the screen says what it
//! heard and what it does. No console window.
//!
//! This module holds every decision the app makes, tested on any OS. The
//! window, tray icon, hotkey, microphone and dialogs are in `win::app`.

use std::path::{Path, PathBuf};

use windolive_client_core::protocol::{DEFAULT_BRAIN_URL, Mode};
use windolive_client_core::runner::Args;

/// The hotkey, as the app names it. The fallback is used when another
/// program already holds the first one.
pub const HOTKEY: &str = "Ctrl+Space";
pub const HOTKEY_FALLBACK: &str = "Ctrl+Alt+Space";
/// How long one task may run.
pub const TASK_SECONDS: u64 = 180;
/// The brain takes PCM16 mono at this rate (`x-media` in the protocol).
pub const SAMPLE_RATE: u32 = 24_000;
/// A shorter press is a slip of the finger, not speech: nothing is sent.
pub const MIN_SPEECH_MS: u64 = 350;
/// The brain transcribes at most 120 s; the app stops listening before.
pub const MAX_SPEECH_MS: u64 = 110_000;
/// The overlay line is cut to this many characters.
pub const OVERLAY_CHARS: usize = 96;

/// The environment variable the brain reads its speech-to-text from.
pub const STT_ENV: &str = "WINDOLIVE_STT";

/// What the person asked for: typed in the app's box, or spoken.
#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    Text(String),
    /// PCM16 little endian, mono, [`SAMPLE_RATE`].
    Speech(Vec<u8>),
}

/// The run for one request. `drive`: real mouse and keyboard (the person
/// allowed it once); otherwise the steps are shown, not done.
pub fn args(brain: &str, request: Request, drive: bool) -> Args {
    let (text, speech) = match request {
        Request::Text(t) => (Some(t), None),
        Request::Speech(pcm) => (None, Some(pcm)),
    };
    Args {
        brain: brain.to_string(),
        text,
        mode: if drive { Mode::Drive } else { Mode::DryRun },
        private: None,
        fake: false,
        seconds: TASK_SECONDS,
        yes: false,
        speech,
        drive_consent: drive,
    }
}

/// The brain URL the app uses (the bundled brain moves to the next free port
/// when another program holds this one).
pub fn brain_url() -> &'static str {
    DEFAULT_BRAIN_URL
}

/// Speech-to-text for push to talk, when the person did not name one.
///
/// The bundled brain sends nothing to a hosted service the person did not
/// name (`--only-named-hosted`), so without this push to talk is off. The
/// app names the speech service of a key the person already set, and the
/// consent dialog names that company before anything is sent.
/// None: the person named one (`WINDOLIVE_STT`), or no key fits; the app
/// then says how to add one.
pub fn speech_service(env: &dyn Fn(&str) -> Option<String>) -> Option<(String, &'static str)> {
    let set = |name: &str| env(name).is_some_and(|v| !v.trim().is_empty());
    if set(STT_ENV) {
        return None;
    }
    if set("OPENAI_API_KEY") {
        return Some(("openai:gpt-4o-mini-transcribe".into(), "OpenAI"));
    }
    if set("GEMINI_API_KEY") || set("GOOGLE_API_KEY") {
        return Some(("gemini:gemini-3.5-flash-lite".into(), "Gemini"));
    }
    if set("DEEPSEEK_API_KEY") {
        return Some(("deepseek:asr".into(), "DeepSeek"));
    }
    None
}

/// Whether push to talk can work: a named speech-to-text or a key for one.
pub fn voice_ready(env: &dyn Fn(&str) -> Option<String>) -> bool {
    env(STT_ENV).is_some_and(|v| !v.trim().is_empty() && v.trim() != "off") || speech_service(env).is_some()
}

/// Keys the brain's planner can use. None set (and no planner named):
/// nothing can plan, so the app says how to add one before the first task.
pub const MODEL_KEYS: [&str; 9] = [
    "OPENROUTER_API_KEY",
    "OPENAI_API_KEY",
    "ANTHROPIC_API_KEY",
    "CLAUDE_API_KEY",
    "GEMINI_API_KEY",
    "GOOGLE_API_KEY",
    "DEEPSEEK_API_KEY",
    "AI_GATEWAY_API_KEY",
    "WINDOLIVE_PROVIDER",
];

pub fn model_ready(env: &dyn Fn(&str) -> Option<String>) -> bool {
    MODEL_KEYS
        .iter()
        .any(|name| env(name).is_some_and(|v| !v.trim().is_empty()))
}

/// What the app says when no key is set.
pub const NO_KEY: &str = "Windolive needs a key for an AI model before it can plan.\n\n\
Open PowerShell and run one of these (with your own key), then quit and start Windolive again:\n\n\
setx OPENROUTER_API_KEY \"sk-or-...\"\n\
setx OPENAI_API_KEY \"sk-...\"      (also turns on voice)\n\
setx GEMINI_API_KEY \"...\"         (also turns on voice)\n\n\
Or run a model on this computer with Ollama: setx WINDOLIVE_PROVIDER \"ollama:qwen3-vl:4b-instruct\"";

/// What the app says when push to talk has no speech service.
pub const NO_VOICE: &str = "Voice needs a speech-to-text service. Set an OpenAI, Gemini or DeepSeek key \
(for example: setx OPENAI_API_KEY \"sk-...\"), then quit and start Windolive again. \
Until then, click the Windolive icon next to the clock and type your request.";

/// The one-time question before Windolive may use the mouse and keyboard.
pub const DRIVE_QUESTION: &str = "Let Windolive use your mouse and keyboard?\n\n\
Yes: Windolive clicks and types for you to finish each task. It asks before risky steps \
(sending, deleting, paying). Press Esc twice at any time to stop it at once. \
Moving your mouse or typing also stops it.\n\n\
No: preview only. Windolive shows each step it would take and does nothing.\n\n\
You can change this any time from the Windolive icon next to the clock.";

/// `~/.windolive/app.json`: the app's own settings (never a key).
pub fn settings_path(home: &Path) -> PathBuf {
    home.join(".windolive").join("app.json")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Settings {
    /// None until the person answered [`DRIVE_QUESTION`].
    #[serde(default)]
    pub drive: Option<bool>,
}

impl Settings {
    pub fn load(path: &Path) -> Settings {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("cannot keep the settings in {}: {e}", dir.display()))?;
        }
        let text = serde_json::to_string_pretty(self).expect("settings serialize");
        std::fs::write(path, text).map_err(|e| format!("cannot keep the settings in {}: {e}", path.display()))
    }
}

/// Whether a recording is long enough to send.
pub fn speech_long_enough(pcm: &[u8]) -> bool {
    let ms = (pcm.len() as u64 / 2) * 1000 / SAMPLE_RATE as u64;
    ms >= MIN_SPEECH_MS
}

/// The overlay's line for one progress line of the run (see
/// `runner::progress_lines`); None for lines it does not show.
pub fn overlay_line(progress: &str) -> Option<String> {
    let (kind, rest) = progress.split_once(": ")?;
    let rest = rest.trim();
    let text = match kind {
        "task" => format!("Working on: {rest}"),
        // The brain's idle labels say nothing new here.
        "status" if matches!(rest, "Listening" | "Paused" | "Ready" | "") => return None,
        "status" => rest.to_string(),
        "error" if rest == "No speech heard" => {
            "No speech heard. Is the mic on? (Windows Settings > Privacy > Microphone)".to_string()
        }
        "error" => rest.to_string(),
        "say" => rest.to_string(),
        k if k.starts_with("step ") => {
            let mut s = rest.to_string();
            if let Some(first) = s.get(..1) {
                s.replace_range(..1, &first.to_uppercase());
            }
            s
        }
        _ => return None,
    };
    Some(fit(&text))
}

/// The overlay's last line for a finished run.
pub fn finished_line(result: &Result<(), String>, drive: bool) -> String {
    match result {
        Ok(()) if drive => "Done".into(),
        Ok(()) => "Done (preview: nothing was clicked or typed)".into(),
        Err(e) => fit(e.lines().next().unwrap_or("Something went wrong")),
    }
}

/// Cut `text` to [`OVERLAY_CHARS`] characters, on a character boundary.
pub fn fit(text: &str) -> String {
    let text = text.trim();
    if text.chars().count() <= OVERLAY_CHARS {
        return text.to_string();
    }
    let cut: String = text.chars().take(OVERLAY_CHARS - 1).collect();
    format!("{}…", cut.trim_end())
}

/// One image of an `.ico` file: the entry closest to `size` pixels (at
/// least that size when there is one). PNG or BMP data, as
/// CreateIconFromResourceEx takes it.
pub fn ico_image(ico: &[u8], size: u32) -> Option<&[u8]> {
    let u16_at = |i: usize| Some(u16::from_le_bytes(ico.get(i..i + 2)?.try_into().ok()?));
    let u32_at = |i: usize| Some(u32::from_le_bytes(ico.get(i..i + 4)?.try_into().ok()?));
    if u16_at(0)? != 0 || u16_at(2)? != 1 {
        return None;
    }
    let count = u16_at(4)? as usize;
    let mut best: Option<(u32, usize, usize)> = None;
    for i in 0..count {
        let at = 6 + i * 16;
        let w = match *ico.get(at)? {
            0 => 256,
            w => w as u32,
        };
        let len = u32_at(at + 8)? as usize;
        let offset = u32_at(at + 12)? as usize;
        // Prefer the smallest image at least `size`; else the largest.
        let better = match best {
            None => true,
            Some((bw, _, _)) => {
                if bw >= size {
                    w >= size && w < bw
                } else {
                    w > bw
                }
            }
        };
        if better {
            best = Some((w, offset, len));
        }
    }
    let (_, offset, len) = best?;
    ico.get(offset..offset.checked_add(len)?)
}

/// The app's icon file (installed next to the Start menu entry too).
pub const ICON: &[u8] = include_bytes!("../packaging/windolive.ico");

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        move |k| map.get(k).cloned()
    }

    #[test]
    fn speech_comes_from_a_key_the_person_set_unless_they_named_one() {
        assert_eq!(speech_service(&env(&[])), None);
        assert_eq!(
            speech_service(&env(&[("OPENAI_API_KEY", "sk-1"), ("GEMINI_API_KEY", "g")]))
                .unwrap()
                .1,
            "OpenAI"
        );
        assert_eq!(
            speech_service(&env(&[("DEEPSEEK_API_KEY", "x")])).unwrap().0,
            "deepseek:asr"
        );
        assert_eq!(speech_service(&env(&[("GOOGLE_API_KEY", "x")])).unwrap().1, "Gemini");
        // OpenRouter has no speech-to-text: voice stays off.
        assert_eq!(speech_service(&env(&[("OPENROUTER_API_KEY", "x")])), None);
        assert!(!voice_ready(&env(&[("OPENROUTER_API_KEY", "x")])));
        // The person's own choice wins and is left to the brain.
        let named = env(&[(STT_ENV, "whisper-local"), ("OPENAI_API_KEY", "sk")]);
        assert_eq!(speech_service(&named), None);
        assert!(voice_ready(&named));
        assert!(!voice_ready(&env(&[(STT_ENV, "off")])));
        assert_eq!(
            speech_service(&env(&[("OPENAI_API_KEY", "  ")])),
            None,
            "a blank key is no key"
        );
    }

    #[test]
    fn a_model_key_or_a_named_planner_is_needed() {
        assert!(!model_ready(&env(&[])));
        assert!(model_ready(&env(&[("OPENROUTER_API_KEY", "x")])));
        assert!(model_ready(&env(&[(
            "WINDOLIVE_PROVIDER",
            "ollama:qwen3-vl:4b-instruct"
        )])));
        assert!(NO_KEY.contains("setx"));
    }

    #[test]
    fn a_request_becomes_a_run() {
        let spoken = args("ws://x", Request::Speech(vec![0; 4]), true);
        assert_eq!(spoken.mode, Mode::Drive);
        assert!(spoken.drive_consent);
        assert_eq!(spoken.speech.as_deref(), Some(&[0u8; 4][..]));
        assert_eq!(spoken.text, None);
        assert!(!spoken.yes, "the app always asks before the first frame");
        let typed = args("ws://x", Request::Text("open notepad".into()), false);
        assert_eq!(typed.mode, Mode::DryRun);
        assert!(!typed.drive_consent);
        assert_eq!(typed.text.as_deref(), Some("open notepad"));
    }

    #[test]
    fn settings_round_trip_and_start_unanswered() {
        let dir = std::env::temp_dir().join(format!("windolive-app-{}", std::process::id()));
        let path = settings_path(&dir);
        let _ = std::fs::remove_file(&path);
        assert_eq!(Settings::load(&path).drive, None);
        Settings { drive: Some(true) }.save(&path).unwrap();
        assert_eq!(Settings::load(&path).drive, Some(true));
        std::fs::write(&path, "not json").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_tap_is_not_speech() {
        assert!(!speech_long_enough(&[0; 2 * 24_000 / 10])); // 100 ms
        assert!(speech_long_enough(&[0; 2 * 24_000 / 2])); // 500 ms
    }

    #[test]
    fn the_overlay_shows_what_happens_in_words() {
        assert_eq!(overlay_line("task: open notepad").unwrap(), "Working on: open notepad");
        assert_eq!(
            overlay_line("step 2: would click at 640, 360").unwrap(),
            "Would click at 640, 360"
        );
        assert_eq!(
            overlay_line("step 1: type \"hi\" (done)").unwrap(),
            "Type \"hi\" (done)"
        );
        assert_eq!(overlay_line("status: Listening"), None);
        assert_eq!(overlay_line("status: Thinking").unwrap(), "Thinking");
        assert!(overlay_line("error: No speech heard").unwrap().contains("Microphone"));
        assert_eq!(overlay_line("error: Still transcribing").unwrap(), "Still transcribing");
        assert_eq!(overlay_line("nothing"), None);
        let long = format!("task: {}", "a".repeat(300));
        assert_eq!(overlay_line(&long).unwrap().chars().count(), OVERLAY_CHARS);
        assert_eq!(fit("مرحبا"), "مرحبا", "Arabic is cut on characters, never bytes");
    }

    #[test]
    fn the_last_line_says_how_it_ended() {
        assert_eq!(finished_line(&Ok(()), true), "Done");
        assert!(finished_line(&Ok(()), false).contains("preview"));
        assert_eq!(finished_line(&Err("timed out\nmore".into()), true), "timed out");
    }

    #[test]
    fn the_icon_has_the_sizes_windows_asks_for() {
        for size in [16, 20, 24, 32, 48, 256] {
            let image = ico_image(ICON, size).unwrap();
            assert!(
                image.starts_with(b"\x89PNG") || image.starts_with(&[40, 0, 0, 0]),
                "size {size}"
            );
        }
        // Between sizes: the next larger one.
        let png = ico_image(ICON, 30).unwrap();
        assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 32);
        assert_eq!(ico_image(b"not an icon", 16), None);
    }
}
