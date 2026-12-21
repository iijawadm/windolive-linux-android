"""Fast commands: the jobs most people ask for, run at once without a model.

"ورّيني سطح المكتب", "ارفع الصوت", "افتح اليوتيوب", "ابحث عن ... في
يوتيوب", "take a screenshot": recognized on this computer from a built-in
catalogue of everyday phrasings in Arabic dialects and English (catalog.py,
matcher.py), or from phrases this user taught it by using it (learned.py).

A match becomes ordinary command lines that the session runs like instant
commands (instant.py): through the safety gate, the mode (preview or real
control) and the client's own checks, under a short time limit. Anything
that is not clearly one command (a question, a negation, two jobs, an
unknown app, a phrase two commands fit) goes to the planner as before.

Windows only: the catalogue's keys are Windows shortcuts.
"""

from __future__ import annotations

from ..platforms import resolve_platform
from .learned import Phrases, steady_lines
from .matcher import Match, key_of
from .matcher import match as match_builtin
from .text import fold, words

__all__ = ["Match", "Phrases", "key_of", "match", "is_correction", "steady_lines"]


def match(
    text: str,
    *,
    platform: str | None,
    app_is_browser: bool = False,
    phrases: Phrases | None = None,
) -> tuple[Match | None, str]:
    """The fast command for `text`, or (None, why) for the planner."""
    try:
        if resolve_platform(platform) != "windows":
            return None, "not Windows"
    except ValueError:
        return None, "unknown platform"
    key = key_of(text) if isinstance(text, str) and len(text) <= 300 else ""
    if phrases is not None and key:
        if phrases.blocked(key):
            return None, "the user corrected this phrase before"
        learned = phrases.lookup(key)
        if learned:
            return Match("learned", key, text.strip()[:80], learned, key=key), "ok"
    return match_builtin(text, app_is_browser=app_is_browser)


# The first words of a correction right after a fast command.
_CORRECTIONS = (
    ("لا",),
    ("لاء",),
    ("لأ",),
    ("غلط",),
    ("خطا",),
    ("خطأ",),
    ("مو", "هذا"),
    ("مو", "هذي"),
    ("مب", "هذا"),
    ("مش", "ده"),
    ("مش", "هذا"),
    ("مش", "هيك"),
    ("مو", "كذا"),
    ("مش", "كده"),
    ("مو", "صح"),
    ("مش", "صح"),
    ("ما", "قلت", "كذا"),
    ("ما", "طلبت", "هذا"),
    ("no",),
    ("nope",),
    ("wrong",),
    ("not", "that"),
    ("that", "s", "wrong"),
    ("thats", "wrong"),
    ("that", "was", "wrong"),
    ("i", "didn", "t"),
    ("i", "didnt"),
)
_CORRECTIONS_FOLDED = tuple(tuple(fold(w) for w in c) for c in _CORRECTIONS)


def is_correction(text: str) -> bool:
    """True when `text` starts by saying the last command was wrong."""
    if not isinstance(text, str):
        return False
    w = words(text[:200])
    return any(tuple(w[: len(c)]) == c for c in _CORRECTIONS_FOLDED)
