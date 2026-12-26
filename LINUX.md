# LinuxLive — Linux Desktop

Native Linux port and GNOME HIG desktop app derived from [`mustafabushra/WINDOLIVE`](https://github.com/mustafabushra/WINDOLIVE) (MIT License), built for Fedora / GNOME Wayland and portable to X11/Wayland desktops.

## Highlights

| Layer | Implementation |
|---|---|
| **Desktop UI (GNOME HIG)** | GTK4 + Libadwaita (`Adw.ApplicationWindow`, `Adw.ToolbarView`, `Adw.HeaderBar`, `Adw.ViewSwitcher`, `Adw.Banner`, `Adw.StatusPage`, `Adw.PreferencesPage`, `Adw.ToastOverlay`) — 3 integrated tabs: **Live**, **Android**, and **Settings** |
| **Zero VRAM Footprint** | Forces Cairo software rendering (`GSK_RENDERER=cairo`, `VK_DRIVER_FILES=/dev/null`, `VK_ICD_FILENAMES=/dev/null`) -> **0 MiB NVIDIA VRAM** |
| **Native Rust Client** | `clients/linux` (`windolive-linux`) plugging into `windolive-client-core` & `windolive-protocol` (`linuxlive-linux` & `windolive-linux` wire ids) |
| **Screen Capture** | Zero-popup GNOME Wayland capture via `tine screenshot` (`grim`/`computer-use-linux`/`mss` fallbacks) + Private-mode pixel masking |
| **Accessibility Tree** | Linux AT-SPI2 via `computer-use-linux state` with strict password/secret subtree stripping |
| **Mouse / Keyboard** | `$XDG_RUNTIME_DIR/tine-input.sock` (`/dev/uinput`), `wl-copy` + `Ctrl+V` for Arabic/Unicode, `ydotool`/`xdotool` fallbacks |
| **Safety & Takeover** | Listen-only physical `/dev/input/event*` monitor for **Esc×2 instant abort** and mouse/keyboard takeover |
| **Fast Risk Decider** | **Laya System-1** fast gate (`--decider laya`) adding Linux destructive shell guards (`rm -rf`, `dd`, `mkfs`, `sudo`, etc.) + AR/EN |
| **Local AI Gateways** | Zero-config loopback presets: **Jarvis Free Bridge** (`:8178`), **OFM Local Gateway** (`:18900`), **Ollama** (`:11434`), plus OpenAI/Claude/Gemini/OpenRouter/DeepSeek |
| **Voice (AR + EN)** | Push-to-talk via `pw-record` -> Groq Whisper Large-v3-Turbo (`:8178`) + Gemini Enceladus / Edge AR+EN replies |
| **Android Companion Hub** | Built-in **Android** tab to start/stop the WebSocket brain (`:8765`, loopback or optional LAN/ZeroTier opt-in), run `adb reverse`, and install the APK |
| **System Tray** | Isolated GTK3 `AyatanaAppIndicator3` helper (`linux_app/tray.py`) over `$XDG_RUNTIME_DIR/linuxlive-ui.sock` |

## Usage

- **Launch Desktop App (GNOME HIG):**
  ```bash
  linuxlive
  ```
- **Offline Dry-Run CLI (No API key, no screen capture):**
  ```bash
  linuxlive --fake --text "show me a dry run"
  ```
- **Brain CLI (`serve`, `doctor`, `mcp`, `run`, `notes`, `keys`):**
  ```bash
  linuxlive doctor
  linuxlive serve
  ```
- **Safety Controls:**
  - Defaults to **Dry Run** mode (plans without clicking or typing).
  - Switch to **Guide** or **Drive** from the linked mode selector in **Live** or the tray menu.
  - **Esc twice** or moving your physical mouse/typing immediately stops execution and releases held keys.
  - Risky actions pause with an inline **Allow Once / Deny** confirmation card.

## Configuration & Storage

- Settings: `~/.config/linuxlive/config.toml` (mode `0600`, auto-migrated from legacy `~/.config/windolive/config.toml` if present)
- API keys: `~/.config/linuxlive/secrets.json` (mode `0600`)
- Desktop launcher: `~/.local/share/applications/linuxlive.desktop`
- `windolive` command alias continues to forward to `linuxlive`.
