# WINDOLIVE Android

Native Android client port (`clients/android/`) for [`mustafabushra/WINDOLIVE`](https://github.com/mustafabushra/WINDOLIVE) (MIT License), built with **Kotlin**, **Jetpack Compose**, **Material 3 Fluid Glass**, **Android AccessibilityService**, and **OkHttp WebSocket** speaking the exact WINDOLIVE v1 protocol (`platform: "android"`).

## Features

- **Native Protocol v1 Client (`WindoliveProtocol.kt`, `WindoliveSessionClient.kt`):** Exact JSON envelope and 13-byte big-endian binary media header (`>BdI`, matching `clients/core/src/media.rs`).
- **AccessibilityService Screen & Touch Engine (`WindoliveAccessibilityService.kt`):**
  - On-demand JPEG screenshots via `takeScreenshot()` (`minSdk 30` / Android 11+), scaled to `maxEdge = 1280`.
  - Reads active window controls (`button`, `field`, `checkbox`, `radio`, `slider`, `document`, `tab`, `text`, `image`) capped at 250 elements.
  - **Privacy first:** Password fields (`isPassword == true`) and ALL of their descendants are strictly stripped before leaving the device.
  - Real touch gestures (`tap`, `doubleTap`, `drag`/`swipe`, `scroll`), element actions (`ACTION_CLICK`, `ACTION_SET_TEXT`), system nav (`back`, `home`, `recents`, `notifications`), and app/URL launching.
- **Safety Gate & Emergency Stop:**
  - Starts in **Dry Run** mode by default (plans steps without touching apps). **Guide** also refuses all input.
  - Inline amber **Allow Once / Deny** banner for `confirm.request` risky actions.
  - **Volume-Down × 2** within 1 second instantly stops execution (`Esc×2` equivalent on Android).
- **Voice (AR + EN):** Android `SpeechRecognizer` input + `TextToSpeech` spoken replies (toggleable, stops immediately on Stop).
- **Dark Fluid Glass UI (`MainActivity.kt`):** Matches the Linux desktop HUD (`#0B101B` obsidian / `#141C2B` glass cards / `#38BDF8` cyan / `#34D399` emerald) with full RTL support.

## Quick Start (USB via `adb reverse`)

1. Start the WINDOLIVE brain on your Linux/macOS/Windows computer (`windolive` or `windolive serve`).
2. Connect your Android phone (Android 11+ / API 30+) with USB debugging enabled:
   ```bash
   python3 clients/android/adb_bridge.py install
   python3 clients/android/adb_bridge.py reverse
   python3 clients/android/adb_bridge.py status
   ```
3. On your phone, open **WINDOLIVE**, tap **Enable** to turn on **WINDOLIVE Screen Agent** in Android Accessibility Settings, keep the default URL `ws://127.0.0.1:8765/v1/session`, and tap **Connect**.
   - Over Wi-Fi / LAN / ZeroTier / Tailscale, replace `127.0.0.1` with your computer's reachable IP (when running the brain with explicit remote opt-in).

## Build & Test

```bash
cd clients/android
./gradlew testDebugUnitTest assembleDebug
```

Built APK output: `clients/android/app/build/outputs/apk/debug/app-debug.apk`.
