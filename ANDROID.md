# LinuxLive for Android

Native Android client (`clients/android/`, package `io.linuxlive.android`) for **LinuxLive** (MIT License, upstream [`mustafabushra/WINDOLIVE`](https://github.com/mustafabushra/WINDOLIVE)), built with **Kotlin**, **Jetpack Compose**, **Material 3 / Material You**, **Android AccessibilityService**, and a **standalone on-device ARTEMIS Flash Loop** (architecture inspired by [`google/artemis`](https://github.com/google/artemis), Apache-2.0).

## Two Ways to Run

1. **Standalone (No PC Needed) — Direct AI + ARTEMIS Flash Engine:**
   - Open **Connect → Direct AI** and configure **Google Gemini** or any **OpenAI-compatible** endpoint in **Settings**.
   - Runs a bounded multi-step **observe → plan → act → verify** loop (up to 12 steps) right on the phone using on-demand screenshots + non-password Accessibility elements + rolling step history.
   - Switch the mode toggle on **Live** from **Dry Run** to **Drive** to execute real taps, typing, YouTube search intents, and app launches.
2. **Tethered — LinuxLive Brain WebSocket (`platform: "android"`):**
   - Connects via USB (`adb reverse tcp:8765 tcp:8765`), Emulator (`ws://10.0.2.2:8765/v1/session`), or LAN/Wi-Fi to `windolive serve` / LinuxLive desktop app.
   - Uses exact JSON envelopes, `ax.query` → `ax.result`, and 13-byte big-endian binary media headers (`>BdI`, matching `clients/core/src/media.rs`).

## Features

- **ARTEMIS Flash Action Suite:**
  - `open "youtube:<query>"` / `open "youtube search <query>"` / Arabic `يوتيوب بحث <query>` deep-links directly into YouTube search results (falling back to the browser if YouTube is unavailable).
  - Exact-first app matching with English + Arabic aliases (`يوتيوب`, `كروم`, `واتساب`, `تليجرام`, `إنستغرام`, `خرائط`, `الإعدادات`, `جوجل`, `جيميل`, `متجر`, `ساعة`, `حاسبة`, `كاميرا`, `ملفات`).
  - `press enter|search|go|submit|done` via `ACTION_IME_ENTER` (API 30+) with visible Search/Go/بحث button fallback.
  - `press #N` with clickable-ancestor walk + physical center-point gesture fallback.
  - `type #N "text"` clicks & focuses collapsed search bars (YouTube/Chrome/Play Store) before `ACTION_SET_TEXT`.
  - `long_press X Y` / `long_press #N`, `click`/`double`/`drag`/`scroll` accurately unscaled from captured frame coordinates to real physical display pixels (`FrameScaler`).
  - Markdown bullet / numbered list / backtick / code-fence stripping in `CommandParser`.
  - On-device screenshot rate-limit guard (Android 11+ `takeScreenshot()` 1s throttle).
- **Safety Gate & Privacy:**
  - Starts in **Dry Run** mode by default (shows an inline **Switch to Drive** card when actions are previewed). **Guide** also refuses all input.
  - Password fields (`isPassword == true`) and ALL descendants are strictly stripped before leaving the device.
  - Inline amber **Allow Once / Deny** card for `confirm.request` risky actions.
  - **Volume-Down × 2** within 1 second instantly stops execution (`Esc×2` equivalent on Android).
- **Voice (AR + EN):** Android `SpeechRecognizer` input + `TextToSpeech` spoken replies (auto-switches Arabic vs English).
- **Material 3 / Material You (`MainActivity.kt`):** Edge-to-edge UI, Dynamic Color on Android 12+, Dark / Light / System themes, 3 tabs (**Live**, **Connect**, **Settings**), full RTL support.

> **Why not embed Python `google/artemis` directly inside the APK?** Upstream `google/artemis` is a Python 3.12+ host framework that drives Android over ADB/scrcpy from a computer. LinuxLive brings its **Flash observe→act→verify architecture** natively into Kotlin so it runs **100% standalone on Android** (~1.5 MB APK, no PC needed). For full ADB/MCP automated QA from your computer, you can also run [`google/artemis`](https://github.com/google/artemis) alongside LinuxLive.

## Build & Test

```bash
cd clients/android
./gradlew testDebugUnitTest assembleRelease
```

Release APK output: `clients/android/app/build/outputs/apk/release/app-release.apk` (~1.5 MB R8 shrunk).

## Android 13+ Sideload Note

After installing `LinuxLive-android.apk`:
1. Tap **App Info → ⋮ menu → Allow restricted settings**.
2. Open **Accessibility Settings** and enable **LinuxLive Screen Agent**.
