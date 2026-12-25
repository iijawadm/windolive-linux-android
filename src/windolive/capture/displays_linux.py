"""Display enumeration and cursor position on Linux (XWayland/X11/GNOME Mutter)."""

from __future__ import annotations

import re
import shutil
import subprocess

from ..types import DisplayGeometry

_XRANDR_LINE = re.compile(
    r"^(?P<name>\S+)\s+connected\s+(?P<primary>primary\s+)?(?P<w>\d+)x(?P<h>\d+)\+(?P<x>-?\d+)\+(?P<y>-?\d+)"
)
_MUTTER_LOGICAL = re.compile(r"\((\d+),\s*(\d+),\s*[0-9.]+,\s*uint32\s+\d+,\s*(true|false),")


def _parse_xrandr() -> list[DisplayGeometry]:
    if not shutil.which("xrandr"):
        return []
    try:
        out = subprocess.run(["xrandr", "--current"], capture_output=True, text=True, timeout=2, check=False).stdout
    except Exception:
        return []
    displays: list[DisplayGeometry] = []
    idx = 1
    for line in out.splitlines():
        m = _XRANDR_LINE.match(line.strip())
        if not m:
            continue
        displays.append(
            DisplayGeometry(
                display_id=idx,
                x=float(m.group("x")),
                y=float(m.group("y")),
                width_pt=float(m.group("w")),
                height_pt=float(m.group("h")),
                scale=1.0,
                is_main=bool(m.group("primary")),
            )
        )
        idx += 1
    if displays and not any(d.is_main for d in displays):
        d0 = displays[0]
        displays[0] = DisplayGeometry(
            display_id=d0.display_id,
            x=d0.x,
            y=d0.y,
            width_pt=d0.width_pt,
            height_pt=d0.height_pt,
            scale=d0.scale,
            is_main=True,
        )
    displays.sort(key=lambda d: (not d.is_main, d.x, d.y))
    return displays


def _parse_mutter() -> list[DisplayGeometry]:
    if not shutil.which("gdbus"):
        return []
    try:
        res = subprocess.run(
            [
                "gdbus",
                "call",
                "--session",
                "--dest",
                "org.gnome.Mutter.DisplayConfig",
                "--object-path",
                "/org/gnome/Mutter/DisplayConfig",
                "--method",
                "org.gnome.Mutter.DisplayConfig.GetCurrentState",
            ],
            capture_output=True,
            text=True,
            timeout=2,
            check=False,
        )
        if res.returncode != 0:
            return []
        text = res.stdout
    except Exception:
        return []
    displays: list[DisplayGeometry] = []
    # Logical monitor entries look like: (0, 0, 1.0, uint32 0, true, [...], {})
    # Physical mode size is parsed loosely from current mode if present.
    mode_match = re.search(r"'(\d+)x(\d+)@[0-9.]+'.*?'is-current': <true>", text)
    if mode_match:
        w, h = float(mode_match.group(1)), float(mode_match.group(2))
        for idx, m in enumerate(_MUTTER_LOGICAL.finditer(text), start=1):
            x, y, is_primary = float(m.group(1)), float(m.group(2)), m.group(3) == "true"
            displays.append(
                DisplayGeometry(
                    display_id=idx,
                    x=x,
                    y=y,
                    width_pt=w,
                    height_pt=h,
                    scale=1.0,
                    is_main=is_primary,
                )
            )
    displays.sort(key=lambda d: (not d.is_main, d.x, d.y))
    return displays


def list_displays() -> list[DisplayGeometry]:
    displays = _parse_xrandr()
    if displays:
        return displays
    displays = _parse_mutter()
    if displays:
        return displays
    return [DisplayGeometry(display_id=1, x=0.0, y=0.0, width_pt=1920.0, height_pt=1080.0, scale=1.0, is_main=True)]


def cursor_position() -> tuple[float, float]:
    if shutil.which("xdotool"):
        try:
            out = subprocess.run(
                ["xdotool", "getmouselocation", "--shell"],
                capture_output=True,
                text=True,
                timeout=1,
                check=False,
            ).stdout
            vals = dict(line.split("=", 1) for line in out.splitlines() if "=" in line)
            if "X" in vals and "Y" in vals:
                return float(vals["X"]), float(vals["Y"])
        except Exception:
            pass
    return 0.0, 0.0
