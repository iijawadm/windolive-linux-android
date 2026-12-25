#!/usr/bin/python3
"""Native GTK4 / Libadwaita Fluid Glass desktop app for WINDOLIVE Linux.

Runs strictly under Cairo (GSK_RENDERER=cairo, VK_DRIVER_FILES=/dev/null,
VK_ICD_FILENAMES=/dev/null) -> 0 MiB NVIDIA VRAM. Spawns the Rust client
(`windolive-linux --ui-bridge`) and the isolated GTK3 tray helper (`tray.py`).
"""

from __future__ import annotations

import json
import os
import signal
import socket
import subprocess
import sys
import threading
import time
from pathlib import Path
from typing import Any

# Force zero-VRAM Cairo software rendering before GTK imports.
os.environ["GSK_RENDERER"] = "cairo"
os.environ["VK_DRIVER_FILES"] = "/dev/null"
os.environ["VK_ICD_FILENAMES"] = "/dev/null"

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")
from gi.repository import Adw, Gdk, GLib, Gtk

APP_DIR = Path(__file__).resolve().parent
REPO_DIR = APP_DIR.parent
sys.path.insert(0, str(APP_DIR))

import config_store  # noqa: E402
from voice import VoiceEngine  # noqa: E402

RUST_BIN = REPO_DIR / "clients" / "target" / "release" / "windolive-linux"
TRAY_SCRIPT = APP_DIR / "tray.py"

FLUID_GLASS_CSS = """
window.hud-window,
window.hud-window.background,
window.hud-window.csd,
window.hud-window > .background {
    background: transparent;
    background-color: transparent;
    border: none;
    box-shadow: none;
    outline: none;
}

window.settings-win,
window.settings-win.background,
.settings-root,
window.settings-win scrolledwindow,
window.settings-win viewport,
window.settings-win preferencespage {
    background-color: #0e131e;
    background-image: none;
    color: #e2e8f0;
}
window.settings-win headerbar {
    background-color: #141c2b;
    background-image: none;
    border-bottom: 1px solid rgba(148, 210, 255, 0.14);
    color: #f1f5f9;
}
window.settings-win list.boxed-list {
    background-color: #172033;
    border: 1px solid rgba(148, 210, 255, 0.16);
    border-radius: 14px;
}
window.settings-win list.boxed-list > row {
    background-color: transparent;
    color: #f1f5f9;
}

.hud-outer {
    padding: 14px;
    background: transparent;
}

.glass-pill {
    background-color: rgba(14, 19, 30, 0.94);
    border: 1px solid rgba(140, 210, 255, 0.28);
    border-radius: 22px;
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.58);
    padding: 12px 16px;
}

.brand-label {
    color: #f1f6ff;
    font-weight: 800;
    font-size: 13px;
    letter-spacing: 0.7px;
}

.provider-badge {
    background-color: rgba(56, 189, 248, 0.14);
    color: #8be0ff;
    border: 1px solid rgba(56, 189, 248, 0.28);
    border-radius: 999px;
    padding: 3px 9px;
    font-size: 11px;
    font-weight: 600;
}

.status-dot {
    min-width: 10px;
    min-height: 10px;
    border-radius: 999px;
    background-color: #38bdf8;
    box-shadow: 0 0 8px rgba(56, 189, 248, 0.7);
}
.status-dot.idle { background-color: #34d399; box-shadow: 0 0 8px rgba(52, 211, 153, 0.75); }
.status-dot.thinking { background-color: #a78bfa; box-shadow: 0 0 10px rgba(167, 139, 250, 0.85); }
.status-dot.acting { background-color: #38bdf8; box-shadow: 0 0 10px rgba(56, 189, 248, 0.9); }
.status-dot.listening { background-color: #f472b6; box-shadow: 0 0 10px rgba(244, 114, 182, 0.9); }
.status-dot.confirming { background-color: #fbbf24; box-shadow: 0 0 10px rgba(251, 191, 36, 0.9); }
.status-dot.error { background-color: #f87171; box-shadow: 0 0 10px rgba(248, 113, 113, 0.9); }
.status-dot.stopped { background-color: #fb923c; box-shadow: 0 0 8px rgba(251, 146, 60, 0.75); }

.mode-btn {
    background-color: rgba(255, 255, 255, 0.08);
    color: #dbeafe;
    border: 1px solid rgba(180, 215, 255, 0.18);
    border-radius: 999px;
    padding: 4px 11px;
    font-size: 11px;
    font-weight: 600;
    min-height: 26px;
}
.mode-btn.drive {
    background-color: rgba(239, 68, 68, 0.22);
    color: #fecaca;
    border-color: rgba(248, 113, 113, 0.55);
}
.mode-btn.guide {
    background-color: rgba(167, 139, 250, 0.20);
    color: #e9d5ff;
    border-color: rgba(167, 139, 250, 0.45);
}

.cmd-entry {
    background-color: rgba(255, 255, 255, 0.06);
    color: #f8fafc;
    border: 1px solid rgba(148, 210, 255, 0.18);
    border-radius: 14px;
    padding: 6px 12px;
    font-size: 13px;
    min-height: 34px;
}
.cmd-entry:focus {
    border-color: rgba(56, 189, 248, 0.65);
    outline: none;
    box-shadow: none;
}

.icon-pill {
    background-color: rgba(255, 255, 255, 0.08);
    color: #e2e8f0;
    border: 1px solid rgba(255, 255, 255, 0.10);
    border-radius: 999px;
    min-width: 34px;
    min-height: 34px;
    padding: 0;
}
.icon-pill:hover {
    background-color: rgba(148, 210, 255, 0.18);
}
.icon-pill.active-mic {
    background-color: rgba(244, 63, 94, 0.28);
    border-color: rgba(251, 113, 133, 0.7);
    color: #ffe4e6;
}
.icon-pill.send-btn {
    background-color: rgba(14, 165, 233, 0.28);
    border-color: rgba(56, 189, 248, 0.55);
    color: #e0f2fe;
}
.icon-pill.stop-btn {
    background-color: rgba(239, 68, 68, 0.22);
    border-color: rgba(248, 113, 113, 0.45);
    color: #fee2e2;
}

.status-line {
    color: #94a3b8;
    font-size: 11px;
    margin-left: 4px;
    margin-right: 4px;
}

.confirm-card {
    background-color: rgba(45, 28, 12, 0.94);
    border: 1px solid rgba(251, 191, 36, 0.55);
    border-radius: 16px;
    padding: 10px 14px;
    margin-top: 8px;
}
.confirm-title {
    color: #fde68a;
    font-weight: 700;
    font-size: 12px;
}
.confirm-body {
    color: #fef3c7;
    font-size: 12px;
}
.allow-btn {
    background-color: rgba(16, 185, 129, 0.28);
    color: #d1fae5;
    border: 1px solid rgba(52, 211, 153, 0.55);
    border-radius: 10px;
    padding: 4px 12px;
    font-weight: 600;
}
.deny-btn {
    background-color: rgba(239, 68, 68, 0.28);
    color: #fee2e2;
    border: 1px solid rgba(248, 113, 113, 0.55);
    border-radius: 10px;
    padding: 4px 12px;
    font-weight: 600;
}

.log-drawer {
    background-color: rgba(9, 13, 22, 0.88);
    border: 1px solid rgba(148, 210, 255, 0.14);
    border-radius: 14px;
    padding: 8px 12px;
    margin-top: 8px;
}
.log-text {
    color: #cbd5e1;
    font-size: 11px;
    font-family: monospace;
}

.combo-chevron-badge {
    background-color: rgba(148, 210, 255, 0.12);
    border: 1px solid rgba(148, 210, 255, 0.24);
    border-radius: 999px;
    min-width: 22px;
    min-height: 22px;
    margin-left: 6px;
    padding: 2px;
}

image.dropdown-arrow {
    opacity: 0;
    min-width: 0;
    min-height: 0;
}
"""


def sock_path() -> str:
    runtime = os.environ.get("XDG_RUNTIME_DIR") or "/tmp"
    return os.path.join(runtime, "windolive-ui.sock")


def attach_chevron_badge(row: Adw.ComboRow) -> None:
    """Attach a crisp visible go-down-symbolic badge (host theme hides pan-down-symbolic)."""
    badge = Gtk.Image.new_from_icon_name("go-down-symbolic")
    badge.set_pixel_size(14)
    badge.add_css_class("combo-chevron-badge")
    badge.set_valign(Gtk.Align.CENTER)
    row.add_suffix(badge)


class SettingsDialog(Adw.Window):
    def __init__(self, parent: Gtk.Window, settings: dict[str, Any], on_apply) -> None:
        super().__init__(application=parent.get_application(), modal=False, title="WINDOLIVE Linux Settings")
        self.set_default_size(640, 680)
        self.add_css_class("settings-win")
        self._settings = dict(settings)
        self._on_apply = on_apply

        root = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        root.add_css_class("settings-root")
        header = Adw.HeaderBar()
        header.set_title_widget(Gtk.Label(label="WINDOLIVE Linux Settings"))
        save_btn = Gtk.Button(label="Apply & Restart")
        save_btn.add_css_class("suggested-action")
        save_btn.connect("clicked", self._save)
        header.pack_end(save_btn)
        root.append(header)

        page = Adw.PreferencesPage()
        scroller = Gtk.ScrolledWindow(vexpand=True)
        scroller.set_child(page)
        root.append(scroller)

        # Provider group
        p_group = Adw.PreferencesGroup(title="AI Brain & Models", description="Pre-configured zero-cost local gateways or your own API key (stored 0600).")
        self._provider_ids = [p["id"] for p in config_store.PROVIDER_PRESETS]
        self._provider_row = Adw.ComboRow(title="Provider")
        self._provider_row.set_model(Gtk.StringList.new([p["label"] for p in config_store.PROVIDER_PRESETS]))
        attach_chevron_badge(self._provider_row)
        p_group.add(self._provider_row)

        self._model_row = Adw.ComboRow(title="Model")
        attach_chevron_badge(self._model_row)
        p_group.add(self._model_row)

        self._custom_model = Adw.EntryRow(title="Custom Model (optional)")
        p_group.add(self._custom_model)

        self._key_row = Adw.PasswordEntryRow(title="API Key (saved 0600, optional for local)")
        p_group.add(self._key_row)

        # Load current provider/model
        cur_provider = str(self._settings.get("provider", "jarvis-bridge:gemini-3.1-flash-lite"))
        cur_vendor, _, cur_model = cur_provider.partition(":")
        if cur_vendor in self._provider_ids:
            self._provider_row.set_selected(self._provider_ids.index(cur_vendor))
        self._populate_models(cur_model)
        self._provider_row.connect("notify::selected", lambda *_: self._populate_models(""))
        page.add(p_group)

        # Voice & Safety group
        v_group = Adw.PreferencesGroup(title="Voice & Language (AR + EN)")
        self._lang_row = Adw.ComboRow(title="Speech Language")
        self._lang_row.set_model(Gtk.StringList.new([label for _, label in config_store.STT_LANGUAGES]))
        cur_lang = str(self._settings.get("stt_language", ""))
        lang_codes = [code for code, _ in config_store.STT_LANGUAGES]
        if cur_lang in lang_codes:
            self._lang_row.set_selected(lang_codes.index(cur_lang))
        attach_chevron_badge(self._lang_row)
        v_group.add(self._lang_row)

        self._speak_row = Adw.SwitchRow(title="Speak Replies Out Loud", subtitle="Uses local Gemini Enceladus / Edge AR+EN TTS (:8178)")
        self._speak_row.set_active(bool(self._settings.get("speak_replies", True)))
        v_group.add(self._speak_row)
        page.add(v_group)

        # Safety group
        s_group = Adw.PreferencesGroup(title="Safety Gate & Control")
        self._decider_row = Adw.ComboRow(title="Fast Risk Decider")
        self._decider_row.set_model(Gtk.StringList.new([label for _, label in config_store.DECIDER_PRESETS]))
        cur_dec = str(self._settings.get("decider", "laya"))
        dec_ids = [d for d, _ in config_store.DECIDER_PRESETS]
        if cur_dec in dec_ids:
            self._decider_row.set_selected(dec_ids.index(cur_dec))
        attach_chevron_badge(self._decider_row)
        s_group.add(self._decider_row)

        self._confirm_row = Adw.SwitchRow(title="Confirm Risky Actions", subtitle="Pause before sending, deleting, paying, or destructive shell commands")
        self._confirm_row.set_active(bool(self._settings.get("confirmations", True)))
        s_group.add(self._confirm_row)

        self._strict_row = Adw.SwitchRow(title="Ask Before Every Enter / Space", subtitle="Extra cautious when target focus is unknown")
        self._strict_row.set_active(bool(self._settings.get("ask_unknown_focus", True)))
        s_group.add(self._strict_row)

        self._private_row = Adw.EntryRow(title="Private Mode App (blank = full screen)")
        self._private_row.set_text(str(self._settings.get("private_app", "")))
        s_group.add(self._private_row)

        mode_list = ["dry-run", "guide", "drive"]
        self._mode_row = Adw.ComboRow(title="Session Mode", subtitle="Dry Run plans only; Drive moves mouse & keyboard (Esc×2 stops)")
        self._mode_row.set_model(Gtk.StringList.new(["Dry Run (Safe Plan Only)", "Guide (Point & Explain)", "Drive (Real Control)"]))
        cur_mode = str(self._settings.get("mode", "dry-run"))
        if cur_mode in mode_list:
            self._mode_row.set_selected(mode_list.index(cur_mode))
        attach_chevron_badge(self._mode_row)
        s_group.add(self._mode_row)

        notes_row = Adw.ActionRow(title="Memory, Notes & Logs", subtitle=str(Path.home() / ".windolive"))
        open_btn = Gtk.Button(label="Open Folder")
        open_btn.set_valign(Gtk.Align.CENTER)
        open_btn.connect("clicked", self._open_notes)
        notes_row.add_suffix(open_btn)
        s_group.add(notes_row)

        page.add(s_group)
        self.set_content(root)

    def _populate_models(self, preferred: str) -> None:
        idx = self._provider_row.get_selected()
        preset = config_store.PROVIDER_PRESETS[min(idx, len(config_store.PROVIDER_PRESETS) - 1)]
        models = preset["models"]
        self._model_row.set_model(Gtk.StringList.new(models))
        if preferred in models:
            self._model_row.set_selected(models.index(preferred))
            self._custom_model.set_text("")
        elif preferred:
            self._model_row.set_selected(0)
            self._custom_model.set_text(preferred)
        else:
            self._model_row.set_selected(0)
            self._custom_model.set_text("")
        key_env = preset.get("key_env") or ""
        if key_env:
            existing = config_store.load_secrets().get(key_env, "")
            self._key_row.set_text(existing)
            self._key_row.set_sensitive(True)
            self._key_row.set_title(f"{key_env} (saved 0600)")
        else:
            self._key_row.set_text("")
            self._key_row.set_sensitive(False)
            self._key_row.set_title("No API key required (keyless local bridge)")

    def _open_notes(self, _btn) -> None:
        target = Path.home() / ".windolive"
        target.mkdir(parents=True, exist_ok=True)
        subprocess.Popen(["xdg-open", str(target)], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    def _save(self, _btn) -> None:
        p_idx = self._provider_row.get_selected()
        preset = config_store.PROVIDER_PRESETS[p_idx]
        m_idx = self._model_row.get_selected()
        custom = self._custom_model.get_text().strip()
        model = custom or preset["models"][m_idx]
        key_env = preset.get("key_env") or ""
        if key_env:
            config_store.save_secret(key_env, self._key_row.get_text())

        mode_list = ["dry-run", "guide", "drive"]
        updated = dict(self._settings)
        updated["provider"] = f"{preset['id']}:{model}"
        updated["decider"] = config_store.DECIDER_PRESETS[self._decider_row.get_selected()][0]
        updated["stt_language"] = config_store.STT_LANGUAGES[self._lang_row.get_selected()][0]
        updated["speak_replies"] = self._speak_row.get_active()
        updated["confirmations"] = self._confirm_row.get_active()
        updated["ask_unknown_focus"] = self._strict_row.get_active()
        updated["private_app"] = self._private_row.get_text().strip()
        updated["mode"] = mode_list[self._mode_row.get_selected()]
        config_store.write_config(updated)
        self._on_apply(updated)
        self.close()


class WindoliveApp(Adw.Application):
    def __init__(self) -> None:
        super().__init__(application_id="io.windolive.LinuxApp")
        self.settings = config_store.ensure_default_config()
        self.voice = VoiceEngine()
        self.bridge_proc: subprocess.Popen[str] | None = None
        self.tray_proc: subprocess.Popen[bytes] | None = None
        self.win: Adw.ApplicationWindow | None = None
        self._settings_win: SettingsDialog | None = None
        self._pending_confirm_id: str | None = None
        self._log_lines: list[str] = []
        self._ipc_sock: socket.socket | None = None
        self._shutting_down = False

    def do_startup(self) -> None:
        Adw.Application.do_startup(self)
        Adw.StyleManager.get_default().set_color_scheme(Adw.ColorScheme.FORCE_DARK)
        provider = Gtk.CssProvider()
        provider.load_from_data(FLUID_GLASS_CSS.encode("utf-8"))
        display = Gdk.Display.get_default()
        if display is not None:
            Gtk.StyleContext.add_provider_for_display(
                display, provider, Gtk.STYLE_PROVIDER_PRIORITY_USER
            )

    def do_activate(self) -> None:
        if self.win is not None:
            self.win.present()
            return
        self._build_hud()
        self._start_ipc_server()
        self._start_tray()
        self._start_bridge()
        assert self.win is not None
        self.win.present()

    def _build_hud(self) -> None:
        win = Adw.ApplicationWindow(application=self, title="WINDOLIVE")
        win.add_css_class("hud-window")
        win.set_decorated(False)
        win.set_resizable(False)
        win.set_default_size(860, -1)
        win.connect("close-request", self._on_close_request)

        outer = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        outer.add_css_class("hud-outer")

        pill = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
        pill.add_css_class("glass-pill")

        # Top control row
        top = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)

        # Drag handle region (brand + dot)
        handle = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=7)
        self._status_dot = Gtk.Box()
        self._status_dot.set_valign(Gtk.Align.CENTER)
        self._status_dot.add_css_class("status-dot")
        self._status_dot.add_css_class("thinking")
        handle.append(self._status_dot)

        brand = Gtk.Label(label="WINDOLIVE")
        brand.add_css_class("brand-label")
        handle.append(brand)

        drag = Gtk.GestureClick()
        drag.set_button(1)
        drag.connect("pressed", self._begin_window_drag)
        handle.add_controller(drag)
        top.append(handle)

        # Mode cycle pill
        self._mode_btn = Gtk.Button(label=self._mode_label())
        self._mode_btn.add_css_class("mode-btn")
        self._update_mode_style()
        self._mode_btn.set_tooltip_text("Click to cycle Dry Run / Guide / Drive")
        self._mode_btn.connect("clicked", lambda *_: self._cycle_mode())
        top.append(self._mode_btn)

        # Command entry (generous width!)
        self._entry = Gtk.Entry()
        self._entry.set_hexpand(True)
        self._entry.set_width_chars(30)
        self._entry.set_placeholder_text("Ask WINDOLIVE to see or do anything… (AR / EN)")
        self._entry.add_css_class("cmd-entry")
        self._entry.connect("activate", self._on_submit)
        top.append(self._entry)

        # Send button
        send_btn = Gtk.Button()
        send_btn.set_icon_name("paper-plane-symbolic" if self._has_icon("paper-plane-symbolic") else "go-next-symbolic")
        send_btn.add_css_class("icon-pill")
        send_btn.add_css_class("send-btn")
        send_btn.set_tooltip_text("Send command")
        send_btn.connect("clicked", self._on_submit)
        top.append(send_btn)

        # Mic button
        self._mic_btn = Gtk.Button()
        self._mic_btn.set_icon_name("audio-input-microphone-symbolic")
        self._mic_btn.add_css_class("icon-pill")
        self._mic_btn.set_tooltip_text("Talk (Whisper AR+EN via :8178)")
        self._mic_btn.connect("clicked", lambda *_: self._toggle_mic())
        top.append(self._mic_btn)

        # Stop button
        stop_btn = Gtk.Button()
        stop_btn.set_icon_name("process-stop-symbolic")
        stop_btn.add_css_class("icon-pill")
        stop_btn.add_css_class("stop-btn")
        stop_btn.set_tooltip_text("Stop & release keys (Esc×2)")
        stop_btn.connect("clicked", lambda *_: self._send_stop())
        top.append(stop_btn)

        # Drawer toggle chevron (go-down-symbolic / go-up-symbolic)
        self._drawer_btn = Gtk.Button()
        self._drawer_btn.set_icon_name("go-down-symbolic")
        self._drawer_btn.add_css_class("icon-pill")
        self._drawer_btn.set_tooltip_text("Show / hide live steps")
        self._drawer_btn.connect("clicked", lambda *_: self._toggle_drawer())
        top.append(self._drawer_btn)

        # Settings button
        settings_btn = Gtk.Button()
        settings_btn.set_icon_name("emblem-system-symbolic")
        settings_btn.add_css_class("icon-pill")
        settings_btn.set_tooltip_text("Settings")
        settings_btn.connect("clicked", lambda *_: self._open_settings())
        top.append(settings_btn)

        # Hide to tray button
        hide_btn = Gtk.Button()
        hide_btn.set_icon_name("window-minimize-symbolic")
        hide_btn.add_css_class("icon-pill")
        hide_btn.set_tooltip_text("Hide to tray")
        hide_btn.connect("clicked", lambda *_: win.set_visible(False))
        top.append(hide_btn)

        pill.append(top)

        # Compact status caption + provider badge
        footer = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        self._status_label = Gtk.Label(label="Starting native Linux bridge & brain…", xalign=0.0, hexpand=True)
        self._status_label.set_ellipsize(3)  # PANGO_ELLIPSIZE_END
        self._status_label.add_css_class("status-line")
        footer.append(self._status_label)

        self._provider_badge = Gtk.Label(label=self._short_provider())
        self._provider_badge.add_css_class("provider-badge")
        footer.append(self._provider_badge)
        pill.append(footer)

        # Inline risky-action confirmation banner
        self._confirm_rev = Gtk.Revealer()
        confirm_card = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=10)
        confirm_card.add_css_class("confirm-card")
        c_texts = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2, hexpand=True)
        c_title = Gtk.Label(label="Safety Gate — Confirmation Required", xalign=0.0)
        c_title.add_css_class("confirm-title")
        self._confirm_body = Gtk.Label(label="", xalign=0.0, wrap=True)
        self._confirm_body.add_css_class("confirm-body")
        c_texts.append(c_title)
        c_texts.append(self._confirm_body)
        confirm_card.append(c_texts)

        allow_btn = Gtk.Button(label="Allow Once")
        allow_btn.add_css_class("allow-btn")
        allow_btn.connect("clicked", lambda *_: self._reply_confirm(True))
        deny_btn = Gtk.Button(label="Deny")
        deny_btn.add_css_class("deny-btn")
        deny_btn.connect("clicked", lambda *_: self._reply_confirm(False))
        confirm_card.append(allow_btn)
        confirm_card.append(deny_btn)
        self._confirm_rev.set_child(confirm_card)
        pill.append(self._confirm_rev)

        # Collapsible live step drawer
        self._drawer_rev = Gtk.Revealer()
        drawer_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        drawer_box.add_css_class("log-drawer")
        scroller = Gtk.ScrolledWindow()
        scroller.set_min_content_height(130)
        scroller.set_max_content_height(220)
        self._log_view = Gtk.TextView(editable=False, cursor_visible=False, wrap_mode=Gtk.WrapMode.WORD_CHAR)
        self._log_view.add_css_class("log-text")
        scroller.set_child(self._log_view)
        drawer_box.append(scroller)
        self._drawer_rev.set_child(drawer_box)
        pill.append(self._drawer_rev)

        outer.append(pill)
        win.set_content(outer)
        self.win = win

    def _has_icon(self, name: str) -> bool:
        display = Gdk.Display.get_default()
        if display is None:
            return False
        return Gtk.IconTheme.get_for_display(display).has_icon(name)

    def _begin_window_drag(self, gesture: Gtk.GestureClick, _n: int, x: float, y: float) -> None:
        if self.win is None:
            return
        surf = self.win.get_surface()
        if surf is not None and hasattr(surf, "begin_move"):
            dev = gesture.get_current_event_device()
            ev = gesture.get_current_event()
            if dev is not None and ev is not None:
                surf.begin_move(dev, 1, x, y, ev.get_time())

    def _short_provider(self) -> str:
        raw = str(self.settings.get("provider", ""))
        vendor, _, model = raw.partition(":")
        short_m = model.split("/")[-1]
        return f"{short_m}" if model else vendor

    def _mode_label(self) -> str:
        m = str(self.settings.get("mode", "dry-run"))
        return {"dry-run": "Dry Run", "guide": "Guide", "drive": "Drive"}.get(m, m)

    def _update_mode_style(self) -> None:
        for cls in ("drive", "guide"):
            self._mode_btn.remove_css_class(cls)
        m = str(self.settings.get("mode", "dry-run"))
        if m in ("drive", "guide"):
            self._mode_btn.add_css_class(m)
        self._mode_btn.set_label(self._mode_label())

    def _set_status(self, state: str, detail: str) -> None:
        for cls in ("idle", "thinking", "acting", "listening", "confirming", "error", "stopped"):
            self._status_dot.remove_css_class(cls)
        self._status_dot.add_css_class(state if state in ("idle", "thinking", "acting", "listening", "confirming", "error", "stopped") else "idle")
        self._status_label.set_text(detail[:160])

    def _append_log(self, msg: str) -> None:
        ts = time.strftime("%H:%M:%S")
        self._log_lines.append(f"[{ts}] {msg}")
        if len(self._log_lines) > 120:
            self._log_lines = self._log_lines[-120:]
        buf = self._log_view.get_buffer()
        buf.set_text("\n".join(self._log_lines))
        end_iter = buf.get_end_iter()
        self._log_view.scroll_to_iter(end_iter, 0.0, False, 0.0, 1.0)

    def _toggle_drawer(self) -> None:
        show = not self._drawer_rev.get_reveal_child()
        self._drawer_rev.set_reveal_child(show)
        self._drawer_btn.set_icon_name("go-up-symbolic" if show else "go-down-symbolic")

    def _cycle_mode(self) -> None:
        order = ["dry-run", "guide", "drive"]
        cur = str(self.settings.get("mode", "dry-run"))
        nxt = order[(order.index(cur) + 1) % len(order)] if cur in order else "dry-run"
        self._set_mode(nxt)

    def _set_mode(self, mode: str) -> None:
        self.settings["mode"] = mode
        config_store.write_config(self.settings)
        self._update_mode_style()
        self._send_bridge({"cmd": "mode", "mode": mode, "private": self.settings.get("private_app") or None})
        self._append_log(f"Switched mode -> {mode}")

    def _send_bridge(self, payload: dict[str, Any]) -> None:
        proc = self.bridge_proc
        if proc is None or proc.poll() is not None or proc.stdin is None:
            return
        try:
            proc.stdin.write(json.dumps(payload) + "\n")
            proc.stdin.flush()
        except OSError:
            pass

    def _on_submit(self, _widget) -> None:
        text = self._entry.get_text().strip()
        if not text:
            return
        self._entry.set_text("")
        self._append_log(f"You: {text}")
        self._set_status("thinking", f"Planning: {text}")
        self._send_bridge({"cmd": "text", "text": text})

    def _toggle_mic(self) -> None:
        if self.voice.recording:
            self._mic_btn.remove_css_class("active-mic")
            self._set_status("thinking", "Transcribing voice…")
            lang = str(self.settings.get("stt_language") or "")

            def worker() -> None:
                text = self.voice.stop_recording_and_transcribe(language=lang)
                GLib.idle_add(self._on_transcript, text)

            threading.Thread(target=worker, daemon=True).start()
        else:
            ok = self.voice.start_recording(
                max_seconds=30.0,
                on_auto_stop=lambda: GLib.idle_add(self._toggle_mic),
            )
            if ok:
                self._mic_btn.add_css_class("active-mic")
                self._set_status("listening", "Listening… click mic again to send")
            else:
                self._set_status("error", "No mic recorder found (pw-record / arecord)")

    def _on_transcript(self, text: str) -> None:
        if not text:
            self._set_status("idle", "No speech heard")
            return
        self._append_log(f"Heard: {text}")
        self._set_status("thinking", f"Heard: {text}")
        self._send_bridge({"cmd": "text", "text": text})

    def _send_stop(self) -> None:
        self.voice.stop_all()
        self._mic_btn.remove_css_class("active-mic")
        self._confirm_rev.set_reveal_child(False)
        self._pending_confirm_id = None
        self._send_bridge({"cmd": "stop"})
        self._set_status("stopped", "Stopped (Esc×2)")
        self._append_log("Stop signal sent — all keys released.")

    def _reply_confirm(self, allow: bool) -> None:
        cid = self._pending_confirm_id
        self._pending_confirm_id = None
        self._confirm_rev.set_reveal_child(False)
        if cid:
            self._send_bridge({"cmd": "confirm", "id": cid, "allow": allow})
            self._append_log(f"Confirmation {cid}: {'ALLOWED' if allow else 'DENIED'}")
            self._set_status("acting" if allow else "stopped", "Allowed once" if allow else "Denied")

    def _open_settings(self) -> None:
        if self._settings_win is not None:
            self._settings_win.present()
            return
        self._settings_win = SettingsDialog(self.win, self.settings, self._on_settings_applied)
        self._settings_win.connect("close-request", lambda *_: setattr(self, "_settings_win", None) or False)
        self._settings_win.present()

    def _on_settings_applied(self, updated: dict[str, Any]) -> None:
        self.settings = updated
        self._provider_badge.set_text(self._short_provider())
        self._update_mode_style()
        self._append_log(f"Restarting with {updated['provider']} (decider={updated['decider']})")
        self._restart_bridge()

    def _start_bridge(self) -> None:
        if not RUST_BIN.is_file():
            self._set_status("error", f"Missing Rust binary: {RUST_BIN}")
            self._append_log(f"ERROR: build {RUST_BIN} first")
            return
        env = config_store.build_runtime_env(self.settings)
        cmd = [str(RUST_BIN), "--ui-bridge", "--mode", str(self.settings.get("mode", "dry-run"))]
        priv = str(self.settings.get("private_app") or "").strip()
        if priv:
            cmd.extend(["--private", priv])
        try:
            proc = subprocess.Popen(
                cmd,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
                bufsize=1,
                env=env,
            )
        except OSError as exc:
            self._set_status("error", f"Failed to start windolive-linux: {exc}")
            return
        self.bridge_proc = proc

        def read_stdout() -> None:
            assert proc.stdout is not None
            for line in proc.stdout:
                line = line.strip()
                if not line:
                    continue
                try:
                    ev = json.loads(line)
                except ValueError:
                    GLib.idle_add(self._append_log, line)
                    continue
                GLib.idle_add(self._handle_bridge_event, ev)

        def read_stderr() -> None:
            assert proc.stderr is not None
            for line in proc.stderr:
                s = line.strip()
                if s:
                    GLib.idle_add(self._append_log, f"[stderr] {s}")

        threading.Thread(target=read_stdout, daemon=True).start()
        threading.Thread(target=read_stderr, daemon=True).start()

    def _stop_bridge(self) -> None:
        proc = self.bridge_proc
        self.bridge_proc = None
        if proc is None:
            return
        if proc.poll() is None:
            try:
                if proc.stdin is not None:
                    proc.stdin.write(json.dumps({"cmd": "quit"}) + "\n")
                    proc.stdin.flush()
                    proc.stdin.close()
            except OSError:
                pass
            try:
                proc.wait(timeout=2.5)
            except subprocess.TimeoutExpired:
                proc.terminate()
                try:
                    proc.wait(timeout=1.0)
                except subprocess.TimeoutExpired:
                    proc.kill()

    def _restart_bridge(self) -> None:
        self._stop_bridge()
        self._set_status("thinking", "Restarting WINDOLIVE brain…")
        GLib.timeout_add(300, lambda: (self._start_bridge(), False)[1])

    def _handle_bridge_event(self, ev: dict[str, Any]) -> None:
        kind = ev.get("ev", "")
        if kind == "ready":
            mode = ev.get("mode", "dry-run")
            self._set_status("idle", f"Ready ({mode}) · {self._short_provider()} · Laya gate active")
            self._append_log(f"Connected to brain ({ev.get('brain', '')}) in {mode} mode.")
        elif kind == "state":
            self._set_status(str(ev.get("status", "idle")), str(ev.get("detail", "")))
        elif kind == "label":
            detail = ev.get("detail") or ""
            txt = f"{ev.get('text', '')}" + (f" — {detail}" if detail else "")
            self._append_log(f"Status: {txt}")
        elif kind == "commands":
            lines = ev.get("lines") or []
            for ln in lines:
                self._append_log(f"Step: {ln}")
        elif kind == "say":
            text = str(ev.get("text", "")).strip()
            if text:
                self._append_log(f"WINDOLIVE: {text}")
                self._set_status("idle", text)
                if self.settings.get("speak_replies", True):
                    self.voice.speak_async(text)
        elif kind == "confirm_request":
            self._pending_confirm_id = str(ev.get("id", ""))
            reason = str(ev.get("reason") or ev.get("action") or "Risky action")
            self._confirm_body.set_text(reason)
            self._confirm_rev.set_reveal_child(True)
            self._set_status("confirming", f"Confirm: {reason[:70]}")
            if self.win is not None:
                self.win.set_visible(True)
                self.win.present()
        elif kind == "task":
            self._append_log(f"Task [{ev.get('status')}]: {ev.get('summary')}")
        elif kind == "error":
            msg = str(ev.get("message", "Unknown error"))
            self._set_status("error", msg)
            self._append_log(f"ERROR [{ev.get('code')}]: {msg}")

    def _start_ipc_server(self) -> None:
        path = sock_path()
        try:
            if os.path.exists(path):
                os.unlink(path)
        except OSError:
            pass
        srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        srv.bind(path)
        os.chmod(path, 0o600)
        srv.listen(4)
        self._ipc_sock = srv

        def accept_loop() -> None:
            while not self._shutting_down:
                try:
                    conn, _ = srv.accept()
                except OSError:
                    break
                with conn:
                    conn.settimeout(1.0)
                    try:
                        raw = conn.recv(2048).decode("utf-8", errors="ignore").strip()
                        if raw:
                            cmd = json.loads(raw).get("cmd", "")
                            GLib.idle_add(self._handle_ipc, cmd)
                    except (OSError, ValueError):
                        pass

        threading.Thread(target=accept_loop, daemon=True).start()

    def _handle_ipc(self, cmd: str) -> None:
        if cmd == "toggle_hud" and self.win is not None:
            vis = not self.win.get_visible()
            self.win.set_visible(vis)
            if vis:
                self.win.present()
        elif cmd == "talk":
            if self.win is not None:
                self.win.set_visible(True)
                self.win.present()
            self._toggle_mic()
        elif cmd == "open_settings":
            if self.win is not None:
                self.win.set_visible(True)
                self.win.present()
            self._open_settings()
        elif cmd == "toggle_drive":
            cur = str(self.settings.get("mode", "dry-run"))
            self._set_mode("dry-run" if cur == "drive" else "drive")
        elif cmd == "stop":
            self._send_stop()
        elif cmd == "hide_for_capture" and self.win is not None:
            self.win.set_visible(False)
        elif cmd == "show_after_capture" and self.win is not None:
            self.win.set_visible(True)
        elif cmd == "quit":
            self._shutdown()

    def _start_tray(self) -> None:
        if not TRAY_SCRIPT.is_file():
            return
        try:
            self.tray_proc = subprocess.Popen(
                ["/usr/bin/python3", str(TRAY_SCRIPT), str(os.getpid())],
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
        except OSError:
            pass

    def _on_close_request(self, _win) -> bool:
        self._shutdown()
        return False

    def _shutdown(self) -> None:
        if self._shutting_down:
            return
        self._shutting_down = True
        self.voice.stop_all()
        self._stop_bridge()
        if self.tray_proc is not None and self.tray_proc.poll() is None:
            self.tray_proc.terminate()
        if self._ipc_sock is not None:
            try:
                self._ipc_sock.close()
            except OSError:
                pass
        path = sock_path()
        try:
            if os.path.exists(path):
                os.unlink(path)
        except OSError:
            pass
        self.quit()


def main() -> int:
    app = WindoliveApp()
    signal.signal(signal.SIGTERM, lambda *_: GLib.idle_add(app._shutdown))
    signal.signal(signal.SIGINT, lambda *_: GLib.idle_add(app._shutdown))
    return app.run(sys.argv)


if __name__ == "__main__":
    raise SystemExit(main())
