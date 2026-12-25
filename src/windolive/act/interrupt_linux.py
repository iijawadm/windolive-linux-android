"""Listen-only Linux evdev input monitor for double-Esc abort and user takeover.

Opens physical keyboard and pointer devices under /dev/input/event* (skipping
virtual uinput devices created by tine/ydotool/windolive so injected events
never self-interrupt). Degrades cleanly when /dev/input is unreadable.
"""

from __future__ import annotations

import os
import select
import struct
import time
from pathlib import Path

# Linux input_event struct on 64-bit: timeval (16 bytes) + type (H) + code (H) + value (i)
_EV_FORMAT = "llHHi"
_EV_SIZE = struct.calcsize(_EV_FORMAT)
_EV_KEY = 0x01
_EV_REL = 0x02
_KEY_ESC = 1
_BTN_LEFT = 0x110
_BTN_RIGHT = 0x111
_BTN_MIDDLE = 0x112
_REL_X = 0x00
_REL_Y = 0x01
_REL_WHEEL = 0x08
_VIRTUAL_MARKERS = ("tine", "ydotool", "uinput", "windolive", "virtual")


def _device_name(event_path: Path) -> str:
    sys_name = Path("/sys/class/input") / event_path.name / "device" / "name"
    try:
        return sys_name.read_text(encoding="utf-8", errors="ignore").strip()
    except OSError:
        return ""


def _open_physical_devices() -> list[int]:
    fds: list[int] = []
    dev_dir = Path("/dev/input")
    if not dev_dir.is_dir():
        return fds
    for entry in sorted(dev_dir.glob("event*")):
        name = _device_name(entry).lower()
        if any(marker in name for marker in _VIRTUAL_MARKERS):
            continue
        try:
            fd = os.open(entry, os.O_RDONLY | os.O_NONBLOCK)
            fds.append(fd)
        except OSError:
            continue
    return fds


def run_evdev(monitor) -> None:
    fds = _open_physical_devices()
    if not fds:
        monitor.error = "no readable physical /dev/input/event* devices (user not in input group?)"
        monitor._ready.set()
        return

    stop_r, stop_w = os.pipe()
    monitor._linux_stop_w = stop_w
    monitor._ready.set()
    last_move = 0.0
    try:
        watch = fds + [stop_r]
        while True:
            try:
                readable, _, _ = select.select(watch, [], [], 0.5)
            except (OSError, ValueError):
                break
            if stop_r in readable:
                break
            for fd in readable:
                while True:
                    try:
                        chunk = os.read(fd, _EV_SIZE * 16)
                    except BlockingIOError:
                        break
                    except OSError:
                        if fd in watch:
                            watch.remove(fd)
                        break
                    if not chunk:
                        break
                    now = time.monotonic()
                    for offset in range(0, len(chunk) - (len(chunk) % _EV_SIZE), _EV_SIZE):
                        _, _, etype, code, value = struct.unpack_from(_EV_FORMAT, chunk, offset)
                        if etype == _EV_KEY and value == 1:
                            if code == _KEY_ESC:
                                monitor.handle("key_down", _KEY_ESC, False, now)
                            elif code in (_BTN_LEFT, _BTN_RIGHT, _BTN_MIDDLE):
                                monitor.handle("mouse_down", code, False, now)
                            else:
                                monitor.handle("key_down", code, False, now)
                        elif etype == _EV_REL:
                            if code == _REL_WHEEL and value != 0:
                                monitor.handle("scroll", None, False, now)
                            elif code in (_REL_X, _REL_Y) and abs(value) >= 8 and now - last_move > 0.15:
                                last_move = now
                                monitor.handle("mouse_move", None, False, now)
    finally:
        monitor._linux_stop_w = None
        for fd in fds:
            try:
                os.close(fd)
            except OSError:
                pass
        for fd in (stop_r, stop_w):
            try:
                os.close(fd)
            except OSError:
                pass


def stop_evdev(monitor) -> None:
    fd = getattr(monitor, "_linux_stop_w", None)
    if fd is not None:
        try:
            os.write(fd, b"x")
        except OSError:
            pass
