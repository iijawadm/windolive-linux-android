"""Text normalization for fast commands: Arabic in all its everyday spellings
(Gulf, Saudi, Egyptian, Levantine, MSA) and English, reduced to one form.

Speech to text and keyboards write the same word many ways: أظهر / اظهر /
إظهر, سطح المكتب / سطح المكتبة, ورّيني / وريني, صورة / صوره, شاشة / شاشه.
Everything here is pure string work (no model, no file, no network) and
runs in microseconds, so it can sit in front of every request.
"""

from __future__ import annotations

import re
import unicodedata

# Harakat, shadda, sukun, superscript alef and Quranic marks: never part of
# the meaning a user means by a command.
_DIACRITICS = re.compile(r"[\u0610-\u061a\u064b-\u065f\u0670\u06d6-\u06ed]")
_TATWEEL = "\u0640"
_LETTERS = str.maketrans(
    {
        "أ": "ا",
        "إ": "ا",
        "آ": "ا",
        "ٱ": "ا",
        "ى": "ي",
        "ی": "ي",  # Persian yeh, common on some keyboards
        "ئ": "ي",
        "ؤ": "و",
        "ة": "ه",
        "ک": "ك",
        "گ": "ك",
        "چ": "ج",
        "ڤ": "ف",
        "پ": "ب",
        "٠": "0",
        "١": "1",
        "٢": "2",
        "٣": "3",
        "٤": "4",
        "٥": "5",
        "٦": "6",
        "٧": "7",
        "٨": "8",
        "٩": "9",
        "۰": "0",
        "۱": "1",
        "۲": "2",
        "۳": "3",
        "۴": "4",
        "۵": "5",
        "۶": "6",
        "۷": "7",
        "۸": "8",
        "۹": "9",
    }
)
# Anything that is not a letter or digit separates words. Apostrophes go
# away inside a word ("don't" -> "dont") so the guards below can read it.
_APOSTROPHE = re.compile(r"(?<=\w)['’](?=\w)")
_SEPARATOR = re.compile(r"[^\w]+|_+")
# A letter said long ("افتحححح", "pleeease") is the same word.
_STRETCH = re.compile(r"([^\W\d])\1{2,}")  # never digits: 111 is not 1

# Prefixes glued to an Arabic noun: the article and the prepositions that
# take it ("للديسكتوب", "باليوتيوب", "عالشاشه"). Longest first.
_ARTICLE_PREFIXES = ("وال", "بال", "فال", "كال", "عال", "لل", "ال")


def is_arabic(word: str) -> bool:
    return any("\u0600" <= c <= "\u06ff" for c in word)


def fold(text: str) -> str:
    """One spelling for a whole text: NFKC, lowercase, no diacritics or
    tatweel, one alef, ه for ة, ي for ى, Western digits, no stretched letters."""
    text = unicodedata.normalize("NFKC", text).lower()
    text = _DIACRITICS.sub("", text).replace(_TATWEEL, "")
    text = text.translate(_LETTERS)
    text = _APOSTROPHE.sub("", text)
    return _STRETCH.sub(r"\1", text)


def words(text: str) -> list[str]:
    """`fold(text)` split into words (letters and digits only)."""
    return [w for w in _SEPARATOR.split(fold(text)) if w]


def stem(word: str) -> str:
    """A word without the Arabic article or a glued preposition+article:
    "المكتب" -> "مكتب", "للديسكتوب" -> "ديسكتوب", "باليوتيوب" -> "يوتيوب".
    Short words keep their letters ("الي", "الا" stay)."""
    if not is_arabic(word):
        return word
    for p in _ARTICLE_PREFIXES:
        if word.startswith(p) and len(word) - len(p) >= 3:
            return word[len(p) :]
    return word


def near(a: str, b: str) -> bool:
    """Same word, or one letter off inside a word of 5+ letters (a typo or
    a misheard letter: "يتيوب", "screnshot"). The first and last letters
    must agree: "محاسبه" (accounting) is not "حاسبه" (calculator). Shorter
    words must be exact: ارفع / ارجع or mute / mate are different commands."""
    if a == b:
        return True
    if min(len(a), len(b)) < 5 or abs(len(a) - len(b)) > 1:
        return False
    if a[0] != b[0] or a[-1] != b[-1]:
        return False
    return _edit_distance_at_most_one(a, b)


def _edit_distance_at_most_one(a: str, b: str) -> bool:
    if len(a) > len(b):
        a, b = b, a
    i = j = 0
    edits = 0
    while i < len(a) and j < len(b):
        if a[i] == b[j]:
            i += 1
            j += 1
            continue
        edits += 1
        if edits > 1:
            return False
        if len(a) == len(b):
            i += 1
        j += 1
    return edits + (len(b) - j) + (len(a) - i) <= 1
