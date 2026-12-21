"""Teaching by saying it: "إذا قلت الشغل افتح التنزيلات", "when I say work
open Chrome". The phrase is kept with what it means, in the user's words, and
from then on saying it is saying that. What it means runs like any request:
a fast command, or the planner; the safety gate sees the real words.
"""

from __future__ import annotations

import re

from . import catalog
from .plan import _JOB_VERBS, _pronoun
from .text import fold

MAX_PHRASE_WORDS = 6
MAX_MEANING = 300

_START = re.compile(
    r"^\s*(?:(?:تعل[ّ]?م|احفظ|تذكر|learn|remember)\s*[:،,]?\s*(?:إن[ّ]?ه?|ان|that)?\s*)?"
    r"(?:و?(?:إذا|اذا|لما|لمن|لو|كل ?ما|عندما)\s+(?:ا?قلت|أ?قول|اقول|أقول)(?:\s*لك)?|when(?:ever)?\s+i\s+say|if\s+i\s+say)\s*[:،,]?\s*",
    re.I,
)
_QUOTED = re.compile(r"^[\"'“”«»‘’](.+?)[\"'“”«»‘’]\s*[:،,]?\s*(.+)$", re.S)
_MEANS = re.compile(
    r"\s*[:،,]?\s+(?:يعني|معناها|معناه|قصدي|اقصد|أقصد|ابغاك|أبغاك|ابيك|أبيك|ابغى|then|it\s+means|i\s+mean|you\s+should|do)\s+",
    re.I,
)
_DROP = re.compile(
    r"^(?:يعني|معناها|معناه|قصدي|اقصد|أقصد|ابغاك|أبغاك|ابيك|أبيك|then|means|it\s+means|i\s+mean|you\s+should)\s+", re.I
)
_VERB = _JOB_VERBS | frozenset(fold(w) for w in catalog.ACTION_STEMS)


def _is_verb(word: str) -> bool:
    f = fold(word).strip("،,:.")
    if f in _VERB or _pronoun(f) in _VERB:
        return True
    # "تفتح", "ابغاك تسكر": the you-form of an action.
    return len(f) >= 4 and f[0] == "ت" and (f[1:] in _VERB or "ا" + f[1:] in _VERB)


def parse(text: str) -> tuple[str, str] | None:
    """(phrase, meaning) when `text` teaches one, else None."""
    if not isinstance(text, str) or len(text) > 500 or "\n" in text.strip() or "?" in text or "؟" in text:
        return None
    m = _START.match(text)
    if not m:
        return None
    rest = text[m.end() :].strip()
    if q := _QUOTED.match(rest):
        phrase, meaning = q[1], q[2]
    elif (cut := _MEANS.search(rest)) and cut.start() > 0:
        phrase, meaning = rest[: cut.start()], rest[cut.end() :]
    elif len(cut2 := re.split(r"\s*[،,:]\s*", rest, maxsplit=1)) == 2:
        phrase, meaning = cut2
    else:
        # "إذا قلت الشغل افتح التنزيلات": the meaning starts at its verb,
        # never at the first word (that one is the phrase).
        words = rest.split()
        at = next((i for i, w in enumerate(words) if i and _is_verb(w)), None)
        if at is None:
            return None
        phrase, meaning = " ".join(words[:at]), " ".join(words[at:])
    phrase = phrase.strip(" \"'“”«»،,:.")
    meaning = _DROP.sub("", meaning.strip()).strip(" \"'“”«»،,:.")
    if not phrase or not meaning or len(phrase.split()) > MAX_PHRASE_WORDS or len(meaning) > MAX_MEANING:
        return None
    return phrase, meaning
