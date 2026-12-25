# WINDOLIVE Linux

Native Linux port and desktop upgrade of [`mustafabushra/WINDOLIVE`](https://github.com/mustafabushra/WINDOLIVE) (MIT License), built for Fedora / GNOME Wayland and portable to X11/Wayland desktops.

## What Was Ported & Upgraded

| Layer | Windows Original | Linux Port & Upgrade |
|---|---|---|
| Native Client | `clients/windows` (`windolive-windows`) | `clients/linux` (`windolive-linux`) plugging into `windolive-client-core` & `windolive-protocol` |
| Screen Capture | Windows.Graphics.Capture | Zero-popup GNOME Wayland capture via `tine screenshot` (`grim`/`computer-use-linux`/`mss` fallbacks) + Private-mode pixel masking |
| Accessibility Tree | UI Automation (UIA) | Linux AT-SPI2 via `computer-use-linux state` with strict password/secret subtree stripping |
| Mouse / Keyboard | `SendInput` + hooks | `$XDG_RUNTIME_DIR/tine-input.sock` (`/dev/uinput` + visual cursor), `wl-copy` + `Ctrl+V` for Arabic/Unicode, `ydotool`/`xdotool` fallbacks |
| Safety & Takeover | `WH_KEYBOARD_LL` / `WH_MOUSE_LL` | Listen-only physical `/dev/input/event*` monitor for **Esc×2 instant abort** and mouse/keyboard takeover (skips virtual uinput devices) |
| Risk Decider | `local` / hosted APIs | **Laya System-1** fast gate (`--decider laya`) adding Linux destructive shell guards (`rm -rf`, `dd`, `mkfs`, `sudo`, `systemctl stop`, etc.) + AR/EN |
| Local AI Gateways | Manual API key setup | Zero-config loopback presets: **Jarvis Free Bridge** (`:8178`), **OFM Local Gateway** (`:18900`), **Ollama** (`:11434`), plus OpenAI/Claude/Gemini/OpenRouter/DeepSeek |
| Voice (AR + EN) | Hosted / local Whisper | Local push-to-talk via `pw-record` → Groq Whisper Large-v3-Turbo (`:8178`) + Gemini Enceladus / Edge AR+EN spoken replies |
| Desktop UI | Win32 tray + bar | **GTK4 / Libadwaita Fluid Glass HUD** + collapsible live step drawer + inline risky-action Confirm/Deny banner + Settings window + isolated GTK3 `AyatanaAppIndicator3` tray (**0 MiB NVIDIA VRAM** via Cairo) |
| URL Opening | Windows Shell | Opens `http://`/`https://` links inside your existing Vivaldi session (`flatpak run com.vivaldi.Vivaldi <url>`) |

## Usage

- **Launch Desktop App (HUD + Tray + Brain):**
  ```bash
  windolive
  ```
- **Offline Dry-Run Test (No API key, no screen capture):**
  ```bash
  windolive --fake --text "show me a dry run"
  ```
- **Brain CLI (`serve`, `doctor`, `mcp`, `run`, `notes`, `keys`):**
  ```bash
  windolive doctor
  windolive serve
  ```
- **Safety Controls:**
  - Starts in **Dry Run** mode by default (plans without clicking or typing).
  - Switch to **Guide** or **Drive** from the mode pill in the HUD or Tray menu.
  - **Esc twice** or moving your physical mouse/typing immediately aborts and releases held keys.
  - Risky actions pause with an inline **Allow Once / Deny** banner.

## Files

- Rust client: `clients/linux/` (`windolive-linux`)
- GTK4 HUD & Settings: `linux_app/windolive_app.py`
- Voice I/O: `linux_app/voice.py`
- Config & `0600` secrets: `linux_app/config_store.py` (`~/.config/windolive/`)
- Isolated tray helper: `linux_app/tray.py`
- Python Linux backends: `src/windolive/platforms.py`, `src/windolive/capture/displays_linux.py`, `src/windolive/capture/backends.py`, `src/windolive/act/linux.py`, `src/windolive/act/focus.py`, `src/windolive/act/interrupt_linux.py`, `src/windolive/decide/laya.py`
