#!/usr/bin/python3
"""Standalone GTK3 AyatanaAppIndicator3 tray helper for LinuxLive.

Runs as a separate process from the GTK4/Libadwaita app to keep GTK3 and GTK4
strictly isolated. Communicates over $XDG_RUNTIME_DIR/linuxlive-ui.sock.
"""

from __future__ import annotations

import json
import os
import signal
import socket
import subprocess
import sys
from pathlib import Path

import gi

gi.require_version("Gtk", "3.0")
try:
    gi.require_version("AyatanaAppIndicator3", "0.1")
    from gi.repository import AyatanaAppIndicator3 as AppIndicator
except ValueError:
    gi.require_version("AppIndicator3", "0.1")
    from gi.repository import AppIndicator3 as AppIndicator

from gi.repository import GLib, Gtk  # noqa: E402

ASSETS_DIR = Path(__file__).resolve().parent.parent / "assets"
ICON_PATH = str(
    ASSETS_DIR / "linuxlive-icon.png"
    if (ASSETS_DIR / "linuxlive-icon.png").is_file()
    else ASSETS_DIR / "windolive-icon.png"
)


def sock_path() -> str:
    runtime = os.environ.get("XDG_RUNTIME_DIR") or "/tmp"
    return os.path.join(runtime, "linuxlive-ui.sock")


def send_ui_cmd(cmd: str) -> None:
    path = sock_path()
    if not os.path.exists(path):
        return
    try:
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as s:
            s.settimeout(1.0)
            s.connect(path)
            s.sendall((json.dumps({"cmd": cmd}) + "\n").encode("utf-8"))
    except OSError:
        pass


def open_data_dir() -> None:
    target = Path.home() / ".windolive"
    target.mkdir(parents=True, exist_ok=True)
    subprocess.Popen(
        ["xdg-open", str(target)],
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )


def main() -> int:
    parent_pid = int(sys.argv[1]) if len(sys.argv) > 1 and sys.argv[1].isdigit() else os.getppid()
    ind = AppIndicator.Indicator.new(
        "linuxlive-tray",
        ICON_PATH if os.path.isfile(ICON_PATH) else "applications-system",
        AppIndicator.IndicatorCategory.APPLICATION_STATUS,
    )
    ind.set_status(AppIndicator.IndicatorStatus.ACTIVE)
    ind.set_title("LinuxLive")

    menu = Gtk.Menu()

    def add_item(label: str, cb) -> Gtk.MenuItem:
        item = Gtk.MenuItem(label=label)
        item.connect("activate", lambda _w: cb())
        menu.append(item)
        return item

    add_item("Show / Hide LinuxLive", lambda: send_ui_cmd("toggle_hud"))
    add_item("Talk (Voice Input)", lambda: send_ui_cmd("talk"))
    add_item("Toggle Real Control (Drive)", lambda: send_ui_cmd("toggle_drive"))
    menu.append(Gtk.SeparatorMenuItem())
    add_item("Android Companion…", lambda: send_ui_cmd("open_android"))
    add_item("Settings…", lambda: send_ui_cmd("open_settings"))
    add_item("Stop Active Task (Esc×2)", lambda: send_ui_cmd("stop"))
    add_item("Open Logs & Notes Folder", open_data_dir)
    menu.append(Gtk.SeparatorMenuItem())
    add_item("Quit LinuxLive", lambda: (send_ui_cmd("quit"), Gtk.main_quit()))

    menu.show_all()
    ind.set_menu(menu)

    def watch_parent() -> bool:
        try:
            os.kill(parent_pid, 0)
        except OSError:
            Gtk.main_quit()
            return False
        if not os.path.exists(sock_path()):
            Gtk.main_quit()
            return False
        return True

    GLib.timeout_add_seconds(2, watch_parent)
    signal.signal(signal.SIGTERM, lambda *_: Gtk.main_quit())
    signal.signal(signal.SIGINT, lambda *_: Gtk.main_quit())
    Gtk.main()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
