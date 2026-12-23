"""Windolive's own pages, asked for by name: "افتح ويندو لايف", "وريني
ذاكرتي", "وش آخر المشاكل". The app is not a program it finds on the PC: its
own name opens its own window, never a folder or a program that sounds alike
(0.9.10 opened a folder called "لايف")."""

from __future__ import annotations

import re

from .text import fold

# The name as people say and as speech recognition writes it.
_NAME = r"(?:ويندو ?لايف|وندو ?لايف|ويندوز لايف|ويندولايف|windo ?live|window ?live|windows live|windolive)"
_ASK = r"(?:(?:افتح|افتحي|ورني|وريني|اعرض|اعرضي|اظهر|اظهري|شوف|ابي|ابغي|ابغا|عايز|بدي|وين|فين|روح|open|show|show me|see|go to) (?:لي |على |علي |ل|the |my )?)"
_APP = r"(?:(?:تطبيق|برنامج|نافذه|صفحه|شاشه|app|the app|window|page) )?"
_YOURS = r"(?: (?:حقتك|حقك|تبعك|بتاعتك|بتاعك|تبعتك|حق " + _NAME + r"|" + _NAME + r"))"
_PAGES = (
    (
        "memory",
        re.compile(
            rf"^{_ASK}?{_APP}(?:ذاكرتي|الذاكره|ذاكرتك|ذاكره {_NAME}|my memory|your memory|memory)$|"
            # 0.9.12: asked aloud, one fact was read out and no page opened.
            r"^(?:وش|ايش|ايه|شو|ماذا) (?:اللي |الي )?(?:تتذكر|تتذكره|تذكر|تعرف|تعرفه|حافظ|حافظه) (?:عني|مني)$|"
            r"^what do you (?:remember|know) about me$"
        ),
    ),
    (
        "problems",
        re.compile(
            rf"^{_ASK}?{_APP}(?:اخر )?(?:المشاكل|مشاكل {_NAME}|الاعطال|سجل الاعطال|سجل المشاكل|"
            r"(?:the )?(?:latest |last )?problems|(?:the )?fault log)$|"
            r"^(?:وش|ايش|ايه|شو) (?:اخر )?(?:المشاكل|الاعطال)$|^what went wrong$"
        ),
    ),
    (
        "settings",
        re.compile(
            rf"^{_ASK}{_APP}{_NAME}$|"
            rf"^{_ASK}?{_APP}(?:اعدادات|الاعدادات|اعداداتك|settings|the settings|your settings){_YOURS}$|"
            rf"^{_ASK}{_APP}(?:اعداداتك|your settings)$"
        ),
    ),
)
LABELS = {
    "settings": ("فتح إعدادات Windolive", "open Windolive's settings"),
    "memory": ("فتح ذاكرتي", "open My memory"),
    "problems": ("فتح آخر المشاكل", "open Latest problems"),
}


def _bare(text: str) -> str:
    return " ".join(fold(re.sub(r"[\"'“”«»،,.!؟?:]", " ", str(text))).split())


def page(text: str) -> str | None:
    """The page of the app this request opens: "settings", "memory" or
    "problems"; None when it asks for anything else."""
    if not isinstance(text, str) or len(text) > 80:
        return None
    said = _bare(text)
    return next((name for name, ask in _PAGES if ask.match(said)), None)
