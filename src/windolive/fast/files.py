"""Files, the Recycle Bin and recording the screen: jobs Windows does itself.

* "ضع الملف على سطح المكتب", "قص الملف وحطه في التنزيلات" ->
  `window move_files "Desktop"`: the files selected in the folder in front.
  A file said by its name is the planner's job: it has to be selected first.
* "فرغ سلة المحذوفات" -> `window empty_bin`: one question, from the gate.
* "سجل الشاشة فيديو", "وقف التسجيل" -> `window record_start|record_stop`.
* "أرسل التصوير لكلود": about a picture that was just taken (`sends_picture`).

Every word of a request has to be known here, else it is not matched.
"""

from __future__ import annotations

import re

from .text import fold, stem


def _f(words: str) -> frozenset[str]:
    return frozenset(fold(w) for w in words.split())


_FILE = _f(
    "ملف الملف ملفات الملفات ملفي ملفاتي صوره الصوره صور الصور فيديو الفيديو مجلد المجلد فولدر الفولدر "
    "المحدد المحدده المحددين المختار المختاره file files folder photo photos picture pictures video selected selection"
)
_THIS = _f("هذا هذه هذي هاذي هاي ذي ذا دي ده دا هذول ذول the this these that it them اللي الي حددته حددتها محدد محدده")
_MOVE = _f("انقل انقلي نقل تنقل ضع ضعي تضع حط حطي تحط ودي قص قصي تقص move put cut")
_COPY = _f("انسخ انسخي نسخ تنسخ copy")
_PASTE = _f("ضع ضعي حط حطي الصق لصق انقل ودي paste put move")
_TO = _f("في ب داخل علي على الى الي ل in inside into on to onto")
_AND = _f("و ثم بعدين وبعدين and then")
_PRONOUNS = ("هم", "ها", "ه")

_PLACES = {
    "Desktop": "سطح المكتب|المكتب|الديسكتوب|ديسكتوب|desktop",
    "Downloads": "التنزيلات|تنزيلات|التحميلات|الداونلود|downloads",
    "Documents": "المستندات|مستندات|الوثائق|documents",
    "Pictures": "مجلد الصور|pictures folder",
    "Music": "مجلد الموسيقى|music folder",
    "Videos": "مجلد الفيديو|مجلد الفيديوهات|videos folder",
}
_PLACE = {tuple(fold(w) for w in said.split()): name for name, all_ in _PLACES.items() for said in all_.split("|")}


def _place(words: list[str]) -> str:
    """The folder `words` name, with the "to" before it."""
    words = [w for w in words if w not in _f("the my مجلد" if len(words) > 2 else "the my")]
    if words and words[0] in _TO:
        words = words[1:]
    if not words:
        return ""
    first = words[0]
    forms = [first]
    if first.startswith("لل"):
        forms.append("ال" + first[2:])  # "للتنزيلات"
    elif len(first) > 3 and first[0] in "بل":
        forms.append(first[1:])  # "لسطح المكتب", "بالتنزيلات"
    return next((_PLACE[p] for x in forms if (p := (x, *words[1:])) in _PLACE), "")


def _without_pronoun(word: str) -> str:
    return next((word[: -len(p)] for p in _PRONOUNS if word.endswith(p) and len(word) - len(p) >= 2), "")


def place_files(f: list[str]) -> tuple[str, str] | None:
    """("move_files" | "copy_files", the folder), when every word is about
    putting the selected files into one of the user's folders."""
    if len(f) < 2:
        return None
    if f[0] in _MOVE | _COPY:
        verb, i, about = f[0], 1, False
    elif (verb := _without_pronoun(f[0])) in _MOVE | _COPY:
        i, about = 1, True
    else:
        return None
    while i < len(f) and f[i] in _FILE | _THIS:
        about, i = True, i + 1
    if not about:
        return None
    # "قص الملف وحطه على ..."
    if i < len(f) and f[i] in _AND:
        i += 1
    if i < len(f):
        second = f[i].removeprefix("و")
        if second in _PASTE or _without_pronoun(second) in _PASTE:
            i += 1
            while i < len(f) and f[i] in _FILE | _THIS:
                i += 1
    to = _place(f[i:])
    return ("copy_files" if verb in _COPY else "move_files", to) if to else None


_EMPTY = _f("فرغ فرغي فرغلي افرغ تفرغ افراغ تفريغ فضي فض تفضي نظف نظفي تنظيف امسح empty clear")
_BIN = _f("سله السله الزباله المهملات المحذوفات القمامه بن recycle bin trash the my لي هذي هذه")
_BIN_NAMES = _f("سله السله المهملات المحذوفات القمامه bin trash")


def empties_bin(f: list[str]) -> bool:
    if len(f) >= 3 and f[0] in _f("سوي اعمل قم قومي"):  # "قم بإفراغ سلة المهملات"
        f = [f[1].removeprefix("ب"), *f[2:]]
    return 2 <= len(f) <= 5 and f[0] in _EMPTY and set(f[1:]) <= _BIN and bool(set(f[1:]) & _BIN_NAMES)


_RECORD = _f("سجل سجلي سجللي سجلي تسجل تسجلي تسجللي صور صورلي تصور record")
_BEGIN = _f("ابدا ابدي ابدئي تبدا شغل شغلي تشغل start begin")
_END = _f("وقف وقفي توقف اوقف اوقفي ايقاف انهي انه خلص اقفل سكر قفل stop end finish")
_RECORDING = _f("تسجيل التسجيل بتسجيل recording")
_SCREEN = _f("شاشه الشاشه شاشتي screen")
_VIDEO = _f("فيديو الفيديو video")
_EXTRA = _f("لي الان الحين دحين هلا من a the my of now")


def records(f: list[str]) -> str | None:
    """ "record_start", "record_stop" or None."""
    if not 2 <= len(f) <= 7:
        return None
    rest = set(f[1:])
    known = _SCREEN | _VIDEO | _RECORDING | _EXTRA
    if not rest <= known:
        return None
    if f[0] in _END:
        return "record_stop" if rest & _RECORDING else None
    if not rest & _SCREEN:
        return None  # a voice, a call: not the screen
    if f[0] in _RECORD:
        # "صور الشاشة" is a screenshot; with "فيديو" it is a recording.
        return "record_start" if f[0].removeprefix("ت") not in _f("صور صورلي") or rest & _VIDEO else None
    return "record_start" if f[0] in _BEGIN and rest & _RECORDING else None


_SEND = re.compile(
    r"(?:^|\s)[وف]?(?:ا?رسل|ترسل|ابعث|ابعت|تبعث|تبعت|دز|شارك|ارفق|حط|ضع|الصق|send|share|attach|paste)(?:ها|ه|لي)?(?=\s|$)"
)
_PICTURE = frozenset(
    map(stem, _f("التصوير تصوير اللقطه لقطه لقطة سكرين سكرينشوت سكرينشت الصوره screenshot screen-shot picture image"))
)


def sends_picture(folded: list[str]) -> bool:
    """Is the request to send a picture there is already ("أرسل التصوير
    لكلود"), and not to take one ("صور الشاشة وأرسلها")?"""
    if any(w.removeprefix("و") in _f("صور صورلي خذ خذلي خد التقط take capture") for w in folded):
        return False
    return bool(_SEND.search(" ".join(folded))) and any(stem(w) in _PICTURE for w in folded)


def moves_files(folded: list[str]) -> bool:
    """Is the task about moving or copying a file, whatever else it says?"""
    verbs = {w.removeprefix("و") for w in folded}
    verbs |= {_without_pronoun(w) for w in verbs}
    return bool(verbs & (_MOVE | _COPY)) and any(w in _FILE or w.removeprefix("ال") in _FILE for w in folded)
