#!/usr/bin/python3
"""LinuxLive — Native GTK4 / Libadwaita desktop app following GNOME HIG.

Runs strictly under Cairo software rendering (GSK_RENDERER=cairo,
VK_DRIVER_FILES=/dev/null, VK_ICD_FILENAMES=/dev/null) -> 0 MiB NVIDIA VRAM.
Spawns the native Rust client (`windolive-linux --ui-bridge`), optional Android
Companion WebSocket brain (`windolive-brain serve`), and the isolated GTK3 tray
helper (`tray.py`).
"""

from __future__ import annotations

import json
import os
import shutil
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
from gi.repository import Adw, Gdk, GLib, Gtk  # noqa: E402

APP_DIR = Path(__file__).resolve().parent
REPO_DIR = APP_DIR.parent
sys.path.insert(0, str(APP_DIR))

import config_store  # noqa: E402
from voice import VoiceEngine  # noqa: E402

RUST_BIN = Path(
    os.environ["LINUXLIVE_RUST_BIN"]
    if os.environ.get("LINUXLIVE_RUST_BIN")
    else str(REPO_DIR / "clients" / "target" / "release" / "windolive-linux")
)
BRAIN_PY = Path(
    os.environ["LINUXLIVE_BRAIN_PY"]
    if os.environ.get("LINUXLIVE_BRAIN_PY")
    else str(REPO_DIR / ".venv" / "bin" / "python")
)
ADB_BRIDGE = Path(
    os.environ["LINUXLIVE_ADB_BRIDGE"]
    if os.environ.get("LINUXLIVE_ADB_BRIDGE")
    else str(REPO_DIR / "clients" / "android" / "adb_bridge.py")
)
TRAY_SCRIPT = APP_DIR / "tray.py"
ICON_PNG = Path(
    os.environ["LINUXLIVE_ICON_PNG"]
    if os.environ.get("LINUXLIVE_ICON_PNG")
    else str(REPO_DIR / "assets" / "linuxlive-icon.png")
)

GNOME_HIG_CSS = """
/* Explicit opaque Libadwaita surfaces so custom host gtk.css never bleeds through. */
window.linuxlive-win.scheme-dark,
window.linuxlive-win.scheme-dark > contents,
window.linuxlive-win.scheme-dark toolbarview,
window.linuxlive-win.scheme-dark viewstack,
window.linuxlive-win.scheme-dark scrolledwindow,
window.linuxlive-win.scheme-dark viewport,
window.linuxlive-win.scheme-dark preferencespage {
    background-color: #1e1e24;
    background-image: none;
    color: #f6f7fb;
}
window.linuxlive-win.scheme-dark headerbar {
    background-color: #26262e;
    background-image: none;
    border-bottom: 1px solid rgba(255, 255, 255, 0.08);
    color: #f6f7fb;
}
window.linuxlive-win.scheme-dark list.boxed-list {
    background-color: #292933;
    border: 1px solid rgba(255, 255, 255, 0.07);
    border-radius: 12px;
}
window.linuxlive-win.scheme-dark list.boxed-list > row {
    background-color: transparent;
    color: #f6f7fb;
}
window.linuxlive-win.scheme-dark .card-surface {
    background-color: #292933;
    border: 1px solid rgba(255, 255, 255, 0.08);
    border-radius: 12px;
}
window.linuxlive-win.scheme-dark .composer-dock {
    background-color: #26262e;
    border-top: 1px solid rgba(255, 255, 255, 0.08);
}

window.linuxlive-win.scheme-light,
window.linuxlive-win.scheme-light > contents,
window.linuxlive-win.scheme-light toolbarview,
window.linuxlive-win.scheme-light viewstack,
window.linuxlive-win.scheme-light scrolledwindow,
window.linuxlive-win.scheme-light viewport,
window.linuxlive-win.scheme-light preferencespage {
    background-color: #fafafa;
    background-image: none;
    color: #1e2024;
}
window.linuxlive-win.scheme-light headerbar {
    background-color: #ffffff;
    background-image: none;
    border-bottom: 1px solid rgba(0, 0, 0, 0.09);
    color: #1e2024;
}
window.linuxlive-win.scheme-light list.boxed-list {
    background-color: #ffffff;
    border: 1px solid rgba(0, 0, 0, 0.08);
    border-radius: 12px;
}
window.linuxlive-win.scheme-light list.boxed-list > row {
    background-color: transparent;
    color: #1e2024;
}
window.linuxlive-win.scheme-light .card-surface {
    background-color: #ffffff;
    border: 1px solid rgba(0, 0, 0, 0.08);
    border-radius: 12px;
}
window.linuxlive-win.scheme-light .composer-dock {
    background-color: #ffffff;
    border-top: 1px solid rgba(0, 0, 0, 0.09);
}

.status-pill {
    padding: 4px 10px;
    border-radius: 999px;
    font-size: 12px;
    font-weight: 600;
}
.scheme-dark .status-pill {
    background-color: rgba(255, 255, 255, 0.07);
    color: #dbeafe;
}
.scheme-light .status-pill {
    background-color: rgba(0, 0, 0, 0.06);
    color: #1e293b;
}

.status-dot {
    min-width: 9px;
    min-height: 9px;
    border-radius: 999px;
    background-color: #0ea5e9;
}
.status-dot.idle { background-color: #2ec27e; }
.status-dot.thinking { background-color: #9141ac; }
.status-dot.acting { background-color: #3584e4; }
.status-dot.listening { background-color: #e01b24; }
.status-dot.confirming { background-color: #e5a50a; }
.status-dot.error { background-color: #e01b24; }
.status-dot.stopped { background-color: #ff7800; }

.provider-pill {
    border-radius: 999px;
    padding: 4px 11px;
    font-size: 12px;
    font-weight: 600;
}
.scheme-dark .provider-pill {
    background-color: rgba(14, 165, 233, 0.16);
    color: #7dd3fc;
}
.scheme-light .provider-pill {
    background-color: rgba(2, 132, 199, 0.12);
    color: #0369a1;
}

.timeline-row {
    padding: 10px 14px;
}
.timeline-tag {
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.4px;
}
.timeline-tag.you { color: #3584e4; }
.timeline-tag.assistant { color: #2ec27e; }
.timeline-tag.step { color: #0ea5e9; }
.timeline-tag.safety { color: #e5a50a; }
.timeline-tag.error { color: #e01b24; }
.timeline-time {
    font-size: 11px;
    opacity: 0.58;
}
.timeline-body {
    font-size: 13px;
}
.timeline-mono {
    font-family: monospace;
    font-size: 12px;
}

.confirm-card {
    border-radius: 12px;
    padding: 12px 16px;
}
.scheme-dark .confirm-card {
    background-color: #362814;
    border: 1px solid #e5a50a;
}
.scheme-light .confirm-card {
    background-color: #fef3c7;
    border: 1px solid #d97706;
}

.suggestion-pill {
    border-radius: 999px;
    padding: 6px 14px;
    font-size: 12px;
}

.combo-chevron-badge {
    border-radius: 999px;
    min-width: 22px;
    min-height: 22px;
    margin-left: 6px;
    padding: 2px;
}
.scheme-dark .combo-chevron-badge {
    background-color: rgba(255, 255, 255, 0.08);
}
.scheme-light .combo-chevron-badge {
    background-color: rgba(0, 0, 0, 0.06);
}

/* Host GTK theme hides pan-down-symbolic; hide the empty slot and draw go-down-symbolic. */
image.dropdown-arrow {
    opacity: 0;
    min-width: 0;
    min-height: 0;
}
"""


def sock_path() -> str:
    runtime = os.environ.get("XDG_RUNTIME_DIR") or "/tmp"
    return os.path.join(runtime, "linuxlive-ui.sock")


def detect_lan_ip() -> str:
    """Best-effort LAN IP without transmitting any packets."""
    try:
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
            s.connect(("192.0.2.1", 80))
            return s.getsockname()[0]
    except OSError:
        return "127.0.0.1"


def attach_chevron_badge(row: Adw.ComboRow) -> None:
    """Attach a crisp visible go-down-symbolic badge (host theme hides pan-down-symbolic)."""
    badge = Gtk.Image.new_from_icon_name("go-down-symbolic")
    badge.set_pixel_size(14)
    badge.add_css_class("combo-chevron-badge")
    badge.set_valign(Gtk.Align.CENTER)
    row.add_suffix(badge)


class LinuxLiveApp(Adw.Application):
    def __init__(self) -> None:
        super().__init__(application_id="io.linuxlive.LinuxApp")
        self.settings = config_store.ensure_default_config()
        self.voice = VoiceEngine(env_provider=lambda: config_store.build_runtime_env(self.settings))
        self.bridge_proc: subprocess.Popen[str] | None = None
        self.android_brain_proc: subprocess.Popen[str] | None = None
        self.tray_proc: subprocess.Popen[bytes] | None = None

        self.win: Adw.ApplicationWindow | None = None
        self._toast_overlay: Adw.ToastOverlay | None = None
        self._view_stack: Adw.ViewStack | None = None
        self._drive_banner: Adw.Banner | None = None

        self._pending_confirm_id: str | None = None
        self._timeline_items: list[tuple[str, str, str, str]] = []
        self._ipc_sock: socket.socket | None = None
        self._shutting_down = False
        self._updating_mode_ui = False
        self._updating_android_ui = False

    def do_startup(self) -> None:
        Adw.Application.do_startup(self)
        self._apply_color_scheme(str(self.settings.get("color_scheme", "dark")), update_window=False)
        provider = Gtk.CssProvider()
        provider.load_from_data(GNOME_HIG_CSS.encode("utf-8"))
        display = Gdk.Display.get_default()
        if display is not None:
            Gtk.StyleContext.add_provider_for_display(display, provider, Gtk.STYLE_PROVIDER_PRIORITY_USER)

    def do_activate(self) -> None:
        if self.win is not None:
            self.win.present()
            return
        self._build_window()
        self._start_ipc_server()
        self._start_tray()
        self._start_bridge()
        if self.settings.get("android_server_enabled", False):
            self._start_android_brain()
        assert self.win is not None
        self.win.present()

    def _effective_dark(self, scheme: str) -> bool:
        if scheme == "light":
            return False
        if scheme == "dark":
            return True
        return Adw.StyleManager.get_default().get_dark()

    def _apply_color_scheme(self, scheme: str, update_window: bool = True) -> None:
        mgr = Adw.StyleManager.get_default()
        if scheme == "light":
            mgr.set_color_scheme(Adw.ColorScheme.FORCE_LIGHT)
        elif scheme == "system":
            mgr.set_color_scheme(Adw.ColorScheme.DEFAULT)
        else:
            mgr.set_color_scheme(Adw.ColorScheme.FORCE_DARK)
        if update_window and self.win is not None:
            self.win.remove_css_class("scheme-dark")
            self.win.remove_css_class("scheme-light")
            self.win.add_css_class("scheme-dark" if self._effective_dark(scheme) else "scheme-light")

    def _toast(self, message: str) -> None:
        if self._toast_overlay is not None:
            self._toast_overlay.add_toast(Adw.Toast.new(message))

    def _build_window(self) -> None:
        win = Adw.ApplicationWindow(application=self, title="LinuxLive")
        win.set_default_size(880, 640)
        win.set_size_request(640, 480)
        win.add_css_class("linuxlive-win")
        win.add_css_class(
            "scheme-dark" if self._effective_dark(str(self.settings.get("color_scheme", "dark"))) else "scheme-light"
        )
        win.connect("close-request", self._on_close_request)
        if ICON_PNG.is_file():
            win.set_icon_name("linuxlive")

        self._toast_overlay = Adw.ToastOverlay()
        toolbar_view = Adw.ToolbarView()
        toolbar_view.set_top_bar_style(Adw.ToolbarStyle.RAISED)

        header = Adw.HeaderBar()

        # Left status pill in header
        status_pill = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=7)
        status_pill.add_css_class("status-pill")
        status_pill.set_valign(Gtk.Align.CENTER)
        self._status_dot = Gtk.Box()
        self._status_dot.set_valign(Gtk.Align.CENTER)
        self._status_dot.add_css_class("status-dot")
        self._status_dot.add_css_class("thinking")
        status_pill.append(self._status_dot)
        self._header_status = Gtk.Label(label="Starting…")
        self._header_status.set_ellipsize(3)
        self._header_status.set_max_width_chars(18)
        status_pill.append(self._header_status)
        header.pack_start(status_pill)

        # Center GNOME HIG ViewSwitcher
        stack = Adw.ViewStack()
        self._view_stack = stack
        switcher = Adw.ViewSwitcher()
        switcher.set_stack(stack)
        switcher.set_policy(Adw.ViewSwitcherPolicy.WIDE)
        header.set_title_widget(switcher)

        # Right utility buttons
        self._stop_btn = Gtk.Button(icon_name="media-playback-stop-symbolic")
        self._stop_btn.set_tooltip_text("Stop active task & release keys (Esc×2)")
        self._stop_btn.connect("clicked", lambda *_: self._send_stop())
        header.pack_end(self._stop_btn)

        hide_btn = Gtk.Button(icon_name="view-conceal-symbolic")
        hide_btn.set_tooltip_text("Hide to system tray")
        hide_btn.connect("clicked", lambda *_: win.set_visible(False))
        header.pack_end(hide_btn)

        toolbar_view.add_top_bar(header)

        # Drive-mode warning banner (GNOME HIG Adw.Banner)
        banner = Adw.Banner(
            title="Drive mode active — LinuxLive can control mouse & keyboard. Press Esc twice to stop.",
            button_label="Switch to Dry Run",
        )
        banner.set_revealed(self.settings.get("mode") == "drive")
        banner.connect("button-clicked", lambda *_: self._set_mode("dry-run"))
        self._drive_banner = banner

        root_col = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        root_col.append(banner)

        # 3 Native Tabs
        stack.add_titled_with_icon(self._build_live_tab(), "live", "Live", "computer-symbolic")
        stack.add_titled_with_icon(self._build_android_tab(), "android", "Android", "phone-symbolic")
        stack.add_titled_with_icon(self._build_settings_tab(), "settings", "Settings", "emblem-system-symbolic")
        stack.set_vexpand(True)
        root_col.append(stack)

        toolbar_view.set_content(root_col)
        self._toast_overlay.set_child(toolbar_view)
        win.set_content(self._toast_overlay)
        self.win = win

    # ------------------------------------------------------------ Tab 1: Live
    def _build_live_tab(self) -> Gtk.Widget:
        page = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)

        # Top control strip
        top_clamp = Adw.Clamp(maximum_size=760)
        top_strip = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=12)
        top_strip.set_margin_top(14)
        top_strip.set_margin_bottom(8)
        top_strip.set_margin_start(16)
        top_strip.set_margin_end(16)

        linked = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL)
        linked.add_css_class("linked")
        self._mode_buttons: dict[str, Gtk.ToggleButton] = {}
        first_btn: Gtk.ToggleButton | None = None
        for mode_id, label in (("dry-run", "Dry Run"), ("guide", "Guide"), ("drive", "Drive")):
            btn = Gtk.ToggleButton(label=label)
            if first_btn is None:
                first_btn = btn
            else:
                btn.set_group(first_btn)
            btn.connect("toggled", self._on_mode_toggled, mode_id)
            linked.append(btn)
            self._mode_buttons[mode_id] = btn
        self._sync_mode_buttons()
        top_strip.append(linked)

        spacer = Gtk.Box(hexpand=True)
        top_strip.append(spacer)

        self._provider_pill = Gtk.Label(label=self._short_provider())
        self._provider_pill.add_css_class("provider-pill")
        self._provider_pill.set_valign(Gtk.Align.CENTER)
        top_strip.append(self._provider_pill)

        clear_btn = Gtk.Button(label="Clear")
        clear_btn.add_css_class("flat")
        clear_btn.set_tooltip_text("Clear activity timeline")
        clear_btn.connect("clicked", lambda *_: self._clear_timeline())
        top_strip.append(clear_btn)

        top_clamp.set_child(top_strip)
        page.append(top_clamp)

        # Inline Safety Gate Confirmation Banner
        confirm_clamp = Adw.Clamp(maximum_size=760)
        self._confirm_rev = Gtk.Revealer()
        confirm_card = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=12)
        confirm_card.add_css_class("confirm-card")
        confirm_card.set_margin_start(16)
        confirm_card.set_margin_end(16)
        confirm_card.set_margin_bottom(8)

        warn_icon = Gtk.Image.new_from_icon_name("dialog-warning-symbolic")
        warn_icon.set_pixel_size(22)
        warn_icon.set_valign(Gtk.Align.CENTER)
        confirm_card.append(warn_icon)

        c_texts = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2, hexpand=True)
        c_title = Gtk.Label(label="Safety Gate — Confirmation Required", xalign=0.0)
        c_title.add_css_class("heading")
        self._confirm_body = Gtk.Label(label="", xalign=0.0, wrap=True)
        c_texts.append(c_title)
        c_texts.append(self._confirm_body)
        confirm_card.append(c_texts)

        allow_btn = Gtk.Button(label="Allow Once")
        allow_btn.add_css_class("suggested-action")
        allow_btn.set_valign(Gtk.Align.CENTER)
        allow_btn.connect("clicked", lambda *_: self._reply_confirm(True))
        allow_all_btn = Gtk.Button(label="Allow All")
        allow_all_btn.set_valign(Gtk.Align.CENTER)
        allow_all_btn.set_tooltip_text("Auto-approve all risky Safety Gate prompts (Esc×2 still stops)")
        allow_all_btn.connect("clicked", lambda *_: self._allow_all_from_prompt())
        deny_btn = Gtk.Button(label="Deny")
        deny_btn.add_css_class("destructive-action")
        deny_btn.set_valign(Gtk.Align.CENTER)
        deny_btn.connect("clicked", lambda *_: self._reply_confirm(False))
        confirm_card.append(allow_btn)
        confirm_card.append(allow_all_btn)
        confirm_card.append(deny_btn)

        self._confirm_rev.set_child(confirm_card)
        confirm_clamp.set_child(self._confirm_rev)
        page.append(confirm_clamp)

        # Center area: StatusPage (empty) <-> Scrolled timeline
        self._live_content_stack = Gtk.Stack(vexpand=True)
        self._live_content_stack.set_transition_type(Gtk.StackTransitionType.CROSSFADE)

        empty_status = Adw.StatusPage(
            icon_name="computer-symbolic",
            title="Ready on Linux",
            description=(
                "Type or speak a task in Arabic or English.\n"
                "Dry Run plans safely without touching your apps; Laya gates risky actions."
            ),
        )
        quick_box = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        quick_box.set_halign(Gtk.Align.CENTER)
        for prompt in ("Show desktop", "Take a screenshot", "Open Vivaldi"):
            pbtn = Gtk.Button(label=prompt)
            pbtn.add_css_class("pill")
            pbtn.add_css_class("suggestion-pill")
            pbtn.connect("clicked", lambda _b, txt=prompt: self._submit_text(txt))
            quick_box.append(pbtn)
        empty_status.set_child(quick_box)
        self._live_content_stack.add_named(empty_status, "empty")

        self._timeline_scroller = Gtk.ScrolledWindow(vexpand=True)
        tl_clamp = Adw.Clamp(maximum_size=760)
        tl_wrap = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
        tl_wrap.set_margin_top(6)
        tl_wrap.set_margin_bottom(14)
        tl_wrap.set_margin_start(16)
        tl_wrap.set_margin_end(16)

        self._timeline_list = Gtk.ListBox()
        self._timeline_list.set_selection_mode(Gtk.SelectionMode.NONE)
        self._timeline_list.add_css_class("boxed-list")
        tl_wrap.append(self._timeline_list)
        tl_clamp.set_child(tl_wrap)
        self._timeline_scroller.set_child(tl_clamp)
        self._live_content_stack.add_named(self._timeline_scroller, "timeline")
        self._live_content_stack.set_visible_child_name("empty")

        page.append(self._live_content_stack)

        # Docked GNOME composer bar
        dock = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        dock.add_css_class("composer-dock")
        comp_clamp = Adw.Clamp(maximum_size=760)
        comp = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        comp.set_margin_top(10)
        comp.set_margin_bottom(10)
        comp.set_margin_start(16)
        comp.set_margin_end(16)

        self._entry = Gtk.Entry()
        self._entry.set_hexpand(True)
        self._entry.set_placeholder_text("Ask LinuxLive anything… (AR / EN)")
        self._entry.connect("activate", lambda *_: self._on_submit())
        comp.append(self._entry)

        self._mic_btn = Gtk.Button(icon_name="audio-input-microphone-symbolic")
        self._mic_btn.add_css_class("pill")
        self._mic_btn.set_tooltip_text("Live Voice (AR+EN — acts immediately per sentence)")
        self._mic_btn.connect("clicked", lambda *_: self._toggle_mic())
        comp.append(self._mic_btn)

        send_btn = Gtk.Button(icon_name="go-next-symbolic")
        send_btn.add_css_class("suggested-action")
        send_btn.add_css_class("pill")
        send_btn.set_tooltip_text("Send task")
        send_btn.connect("clicked", lambda *_: self._on_submit())
        comp.append(send_btn)

        comp_clamp.set_child(comp)
        dock.append(comp_clamp)

        # Subtle status caption line
        self._status_caption = Gtk.Label(
            label="Starting native Linux bridge…",
            xalign=0.0,
        )
        self._status_caption.add_css_class("dim-label")
        self._status_caption.add_css_class("caption")
        self._status_caption.set_ellipsize(3)
        self._status_caption.set_margin_bottom(8)
        self._status_caption.set_margin_start(16)
        self._status_caption.set_margin_end(16)
        cap_clamp = Adw.Clamp(maximum_size=760)
        cap_clamp.set_child(self._status_caption)
        dock.append(cap_clamp)

        page.append(dock)
        return page

    # ------------------------------------------------------------ Tab 2: Android
    def _build_android_tab(self) -> Gtk.Widget:
        page = Adw.PreferencesPage()
        scroller = Gtk.ScrolledWindow(vexpand=True)
        scroller.set_child(page)

        bridge_group = Adw.PreferencesGroup(
            title="Android Brain Bridge",
            description="Run the WebSocket brain server so LinuxLive for Android can connect over USB, Wi-Fi, or ZeroTier.",
        )

        self._android_enable_row = Adw.SwitchRow(
            title="Start Companion Brain (:8765)",
            subtitle="Serves ws://host:8765/v1/session for the Android app",
        )
        self._android_enable_row.set_active(bool(self.settings.get("android_server_enabled", False)))
        self._android_enable_row.connect("notify::active", self._on_android_setting_changed)
        bridge_group.add(self._android_enable_row)

        self._android_lan_row = Adw.SwitchRow(
            title="Allow Wi-Fi / ZeroTier / LAN Connections",
            subtitle="Bind 0.0.0.0:8765 instead of loopback 127.0.0.1:8765",
        )
        self._android_lan_row.set_active(bool(self.settings.get("android_server_lan", False)))
        self._android_lan_row.connect("notify::active", self._on_android_setting_changed)
        bridge_group.add(self._android_lan_row)

        self._android_drive_row = Adw.SwitchRow(
            title="Allow Drive Mode from Android",
            subtitle="Permit real touch gestures when Drive is selected on the phone (Volume-Down×2 stops)",
        )
        self._android_drive_row.set_active(bool(self.settings.get("android_allow_drive", False)))
        self._android_drive_row.connect("notify::active", self._on_android_setting_changed)
        bridge_group.add(self._android_drive_row)

        self._android_url_row = Adw.ActionRow(
            title="WebSocket URL",
            subtitle=self._current_android_url_summary(),
        )
        copy_btn = Gtk.Button(label="Copy")
        copy_btn.set_valign(Gtk.Align.CENTER)
        copy_btn.connect("clicked", lambda *_: self._copy_android_url())
        self._android_url_row.add_suffix(copy_btn)
        bridge_group.add(self._android_url_row)
        page.add(bridge_group)

        adb_group = Adw.PreferencesGroup(
            title="USB &amp; Emulator Setup (ADB)",
            description="Quick helpers for real phones, Waydroid, or Android emulators.",
        )

        self._adb_devices_row = Adw.ActionRow(
            title="Connected ADB Devices",
            subtitle="Click Refresh to scan",
        )
        refresh_btn = Gtk.Button(label="Refresh")
        refresh_btn.set_valign(Gtk.Align.CENTER)
        refresh_btn.connect("clicked", lambda *_: self._refresh_adb_devices())
        self._adb_devices_row.add_suffix(refresh_btn)
        adb_group.add(self._adb_devices_row)

        rev_row = Adw.ActionRow(
            title="Forward USB Port (8765)",
            subtitle="Runs adb reverse so phone 127.0.0.1 reaches this PC",
        )
        rev_btn = Gtk.Button(label="Run adb reverse")
        rev_btn.set_valign(Gtk.Align.CENTER)
        rev_btn.connect("clicked", lambda *_: self._run_adb_bridge("reverse"))
        rev_row.add_suffix(rev_btn)
        adb_group.add(rev_row)

        apk_row = Adw.ActionRow(
            title="Install Android APK",
            subtitle="Installs the built LinuxLive Material 3 APK over ADB",
        )
        apk_btn = Gtk.Button(label="Install APK")
        apk_btn.add_css_class("suggested-action")
        apk_btn.set_valign(Gtk.Align.CENTER)
        apk_btn.connect("clicked", lambda *_: self._run_adb_bridge("install"))
        apk_row.add_suffix(apk_btn)
        adb_group.add(apk_row)

        page.add(adb_group)
        GLib.idle_add(self._refresh_adb_devices)
        return scroller

    def _current_android_url_summary(self) -> str:
        usb = "ws://127.0.0.1:8765/v1/session"
        if self.settings.get("android_server_lan", False):
            return f"{usb}  |  LAN: ws://{detect_lan_ip()}:8765/v1/session"
        return f"{usb} (USB / adb reverse)"

    def _copy_android_url(self) -> None:
        url = (
            f"ws://{detect_lan_ip()}:8765/v1/session"
            if self.settings.get("android_server_lan", False)
            else "ws://127.0.0.1:8765/v1/session"
        )
        display = Gdk.Display.get_default()
        if display is not None:
            display.get_clipboard().set(url)
            self._toast(f"Copied {url}")

    def _on_android_setting_changed(self, *_args) -> None:
        if self._updating_android_ui:
            return
        self.settings["android_server_enabled"] = self._android_enable_row.get_active()
        self.settings["android_server_lan"] = self._android_lan_row.get_active()
        self.settings["android_allow_drive"] = self._android_drive_row.get_active()
        config_store.write_config(self.settings)
        self._android_url_row.set_subtitle(self._current_android_url_summary())
        self._stop_android_brain()
        if self.settings["android_server_enabled"]:
            self._start_android_brain()
            self._toast("Android Companion Brain started on :8765")
        else:
            self._toast("Android Companion Brain stopped")

    def _refresh_adb_devices(self) -> bool:
        if not shutil.which("adb"):
            self._adb_devices_row.set_subtitle("adb not found in PATH")
            return False

        def worker() -> None:
            try:
                res = subprocess.run(["adb", "devices"], capture_output=True, text=True, timeout=4, check=False)
                lines = [ln.strip() for ln in res.stdout.splitlines()[1:] if ln.strip()]
                msg = ", ".join(lines) if lines else "No devices connected"
            except (OSError, subprocess.SubprocessError) as exc:
                msg = f"ADB error: {exc}"
            GLib.idle_add(self._adb_devices_row.set_subtitle, msg)

        threading.Thread(target=worker, daemon=True).start()
        return False

    def _run_adb_bridge(self, action: str) -> None:
        if not ADB_BRIDGE.is_file():
            self._toast("Missing adb_bridge.py helper")
            return

        def worker() -> None:
            args = [sys.executable, str(ADB_BRIDGE), action]
            if action == "install":
                rel_apk = (
                    REPO_DIR
                    / "clients"
                    / "android"
                    / "app"
                    / "build"
                    / "outputs"
                    / "apk"
                    / "release"
                    / "app-release.apk"
                )
                dbg_apk = (
                    REPO_DIR / "clients" / "android" / "app" / "build" / "outputs" / "apk" / "debug" / "app-debug.apk"
                )
                apk = rel_apk if rel_apk.is_file() else dbg_apk
                if apk.is_file():
                    args.append(str(apk))
            try:
                res = subprocess.run(args, capture_output=True, text=True, timeout=60, check=False)
                out = (res.stdout or res.stderr).strip().splitlines()
                msg = out[-1] if out else f"adb {action}: exit {res.returncode}"
            except (OSError, subprocess.SubprocessError) as exc:
                msg = f"adb {action} failed: {exc}"
            GLib.idle_add(self._toast, msg[:90])
            GLib.idle_add(self._refresh_adb_devices)

        threading.Thread(target=worker, daemon=True).start()

    # ------------------------------------------------------------ Tab 3: Settings
    def _build_settings_tab(self) -> Gtk.Widget:
        page = Adw.PreferencesPage()
        scroller = Gtk.ScrolledWindow(vexpand=True)
        scroller.set_child(page)

        # Provider group (& escaped as &amp; for Pango markup!)
        p_group = Adw.PreferencesGroup(
            title="AI Brain &amp; Models",
            description="Configure your own API key (Gemini, OpenAI, Anthropic, OpenRouter, DeepSeek) or local Ollama — saved mode 0600.",
        )
        self._provider_ids = [p["id"] for p in config_store.PROVIDER_PRESETS]
        self._provider_row = Adw.ComboRow(title="Provider")
        self._provider_row.set_model(Gtk.StringList.new([p["label"] for p in config_store.PROVIDER_PRESETS]))
        attach_chevron_badge(self._provider_row)
        p_group.add(self._provider_row)

        self._model_row = Adw.ComboRow(title="Model")
        attach_chevron_badge(self._model_row)
        p_group.add(self._model_row)

        self._custom_model = Adw.EntryRow(title="Custom Model ID")
        p_group.add(self._custom_model)

        self._base_url_row = Adw.EntryRow(title="Custom Base URL (OpenAI-Compatible)")
        self._base_url_row.set_text(str(self.settings.get("openai_compatible_base_url") or ""))
        p_group.add(self._base_url_row)

        self._key_row = Adw.PasswordEntryRow(title="API Key (saved 0600, optional for local)")
        p_group.add(self._key_row)

        self._updating_model_ui = False
        cur_provider = str(self.settings.get("provider", "gemini:gemini-3.8-flash"))
        cur_vendor, _, cur_model = cur_provider.partition(":")
        if cur_vendor in self._provider_ids:
            self._provider_row.set_selected(self._provider_ids.index(cur_vendor))
        self._populate_models(cur_model)
        self._provider_row.connect("notify::selected", lambda *_: self._populate_models(""))
        self._model_row.connect("notify::selected", self._on_model_selected)
        page.add(p_group)

        # Voice group
        v_group = Adw.PreferencesGroup(title="Voice &amp; Language (AR + EN)")
        self._lang_row = Adw.ComboRow(title="Speech Language")
        self._lang_row.set_model(Gtk.StringList.new([label for _, label in config_store.STT_LANGUAGES]))
        cur_lang = str(self.settings.get("stt_language", ""))
        lang_codes = [code for code, _ in config_store.STT_LANGUAGES]
        if cur_lang in lang_codes:
            self._lang_row.set_selected(lang_codes.index(cur_lang))
        attach_chevron_badge(self._lang_row)
        v_group.add(self._lang_row)

        self._speak_row = Adw.SwitchRow(
            title="Speak Replies Out Loud",
            subtitle="Uses local espeak-ng / spd-say AR+EN speech (0 VRAM)",
        )
        self._speak_row.set_active(bool(self.settings.get("speak_replies", True)))
        v_group.add(self._speak_row)
        page.add(v_group)

        # Safety group
        s_group = Adw.PreferencesGroup(title="Safety Gate &amp; Control")
        self._decider_row = Adw.ComboRow(title="Fast Risk Decider")
        self._decider_row.set_model(Gtk.StringList.new([label for _, label in config_store.DECIDER_PRESETS]))
        cur_dec = str(self.settings.get("decider", "laya"))
        dec_ids = [d for d, _ in config_store.DECIDER_PRESETS]
        if cur_dec in dec_ids:
            self._decider_row.set_selected(dec_ids.index(cur_dec))
        attach_chevron_badge(self._decider_row)
        s_group.add(self._decider_row)

        self._allow_all_row = Adw.SwitchRow(
            title="Allow All Risky Actions",
            subtitle="Auto-approve Safety Gate prompts without pausing (Esc×2 still stops; password fields stay protected)",
        )
        self._allow_all_row.set_active(bool(self.settings.get("allow_all_risks", False)))
        s_group.add(self._allow_all_row)

        self._confirm_row = Adw.SwitchRow(
            title="Confirm Risky Actions",
            subtitle="Pause before sending, deleting, paying, or destructive shell commands",
        )
        self._confirm_row.set_active(bool(self.settings.get("confirmations", True)))
        s_group.add(self._confirm_row)

        self._strict_row = Adw.SwitchRow(
            title="Ask Before Every Enter / Space",
            subtitle="Extra cautious when target focus is unknown",
        )
        self._strict_row.set_active(bool(self.settings.get("ask_unknown_focus", True)))
        s_group.add(self._strict_row)

        self._private_row = Adw.EntryRow(title="Private Mode App (blank = full screen)")
        self._private_row.set_text(str(self.settings.get("private_app", "")))
        s_group.add(self._private_row)

        notes_row = Adw.ActionRow(
            title="Memory, Notes &amp; Logs",
            subtitle=str(Path.home() / ".windolive"),
        )
        open_btn = Gtk.Button(label="Open Folder")
        open_btn.set_valign(Gtk.Align.CENTER)
        open_btn.connect("clicked", lambda *_: self._open_notes())
        notes_row.add_suffix(open_btn)
        s_group.add(notes_row)
        page.add(s_group)

        # Appearance group
        a_group = Adw.PreferencesGroup(title="Appearance")
        self._scheme_row = Adw.ComboRow(title="Color Scheme")
        self._scheme_row.set_model(Gtk.StringList.new([label for _, label in config_store.COLOR_SCHEMES]))
        scheme_ids = [s for s, _ in config_store.COLOR_SCHEMES]
        cur_scheme = str(self.settings.get("color_scheme", "dark"))
        if cur_scheme in scheme_ids:
            self._scheme_row.set_selected(scheme_ids.index(cur_scheme))
        attach_chevron_badge(self._scheme_row)
        self._scheme_row.connect("notify::selected", self._on_scheme_selected)
        a_group.add(self._scheme_row)

        apply_row = Adw.ActionRow(
            title="Apply &amp; Restart Brain",
            subtitle="Saves settings (0600) and restarts the local LinuxLive brain cleanly",
        )
        apply_btn = Gtk.Button(label="Apply & Restart")
        apply_btn.add_css_class("suggested-action")
        apply_btn.set_valign(Gtk.Align.CENTER)
        apply_btn.connect("clicked", lambda *_: self._save_settings())
        apply_row.add_suffix(apply_btn)
        a_group.add(apply_row)
        page.add(a_group)

        # Credits group
        about_group = Adw.PreferencesGroup(title="About LinuxLive")
        about_row = Adw.ActionRow(
            title="LinuxLive v0.9.20 (MIT License)",
            subtitle="Linux (GNOME HIG) &amp; Android (Material 3) port of mustafabushra/WINDOLIVE — 0 MiB VRAM Cairo",
        )
        about_group.add(about_row)
        page.add(about_group)

        return scroller

    def _on_scheme_selected(self, *_args) -> None:
        idx = self._scheme_row.get_selected()
        scheme = config_store.COLOR_SCHEMES[min(idx, len(config_store.COLOR_SCHEMES) - 1)][0]
        self.settings["color_scheme"] = scheme
        self._apply_color_scheme(scheme)

    def _on_model_selected(self, *_args) -> None:
        if getattr(self, "_updating_model_ui", False):
            return
        idx = self._provider_row.get_selected()
        preset = config_store.PROVIDER_PRESETS[min(idx, len(config_store.PROVIDER_PRESETS) - 1)]
        models = preset["models"]
        m_idx = self._model_row.get_selected()
        is_custom = m_idx >= len(models)
        self._custom_model.set_visible(is_custom)
        if not is_custom:
            self._custom_model.set_text("")
        else:
            self._custom_model.grab_focus()

    def _populate_models(self, preferred: str) -> None:
        self._updating_model_ui = True
        try:
            idx = self._provider_row.get_selected()
            preset = config_store.PROVIDER_PRESETS[min(idx, len(config_store.PROVIDER_PRESETS) - 1)]
            models = list(preset["models"])
            self._model_row.set_model(Gtk.StringList.new(models + [config_store.CUSTOM_MODEL_LABEL]))
            if preferred in models:
                self._model_row.set_selected(models.index(preferred))
                self._custom_model.set_text("")
                self._custom_model.set_visible(False)
            elif preferred:
                self._model_row.set_selected(len(models))
                self._custom_model.set_text(preferred)
                self._custom_model.set_visible(True)
            else:
                self._model_row.set_selected(0)
                self._custom_model.set_text("")
                self._custom_model.set_visible(False)

            self._base_url_row.set_visible(preset["id"] == "openai-compatible")

            key_env = preset.get("key_env") or ""
            if key_env:
                existing = config_store.load_secrets().get(key_env, "")
                self._key_row.set_text(existing)
                self._key_row.set_sensitive(True)
                opt_note = "" if preset.get("needs_key", True) else ", optional"
                self._key_row.set_title(f"{key_env} (saved 0600{opt_note})")
            else:
                self._key_row.set_text("")
                self._key_row.set_sensitive(False)
                self._key_row.set_title("No API key required")
        finally:
            self._updating_model_ui = False

    def _open_notes(self) -> None:
        target = Path.home() / ".windolive"
        target.mkdir(parents=True, exist_ok=True)
        subprocess.Popen(
            ["xdg-open", str(target)], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL
        )

    def _save_settings(self) -> None:
        p_idx = self._provider_row.get_selected()
        preset = config_store.PROVIDER_PRESETS[p_idx]
        m_idx = self._model_row.get_selected()
        models = preset["models"]
        custom = self._custom_model.get_text().strip()
        if custom:
            model = custom
        elif m_idx < len(models):
            model = models[m_idx]
        else:
            model = models[0]
        key_env = preset.get("key_env") or ""
        if key_env:
            config_store.save_secret(key_env, self._key_row.get_text())

        updated = dict(self.settings)
        updated["provider"] = f"{preset['id']}:{model}"
        updated["openai_compatible_base_url"] = self._base_url_row.get_text().strip()
        updated["decider"] = config_store.DECIDER_PRESETS[self._decider_row.get_selected()][0]
        updated["stt_language"] = config_store.STT_LANGUAGES[self._lang_row.get_selected()][0]
        updated["speak_replies"] = self._speak_row.get_active()
        updated["allow_all_risks"] = self._allow_all_row.get_active()
        updated["confirmations"] = self._confirm_row.get_active()
        updated["ask_unknown_focus"] = self._strict_row.get_active()
        updated["private_app"] = self._private_row.get_text().strip()
        updated["color_scheme"] = config_store.COLOR_SCHEMES[self._scheme_row.get_selected()][0]
        self.settings = updated
        config_store.write_config(updated)
        self._apply_color_scheme(updated["color_scheme"])
        self._provider_pill.set_text(self._short_provider())
        self._add_timeline("STEP", f"Restarting brain with {updated['provider']} (decider={updated['decider']})")
        self._restart_bridge()
        if self.settings.get("android_server_enabled", False):
            self._stop_android_brain()
            self._start_android_brain()
        self._toast("Settings saved — brain restarted")

    # ------------------------------------------------------------ Live Helpers
    def _short_provider(self) -> str:
        raw = str(self.settings.get("provider", ""))
        vendor, _, model = raw.partition(":")
        short_m = model.split("/")[-1]
        return short_m if model else vendor

    def _sync_mode_buttons(self) -> None:
        self._updating_mode_ui = True
        cur = str(self.settings.get("mode", "dry-run"))
        for mid, btn in self._mode_buttons.items():
            btn.set_active(mid == cur)
        self._updating_mode_ui = False
        if self._drive_banner is not None:
            self._drive_banner.set_revealed(cur == "drive")

    def _on_mode_toggled(self, btn: Gtk.ToggleButton, mode_id: str) -> None:
        if self._updating_mode_ui or not btn.get_active():
            return
        self._set_mode(mode_id)

    def _set_mode(self, mode: str) -> None:
        self.settings["mode"] = mode
        config_store.write_config(self.settings)
        self._sync_mode_buttons()
        self._send_bridge({"cmd": "mode", "mode": mode, "private": self.settings.get("private_app") or None})
        self._add_timeline("STEP", f"Switched mode → {mode}")

    def _set_status(self, state: str, detail: str) -> None:
        valid = ("idle", "thinking", "acting", "listening", "confirming", "error", "stopped")
        cls = state if state in valid else "idle"
        for c in valid:
            self._status_dot.remove_css_class(c)
        self._status_dot.add_css_class(cls)
        short_hdr = {
            "idle": "Ready",
            "thinking": "Thinking…",
            "acting": "Acting",
            "listening": "Listening",
            "confirming": "Confirm",
            "error": "Error",
            "stopped": "Stopped",
        }.get(cls, "Ready")
        self._header_status.set_text(short_hdr)
        self._status_caption.set_text(detail[:180])
        if cls in ("thinking", "acting", "listening", "confirming"):
            self._stop_btn.add_css_class("destructive-action")
        else:
            self._stop_btn.remove_css_class("destructive-action")

    def _add_timeline(self, tag: str, message: str) -> None:
        ts = time.strftime("%H:%M:%S")
        self._timeline_items.append((ts, tag, message, tag.lower()))
        if len(self._timeline_items) > 100:
            self._timeline_items.pop(0)
            first = self._timeline_list.get_first_child()
            if first is not None:
                self._timeline_list.remove(first)

        row = Gtk.ListBoxRow()
        row.set_activatable(False)
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=3)
        box.add_css_class("timeline-row")

        meta = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        tag_lbl = Gtk.Label(label=tag, xalign=0.0)
        tag_lbl.add_css_class("timeline-tag")
        cls_map = {
            "YOU": "you",
            "LINUXLIVE": "assistant",
            "READY": "assistant",
            "STEP": "step",
            "SAFETY": "safety",
            "ERROR": "error",
            "STOP": "error",
        }
        tag_lbl.add_css_class(cls_map.get(tag, "step"))
        time_lbl = Gtk.Label(label=ts, xalign=1.0, hexpand=True)
        time_lbl.add_css_class("timeline-time")
        meta.append(tag_lbl)
        meta.append(time_lbl)

        body = Gtk.Label(label=message, xalign=0.0, wrap=True, selectable=True)
        body.add_css_class("timeline-mono" if tag in ("STEP", "LOG") else "timeline-body")
        box.append(meta)
        box.append(body)
        row.set_child(box)
        self._timeline_list.append(row)
        self._live_content_stack.set_visible_child_name("timeline")

        def scroll_bottom() -> bool:
            adj = self._timeline_scroller.get_vadjustment()
            adj.set_value(adj.get_upper())
            return False

        GLib.idle_add(scroll_bottom)

    def _clear_timeline(self) -> None:
        self._timeline_items.clear()
        while (child := self._timeline_list.get_first_child()) is not None:
            self._timeline_list.remove(child)
        self._live_content_stack.set_visible_child_name("empty")

    def _send_bridge(self, payload: dict[str, Any]) -> None:
        proc = self.bridge_proc
        if proc is None or proc.poll() is not None or proc.stdin is None:
            return
        try:
            proc.stdin.write(json.dumps(payload) + "\n")
            proc.stdin.flush()
        except OSError:
            pass

    def _on_submit(self) -> None:
        text = self._entry.get_text().strip()
        if not text:
            return
        self._entry.set_text("")
        self._submit_text(text)

    def _submit_text(self, text: str) -> None:
        self._add_timeline("YOU", text)
        self._set_status("thinking", f"Planning: {text}")
        self._send_bridge({"cmd": "text", "text": text})

    def _toggle_mic(self) -> None:
        if self.voice.recording:
            self.voice.stop_live_stream()
            self._mic_btn.remove_css_class("destructive-action")
            self._set_status("idle", "Live voice stopped")
            return
        env = config_store.build_runtime_env(self.settings)
        has_stt_key = bool(
            (
                env.get("GEMINI_API_KEY")
                or env.get("GOOGLE_API_KEY")
                or env.get("OPENAI_API_KEY")
                or env.get("OPENAI_COMPATIBLE_BASE_URL")
                or ""
            ).strip()
        )
        if not has_stt_key:
            self._set_status("error", "Add a Gemini, OpenAI, or OpenAI-Compatible API key in Settings for voice")
            self._toast("Configure your API key in Settings for standalone live voice")
            return
        lang = str(self.settings.get("stt_language") or "")
        ok = self.voice.start_live_stream(
            on_clause=lambda clause: GLib.idle_add(self._on_transcript, clause),
            on_status=lambda msg: GLib.idle_add(self._set_status, "listening", msg),
            language=lang,
        )
        if ok:
            self._mic_btn.add_css_class("destructive-action")
            self._set_status("listening", "Live Voice — speak naturally (acts per sentence)")
        else:
            self._set_status("error", "No mic recorder found (pw-record / arecord)")

    def _on_transcript(self, text: str) -> None:
        if not text:
            self._set_status("idle", "No speech heard")
            return
        self._submit_text(text)

    def _send_stop(self) -> None:
        self.voice.stop_all()
        self._mic_btn.remove_css_class("destructive-action")
        self._confirm_rev.set_reveal_child(False)
        self._pending_confirm_id = None
        self._send_bridge({"cmd": "stop"})
        self._set_status("stopped", "Stopped (Esc×2)")
        self._add_timeline("STOP", "Stop signal sent — all held keys released.")

    def _reply_confirm(self, allow: bool) -> None:
        cid = self._pending_confirm_id
        self._pending_confirm_id = None
        self._confirm_rev.set_reveal_child(False)
        if cid:
            self._send_bridge({"cmd": "confirm", "id": cid, "allow": allow})
            self._add_timeline("SAFETY", f"Confirmation {cid}: {'ALLOWED ONCE' if allow else 'DENIED'}")
            self._set_status("acting" if allow else "stopped", "Allowed once" if allow else "Denied")

    def _allow_all_from_prompt(self) -> None:
        self.settings["allow_all_risks"] = True
        if hasattr(self, "_allow_all_row") and self._allow_all_row is not None:
            self._allow_all_row.set_active(True)
        config_store.write_config(self.settings)
        self._add_timeline("SAFETY", "Auto-allow all risky actions enabled (Esc×2 still stops; passwords stay blocked)")
        self._reply_confirm(True)

    # ------------------------------------------------------------ Subprocesses
    def _start_bridge(self) -> None:
        if not RUST_BIN.is_file():
            self._set_status("error", f"Missing Rust binary: {RUST_BIN}")
            self._add_timeline("ERROR", f"Build {RUST_BIN} first")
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
            self._set_status("error", f"Failed to start bridge: {exc}")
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
                    GLib.idle_add(self._add_timeline, "LOG", line)
                    continue
                GLib.idle_add(self._handle_bridge_event, ev)

        def read_stderr() -> None:
            assert proc.stderr is not None
            for line in proc.stderr:
                s = line.strip()
                if s:
                    GLib.idle_add(self._add_timeline, "LOG", f"[stderr] {s}")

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
        self._set_status("thinking", "Restarting LinuxLive brain…")
        GLib.timeout_add(300, lambda: (self._start_bridge(), False)[1])

    def _start_android_brain(self) -> None:
        if not BRAIN_PY.is_file():
            self._add_timeline("ERROR", f"Missing brain venv python: {BRAIN_PY}")
            return
        host = "0.0.0.0" if self.settings.get("android_server_lan", False) else "127.0.0.1"
        env = config_store.build_runtime_env(
            self.settings,
            allow_drive=bool(self.settings.get("android_allow_drive", False)),
        )
        # Ensure companion brain accepts Android clients without an owner token.
        env.pop("WINDOLIVE_OWNER_TOKEN", None)
        cmd = [str(BRAIN_PY), "-B", "-m", "windolive.cli", "serve", "--host", host, "--port", "8765"]
        try:
            self.android_brain_proc = subprocess.Popen(
                cmd,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                text=True,
                bufsize=1,
                env=env,
            )
            self._add_timeline("STEP", f"Android Companion Brain listening on ws://{host}:8765/v1/session")
        except OSError as exc:
            self._add_timeline("ERROR", f"Could not start Android Companion Brain: {exc}")

    def _stop_android_brain(self) -> None:
        proc = self.android_brain_proc
        self.android_brain_proc = None
        if proc is not None and proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=2.0)
            except subprocess.TimeoutExpired:
                proc.kill()

    def _handle_bridge_event(self, ev: dict[str, Any]) -> None:
        kind = ev.get("ev", "")
        if kind == "ready":
            mode = ev.get("mode", "dry-run")
            self._set_status("idle", f"Ready ({mode}) · {self._short_provider()} · Laya gate active")
            self._add_timeline("READY", f"Connected to brain ({ev.get('brain', '')}) in {mode} mode.")
        elif kind == "state":
            self._set_status(str(ev.get("status", "idle")), str(ev.get("detail", "")))
        elif kind == "label":
            detail = ev.get("detail") or ""
            txt = f"{ev.get('text', '')}" + (f" — {detail}" if detail else "")
            self._status_caption.set_text(txt[:180])
        elif kind == "commands":
            for ln in ev.get("lines") or []:
                self._add_timeline("STEP", str(ln))
        elif kind == "say":
            text = str(ev.get("text", "")).strip()
            if text:
                self._add_timeline("LINUXLIVE", text)
                self._set_status("idle", text)
                if self.settings.get("speak_replies", True):
                    self.voice.speak_async(text)
        elif kind == "confirm_request":
            cid = str(ev.get("id", ""))
            reason = str(ev.get("reason") or ev.get("action") or "Risky action")
            if self.settings.get("allow_all_risks", False):
                if cid:
                    self._send_bridge({"cmd": "confirm", "id": cid, "allow": True})
                self._add_timeline("SAFETY", f"Auto-allowed risky action: {reason}")
                return
            self._pending_confirm_id = cid
            self._confirm_body.set_text(reason)
            self._confirm_rev.set_reveal_child(True)
            self._set_status("confirming", f"Confirm: {reason[:70]}")
            if self._view_stack is not None:
                self._view_stack.set_visible_child_name("live")
            if self.win is not None:
                self.win.set_visible(True)
                self.win.present()
        elif kind == "task":
            self._add_timeline("STEP", f"Task [{ev.get('status')}]: {ev.get('summary')}")
        elif kind == "error":
            msg = str(ev.get("message", "Unknown error"))
            self._set_status("error", msg)
            self._add_timeline("ERROR", f"[{ev.get('code')}] {msg}")

    # ------------------------------------------------------------ IPC & Tray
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
            if self._view_stack is not None:
                self._view_stack.set_visible_child_name("live")
            self._toggle_mic()
        elif cmd == "open_settings":
            if self.win is not None:
                self.win.set_visible(True)
                self.win.present()
            if self._view_stack is not None:
                self._view_stack.set_visible_child_name("settings")
        elif cmd == "open_android":
            if self.win is not None:
                self.win.set_visible(True)
                self.win.present()
            if self._view_stack is not None:
                self._view_stack.set_visible_child_name("android")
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
        self._stop_android_brain()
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
    app = LinuxLiveApp()
    signal.signal(signal.SIGTERM, lambda *_: GLib.idle_add(app._shutdown))
    signal.signal(signal.SIGINT, lambda *_: GLib.idle_add(app._shutdown))
    return app.run(sys.argv)


if __name__ == "__main__":
    raise SystemExit(main())
