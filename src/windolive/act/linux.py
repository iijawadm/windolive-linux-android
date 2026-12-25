"""Live Linux input backend using tine (uinput + visual cursor), wl-copy, ydotool, and xdotool."""

from __future__ import annotations

import shutil
import subprocess
import time

from .events import OSEvent

_KEY_MAP = {
    "control": "ctrl",
    "ctrl": "ctrl",
    "cmd": "super",
    "super": "super",
    "win": "super",
    "meta": "super",
    "option": "alt",
    "alt": "alt",
    "shift": "shift",
    "return": "enter",
    "enter": "enter",
    "escape": "esc",
    "esc": "esc",
    "backspace": "backspace",
    "forwarddelete": "delete",
    "delete": "delete",
    "tab": "tab",
    "space": "space",
}


class LinuxBackend:
    """Posts OSEvents on Linux Wayland/X11 via tine, with ydotool/xdotool fallbacks."""

    name = "linux-tine"

    def __init__(self) -> None:
        self._tine = shutil.which("tine")
        self._ydotool = shutil.which("ydotool")
        self._xdotool = shutil.which("xdotool")
        self._wl_copy = shutil.which("wl-copy")
        self.buttons_down: set[str] = set()
        self.down_keys: list[str] = []
        self._cursor_xy: tuple[float, float] = (0.0, 0.0)

    def _norm_key(self, key: str | None) -> str:
        k = (key or "").strip().lower()
        return _KEY_MAP.get(k, k)

    def _run(self, argv: list[str], *, input_bytes: bytes | None = None, timeout: float = 4.0) -> bool:
        try:
            res = subprocess.run(
                argv,
                input=input_bytes,
                capture_output=True,
                timeout=timeout,
                check=False,
            )
            return res.returncode == 0
        except Exception:
            return False

    def _click(self, x: int, y: int, button: str = "left", double: bool = False) -> None:
        if self._tine:
            argv = [self._tine, "click", f"{x},{y}", "--button", button]
            if double:
                argv.append("--double")
            if self._run(argv):
                return
        if self._xdotool:
            btn = {"left": "1", "middle": "2", "right": "3"}.get(button, "1")
            args = [self._xdotool, "mousemove", str(x), str(y), "click"]
            if double:
                args.extend(["--repeat", "2"])
            args.append(btn)
            self._run(args)

    def _press_combo(self, keys: list[str]) -> None:
        combo = "+".join(k for k in keys if k)
        if not combo:
            return
        if self._tine and self._run([self._tine, "key", combo]):
            return
        if self._xdotool:
            self._run([self._xdotool, "key", combo])

    def _type_text(self, text: str) -> None:
        if not text:
            return
        # Use wl-copy + Ctrl+V for non-ASCII / Arabic / multiline text so layout doesn't mangle chars.
        if (not text.isascii() or "\n" in text) and self._wl_copy:
            if self._run([self._wl_copy, "--"], input_bytes=text.encode("utf-8")):
                self._press_combo(["ctrl", "v"])
                return
        if self._tine and self._run([self._tine, "type", text]):
            return
        if self._ydotool and self._run([self._ydotool, "type", "--", text]):
            return
        if self._xdotool:
            self._run([self._xdotool, "type", "--clearmodifiers", "--", text])

    def post(self, e: OSEvent) -> None:
        if e.kind == "sleep":
            time.sleep(max(0.0, e.ms / 1000.0))
            return
        if e.kind == "mouse_move":
            if e.x is not None and e.y is not None:
                self._cursor_xy = (float(e.x), float(e.y))
            return
        if e.kind == "mouse_down":
            x, y = (e.x, e.y) if e.x is not None and e.y is not None else self._cursor_xy
            self._cursor_xy = (float(x), float(y))
            self.buttons_down.add(e.button)
            self._click(int(round(x)), int(round(y)), e.button, double=e.click_state >= 2)
            return
        if e.kind == "mouse_up":
            self.buttons_down.discard(e.button)
            return
        if e.kind == "mouse_drag":
            sx, sy = self._cursor_xy
            if e.x is not None and e.y is not None:
                ex, ey = float(e.x), float(e.y)
                self._cursor_xy = (ex, ey)
                if self._xdotool:
                    self._run(
                        [
                            self._xdotool,
                            "mousemove",
                            str(int(round(sx))),
                            str(int(round(sy))),
                            "mousedown",
                            "1",
                            "mousemove",
                            str(int(round(ex))),
                            str(int(round(ey))),
                            "mouseup",
                            "1",
                        ]
                    )
            return
        if e.kind == "scroll":
            if self._xdotool:
                if e.dy > 0:
                    self._run([self._xdotool, "click", "--repeat", str(min(10, max(1, abs(e.dy)))), "4"])
                elif e.dy < 0:
                    self._run([self._xdotool, "click", "--repeat", str(min(10, max(1, abs(e.dy)))), "5"])
            return
        if e.kind == "key_down":
            k = self._norm_key(e.key)
            if k and k not in self.down_keys:
                self.down_keys.append(k)
            return
        if e.kind == "key_up":
            k = self._norm_key(e.key)
            if self.down_keys:
                combo = list(self.down_keys)
                self.down_keys.clear()
                self._press_combo(combo)
            elif k:
                self._press_combo([k])
            return
        if e.kind == "unicode" and e.text:
            self._type_text(e.text)

    def release_all(self) -> list[str]:
        released = list(self.down_keys) + [f"mouse_{b}" for b in sorted(self.buttons_down)]
        self.down_keys.clear()
        self.buttons_down.clear()
        return released
