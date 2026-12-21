"""Phrases this user taught Windolive by using it.

When the planner does a job that worked, and the job was only a few
position-free lines (open an app or site, press a shortcut), the request
that asked for it is kept with those lines: next time the same request (in
any spelling: matcher.key_of) runs at once, without the planner.

When the user corrects a fast command right after it ran ("لا، غلط",
"no, not that"), that request is blocked: it goes to the planner from then
on, and any lines learned for it are dropped.

One small JSON file in the data folder (~/.windolive/fast-phrases.json),
kept only while Memory is on; readable and editable by hand, and a broken
file is read as empty. Learned lines are ordinary command lines: they run
through the safety gate and the session's mode like any other line.
"""

from __future__ import annotations

import json
import os
import tempfile
import threading
import time
from pathlib import Path

from ..app_notes import _while_shared
from ..commands import Rejected, parse_line
from ..open_links import link_error

FILE_NAME = "fast-phrases.json"
MAX_LEARNED = 200
MAX_BLOCKED = 200
MAX_LINES = 3
MAX_KEY_CHARS = 120
MAX_LINE_CHARS = 300

# A learned job replays without looking at the screen, so only lines that
# do the same thing wherever the pointer is and whatever is on screen:
# opening an app, folder or link, and shortcuts with a modifier (or the
# volume keys). Never a click, typed text, a bare Enter or arrow key (they
# act on whatever happens to be focused), and never an element (#3).
_STEADY_KEYS = {"cmd", "control", "option", "rightcmd", "rightcontrol", "rightoption"}
_MEDIA_KEYS = {"volumeup", "volumedown", "mute"}
# Lines that do not act; they do not stop a job from being learned.
_QUIET_VERBS = {"say", "done", "note", "wait", "task", "inspect"}


def steady_lines(lines: list[str]) -> tuple[str, ...] | None:
    """The acting lines of a job when every one of them can be replayed
    blind (see above); None when any cannot, or there are none or too many."""
    kept: list[str] = []
    for line in lines:
        if not isinstance(line, str) or len(line) > MAX_LINE_CHARS:
            return None
        p = parse_line(line)
        if p is None:
            continue
        if isinstance(p, Rejected):
            return None
        verb = p.verb
        if verb in _QUIET_VERBS:
            continue
        if verb == "open":
            text = p.args.get("text", "")
            if not isinstance(text, str) or not text.strip() or link_error(text):
                return None
        elif verb == "press":
            keys = set(p.args.get("keys") or ())
            if not keys or not (keys & _STEADY_KEYS or keys <= _MEDIA_KEYS):
                return None
        else:
            return None
        kept.append(line.strip())
    if not kept or len(kept) > MAX_LINES:
        return None
    return tuple(kept)


class Phrases:
    """learned: key -> {"text", "lines", "t", "uses"}; blocked: key -> t.

    `path` None keeps everything in this process only (Memory off)."""

    def __init__(self, path: str | Path | None):
        self.path = Path(path).expanduser() if path else None
        self._lock = threading.Lock()
        self._learned: dict[str, dict] = {}
        self._blocked: dict[str, float] = {}
        self._mtime: float | None = None

    @classmethod
    def in_data_dir(cls, data_dir: str | Path | None) -> Phrases:
        return cls(Path(data_dir).expanduser() / FILE_NAME if data_dir else None)

    # ------------------------------------------------------------------ read
    def _refresh(self) -> None:
        """Re-read the file when it changed on disk (a hand edit, another
        brain). Cheap: one stat per request. Never raises."""
        if self.path is None:
            return
        try:
            mtime = self.path.stat().st_mtime
        except OSError:
            if self._mtime is not None:  # deleted by hand: forget it all
                self._learned, self._blocked, self._mtime = {}, {}, None
            return
        if mtime == self._mtime:
            return
        learned: dict[str, dict] = {}
        blocked: dict[str, float] = {}
        try:
            raw = json.loads(self.path.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            raw = {}
        if isinstance(raw, dict):
            for e in raw.get("learned", []) if isinstance(raw.get("learned"), list) else []:
                if not isinstance(e, dict) or not isinstance(e.get("key"), str):
                    continue
                lines = steady_lines(e.get("lines") if isinstance(e.get("lines"), list) else [])
                key = e["key"].strip()
                if lines and key and len(key) <= MAX_KEY_CHARS:
                    learned[key] = {
                        "text": str(e.get("text", key))[:300],
                        "lines": list(lines),
                        "t": _num(e.get("t")),
                        "uses": int(_num(e.get("uses"))),
                    }
            for e in raw.get("blocked", []) if isinstance(raw.get("blocked"), list) else []:
                if isinstance(e, dict) and isinstance(e.get("key"), str) and e["key"].strip():
                    blocked[e["key"].strip()] = _num(e.get("t"))
        self._learned, self._blocked, self._mtime = learned, blocked, mtime

    def lookup(self, key: str) -> tuple[str, ...] | None:
        with self._lock:
            self._refresh()
            e = self._learned.get(key)
            return tuple(e["lines"]) if e else None

    def blocked(self, key: str) -> bool:
        with self._lock:
            self._refresh()
            return key in self._blocked

    def items(self) -> dict:
        with self._lock:
            self._refresh()
            return {
                "learned": [{"key": k, **v} for k, v in self._learned.items()],
                "blocked": [{"key": k, "t": t} for k, t in self._blocked.items()],
            }

    # ----------------------------------------------------------------- write
    def learn(self, key: str, text: str, lines: list[str]) -> bool:
        """Keep `lines` for `key` when they can be replayed blind. False when
        not kept (not steady, blocked, or an empty or long key)."""
        steady = steady_lines(lines)
        if not steady or not key or len(key) > MAX_KEY_CHARS:
            return False
        with self._lock:
            self._refresh()
            if key in self._blocked:
                return False
            old = self._learned.pop(key, None)
            self._learned[key] = {
                "text": " ".join(text.split())[:300],
                "lines": list(steady),
                "t": time.time(),
                "uses": old["uses"] if old and old["lines"] == list(steady) else 0,
            }
            while len(self._learned) > MAX_LEARNED:  # the oldest go first
                del self._learned[next(iter(self._learned))]
            self._save()
        return True

    def used(self, key: str) -> None:
        with self._lock:
            self._refresh()
            if key in self._learned:
                self._learned[key]["uses"] += 1
                self._save()

    def block(self, key: str) -> None:
        """Never run `key` fast again (the user said it was wrong)."""
        if not key:
            return
        with self._lock:
            self._refresh()
            self._learned.pop(key, None)
            self._blocked.pop(key, None)
            self._blocked[key] = time.time()
            while len(self._blocked) > MAX_BLOCKED:
                del self._blocked[next(iter(self._blocked))]
            self._save()

    def forget(self, text: str = "") -> int:
        """Drop learned and blocked phrases whose key or text contains `text`
        (all of them when empty); returns how many."""
        from .matcher import key_of

        want = key_of(text) if text.strip() else ""
        with self._lock:
            self._refresh()
            before = len(self._learned) + len(self._blocked)
            self._learned = {
                k: v for k, v in self._learned.items() if want and want not in k and want not in key_of(v["text"])
            }
            self._blocked = {k: t for k, t in self._blocked.items() if want and want not in k}
            gone = before - len(self._learned) - len(self._blocked)
            if gone:
                self._save()
        return gone

    def _save(self) -> None:
        """Replace the file atomically (owner-only). Call with the lock held.
        A write that fails (full disk, a locked file) keeps memory as it is."""
        if self.path is None:
            return
        data = {
            "version": 1,
            "learned": [{"key": k, **v} for k, v in self._learned.items()],
            "blocked": [{"key": k, "t": t} for k, t in self._blocked.items()],
        }
        try:
            self.path.parent.mkdir(parents=True, exist_ok=True)
            fd, tmp = tempfile.mkstemp(dir=self.path.parent, prefix=self.path.name + ".", suffix=".tmp")
            try:
                with os.fdopen(fd, "w", encoding="utf-8") as fh:
                    json.dump(data, fh, ensure_ascii=False, indent=1)
                _while_shared(lambda: os.replace(tmp, self.path))
            except BaseException:
                Path(tmp).unlink(missing_ok=True)
                raise
            self._mtime = self.path.stat().st_mtime
        except OSError:
            pass


def _num(v: object) -> float:
    return float(v) if isinstance(v, (int, float)) and not isinstance(v, bool) else 0.0
