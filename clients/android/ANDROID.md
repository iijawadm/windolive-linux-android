# LinuxLive — Android (Material 3)

Native Android client (`clients/android/`, package `io.linuxlive.android`) derived from [`mustafabushra/WINDOLIVE`](https://github.com/mustafabushra/WINDOLIVE) (MIT License), built with **Kotlin 2.3**, **Jetpack Compose**, **Material 3 / Material You Dynamic Color**, **Android AccessibilityService**, and **OkHttp WebSocket**.

## Highlights

- **Authentic Material 3 / Material You UI:**
  - `enableEdgeToEdge()`, proper `WindowInsets` & IME keyboard alignment (`KeyboardActions.onSend`).
  - Dynamic Color on Android 12+ (API 31+) with custom teal/emerald tonal dark & light fallback palette and `System / Dark / Light` theme selector.
  - 3-tab `NavigationBar`: **Live** (segmented `Dry Run | Guide | Drive` bar, conversation/step timeline, inline Safety Gate card, composer + voice + stop), **Connect** (USB/Emulator/LAN presets, connection probe, Accessibility Service setup + Android 13+ restricted settings help), and **Settings** (appearance, TTS, safety, Direct AI standalone mode, about).
- **Compact & Wide Compatibility:**
  - `minSdk = 26` (Android 8.0+) through `compileSdk = 36` (`takeScreenshot()` gracefully guarded on Android 11+ / API 30+).
  - R8 minified & resource-shrunk release APK (**~1.5 MB**, down from 61 MB debug template).
- **Dual Backend Support:**
  - **LinuxLive Brain WebSocket:** Exact v1 protocol (`platform: "android"`, `client: "linuxlive-android/0.9.20"`, 13-byte big-endian media header, `ax.query` -> `ax.result` with `n` & `id`).
  - **Direct AI (Standalone, No PC Required):** Connect directly to Google Gemini or any OpenAI-compatible vision endpoint from Settings.
- **Privacy & Safety Gate:**
  - Starts in **Dry Run** mode by default (plans without tapping or typing).
  - Password fields (`isPassword == true`) and ALL descendants are strictly stripped before leaving the device.
  - **Volume-Down × 2** within 1 second immediately triggers emergency stop.
- **Arabic + English Voice:** Fault-tolerant `SpeechRecognizer` & `TextToSpeech` (automatically selects `ar` / `en-US`).

## Quick Start

### Option A: Tethered to LinuxLive Brain (USB via `adb reverse`)
1. Open **LinuxLive** on Linux -> **Android** tab -> enable **Start Companion Brain (:8765)** (or run `linuxlive serve`).
2. Connect your phone with USB debugging enabled:
   ```bash
   python3 clients/android/adb_bridge.py install
   python3 clients/android/adb_bridge.py reverse
   ```
3. On Android, open **LinuxLive** -> **Connect** tab -> enable **LinuxLive Screen Agent** in Accessibility Settings -> tap **USB** (or **Test** then **Connect**).
   - Over Wi-Fi / ZeroTier / LAN: enable **Allow Wi-Fi / ZeroTier / LAN Connections** in the Linux app's **Android** tab and enter `ws://<your-pc-ip>:8765/v1/session` on the phone.
   - In an Android Emulator: tap the **Emulator** preset (`ws://10.0.2.2:8765/v1/session`).

### Option B: Standalone Direct AI (No PC)
1. Open **LinuxLive** on Android -> **Settings** -> **Direct AI** -> choose **Google Gemini** or **OpenAI-Compatible**, enter your endpoint, model, and API key, then tap **Save**.
2. Switch **Backend Mode** to **Direct AI** in **Connect**.

## Android 13+ Sideload Note
For sideloaded APKs, Android requires enabling restricted settings before toggling Accessibility:
1. Tap **App Info** inside LinuxLive -> tap **⋮** (top right) -> **Allow restricted settings**.
2. Tap **Open Accessibility** -> toggle **LinuxLive Screen Agent** on.

## Build & Test

```bash
cd clients/android
./gradlew testDebugUnitTest assembleDebug assembleRelease
```

Release APK output: `clients/android/app/build/outputs/apk/release/app-release.apk`.
