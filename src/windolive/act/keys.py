"""Key names -> macOS virtual key codes (ANSI layout) and modifier flags.

Pure data, no pyobjc import, so the parser and tests can use it anywhere.
"""

from __future__ import annotations

import sys

KEY_CODES: dict[str, int] = {
    # letters
    "a": 0,
    "s": 1,
    "d": 2,
    "f": 3,
    "h": 4,
    "g": 5,
    "z": 6,
    "x": 7,
    "c": 8,
    "v": 9,
    "b": 11,
    "q": 12,
    "w": 13,
    "e": 14,
    "r": 15,
    "y": 16,
    "t": 17,
    "o": 31,
    "u": 32,
    "i": 34,
    "p": 35,
    "l": 37,
    "j": 38,
    "k": 40,
    "n": 45,
    "m": 46,
    # digits
    "1": 18,
    "2": 19,
    "3": 20,
    "4": 21,
    "6": 22,
    "5": 23,
    "9": 25,
    "7": 26,
    "8": 28,
    "0": 29,
    # punctuation
    "=": 24,
    "+": 24,
    "-": 27,
    "]": 30,
    "[": 33,
    "'": 39,
    ";": 41,
    "\\": 42,
    ",": 43,
    "/": 44,
    ".": 47,
    "`": 50,
    # named keys
    "return": 36,
    "tab": 48,
    "space": 49,
    "delete": 51,
    "escape": 53,
    "forwarddelete": 117,
    "home": 115,
    "end": 119,
    "pageup": 116,
    "pagedown": 121,
    "left": 123,
    "right": 124,
    "down": 125,
    "up": 126,
    "help": 114,
    "capslock": 57,
    "f1": 122,
    "f2": 120,
    "f3": 99,
    "f4": 118,
    "f5": 96,
    "f6": 97,
    "f7": 98,
    "f8": 100,
    "f9": 101,
    "f10": 109,
    "f11": 103,
    "f12": 111,
    "volumeup": 72,
    "volumedown": 73,
    "mute": 74,
    # modifiers
    "cmd": 55,
    "shift": 56,
    "option": 58,
    "control": 59,
    "fn": 63,
    "rightcmd": 54,
    "rightshift": 60,
    "rightoption": 61,
    "rightcontrol": 62,
}

# Keys only the Windows client knows (clients/windows/src/keys.rs): what the
# media keys of a keyboard do, whichever app is playing, and Print Screen.
MEDIA_KEYS = frozenset({"playpause", "nexttrack", "prevtrack", "printscreen"})

ALIASES: dict[str, str] = {
    "command": "cmd",
    "meta": "cmd",
    "super": "cmd",
    "win": "cmd",
    "⌘": "cmd",
    "rightwin": "rightcmd",
    "rightalt": "rightoption",
    "rightctrl": "rightcontrol",
    "alt": "option",
    "opt": "option",
    "⌥": "option",
    "ctrl": "control",
    "ctl": "control",
    "⌃": "control",
    "⇧": "shift",
    "enter": "return",
    "ret": "return",
    "↩": "return",
    "esc": "escape",
    "backspace": "delete",
    "bksp": "delete",
    "del": "forwarddelete",
    "pgup": "pageup",
    "pgdn": "pagedown",
    "page_up": "pageup",
    "page_down": "pagedown",
    "arrowleft": "left",
    "arrowright": "right",
    "arrowup": "up",
    "arrowdown": "down",
    "spacebar": "space",
    "minus": "-",
    "equal": "=",
    "equals": "=",
    "comma": ",",
    "period": ".",
    "slash": "/",
    "backslash": "\\",
    "semicolon": ";",
    "quote": "'",
    "backtick": "`",
    "grave": "`",
    "plus": "+",
}

# What models write for the same keys. An unknown key drops its line and the
# rest of the turn, so every usual spelling is known. Apart from ALIASES: the
# names a client reports for held keys (server/dispatch.py) go through those
# alone, as they do in the Rust gate.
SPELLINGS: dict[str, str] = {
    "windows": "cmd",
    "winkey": "cmd",
    "windowskey": "cmd",
    "leftwin": "cmd",
    "leftctrl": "control",
    "leftcontrol": "control",
    "leftshift": "shift",
    "leftalt": "option",
    "caps": "capslock",
    "leftarrow": "left",
    "rightarrow": "right",
    "uparrow": "up",
    "downarrow": "down",
    "prtscr": "printscreen",
    "prtscn": "printscreen",
    "prtsc": "printscreen",
    "printscr": "printscreen",
    "printscrn": "printscreen",
    "snapshot": "printscreen",
    "volup": "volumeup",
    "voldown": "volumedown",
    "volumemute": "mute",
    "audiovolumeup": "volumeup",
    "audiovolumedown": "volumedown",
    "audiovolumemute": "mute",
    "mediaplaypause": "playpause",
    "playpausemedia": "playpause",
    "mediapause": "playpause",
    "mediaplay": "playpause",
    "medianexttrack": "nexttrack",
    "medianext": "nexttrack",
    "mediaprevtrack": "prevtrack",
    "mediaprevioustrack": "prevtrack",
    "mediaprevious": "prevtrack",
    "previoustrack": "prevtrack",
}

MODIFIER_FLAGS: dict[str, int] = {
    "shift": 0x00020000,
    "control": 0x00040000,
    "option": 0x00080000,
    "cmd": 0x00100000,
    "fn": 0x00800000,
    "rightshift": 0x00020000,
    "rightcontrol": 0x00040000,
    "rightoption": 0x00080000,
    "rightcmd": 0x00100000,
}

MODIFIERS = frozenset(MODIFIER_FLAGS)


def normalize_key(name: str, *, spellings: bool = True) -> str | None:
    """Return the canonical key name, or None if unknown. `spellings`: also
    what a model may write for the key (volume_up, Print Screen, ArrowUp)."""
    k = name.strip().lower()
    if not k:
        return None
    if (len(k) == 1 and k in KEY_CODES) or k in MEDIA_KEYS:
        return k
    # Keep the internal Quartz names stable across platforms. On Windows
    # the literal Delete key is forward delete, while Backspace remains 0x08.
    if sys.platform == "win32" and k == "delete":
        return "forwarddelete"
    k = ALIASES.get(k, k)
    if spellings and k not in KEY_CODES and k not in MEDIA_KEYS:
        joined = "".join(c for c in k if c not in " _-")
        if len(joined) > 1:  # "-;" is a slip, not the semicolon key
            k = SPELLINGS.get(joined) or ALIASES.get(joined, joined)
    return k if k in KEY_CODES or k in MEDIA_KEYS else None


def parse_combo(combo: str) -> list[str] | None:
    """ "cmd+shift+t" -> ["cmd", "shift", "t"]; None if any key is unknown."""
    text = combo.strip()
    if text == "+":
        return None
    parts = [p for p in text.replace(" ", "").split("+")]
    # "cmd++" means cmd and "+"; treat empty trailing part as "+"
    if parts and parts[-1] == "" and text.endswith("++"):
        parts = parts[:-2] + ["+"]
    keys: list[str] = []
    for p in parts:
        if not p:
            return None
        n = normalize_key(p)
        if n is None:
            return None
        keys.append(n)
    return keys or None


def flags_for(keys: list[str] | set[str]) -> int:
    f = 0
    for k in keys:
        f |= MODIFIER_FLAGS.get(k, 0)
    return f
