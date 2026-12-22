"""Files, the Recycle Bin and recording the screen: jobs Windows does itself.

* "ضع الملف على سطح المكتب", "قص الملف وحطه في التنزيلات" ->
  `window move_files "Desktop"`: the files selected in the folder in front.
  A file said by its name is the planner's job: it has to be selected first.
* "فرغ سلة المحذوفات" -> `window empty_bin`: one question, from the gate.
* "سجل الشاشة فيديو", "وقف التسجيل" -> `window record_start|record_stop`.
* "اخفي أيقونات سطح المكتب" -> `window hide_icons|show_icons`.
* "احفظ المستند على سطح المكتب باسم تقرير" -> `window save_as "Desktop/تقرير"`.
* "ابحث عن واتساب في متجر مايكروسوفت" -> the Store itself, on that search.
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
_OPEN = _f("افتح افتحي افتحلي فتح تفتح open")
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
    if f[0] in _OPEN and rest & _RECORDING:
        return "record_start"  # "افتح تسجيل الشاشة فيديو"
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


_HIDE = _f("اخفي اخف خفي تخفي اخفاء باخفاء شيل شل hide")
_SHOW = _f("اظهر اظهري تظهر اظهار باظهار رجع رجعي رجعلي ارجاع بارجاع اعرض وريني ورني طلع show restore")
_ICONS = _f("ايقونات الايقونات ايقونه الايقونه icons")
_ON_DESKTOP = _f("سطح المكتب الديسكتوب ديسكتوب desktop في على علي من اللي الي the my on from all كل جميع")


def _way(word: str) -> str | None:
    """hide or show, also as "بإخفائها" and "أظهرها"."""
    base = _without_pronoun(word)
    forms = {word, base, base.removesuffix("ي") + "ء", base.removesuffix("ئ") + "ء", base + "ء"}
    if forms & _HIDE:
        return "hide_icons"
    return "show_icons" if forms & _SHOW else None


def _polite(f: list[str]) -> list[str]:
    return f[1:] if len(f) > 1 and f[0] in _f("قم قومي سوي") else f


def icons(f: list[str]) -> str | None:
    """ "اخفي أيقونات سطح المكتب": "hide_icons", "show_icons" or None."""
    f = _polite(f)
    if not 2 <= len(f) <= 9 or not set(f[1:]) & _ICONS or not set(f[1:]) <= _ICONS | _ON_DESKTOP:
        return None
    return _way(f[0]) if f[0] == _without_pronoun(f[0]) or not _without_pronoun(f[0]) else None


def icons_again(f: list[str], last_lines) -> str | None:
    """ "أظهرها", "رجعها", "hide them" right after the icons went or came."""
    if not any(line in ("window hide_icons", "window show_icons") for line in last_lines):
        return None
    f = [x for x in _polite(f) if x not in _f("مره ثانيه ثاني كمان again back them it")]
    return _way(f[0]) if len(f) == 1 else None


_STORE = re.compile(
    r"(?:^|\s)(?P<to>في|من|علي|ب|in|on|from)?\s*(?:the\s+)?"
    r"(?:[بل]?(?:ال)?متجر\s+(?:مايكروسوفت|ميكروسوفت|ويندوز|microsoft|windows)|(?:ب?ال|لل)متجر"
    r"|(?:microsoft|windows|app|مايكروسوفت)\s+(?:store|ستور))(?=\s|$)"
)
_LOOK = _f(
    "شوف شوفي شوفلي ابحث ابحثي ابحثلي بحث تبحث دور دوري دورلي لقي طلع طلعلي جيب هات افتح افتحي افتحلي search find look open show"
)
_ABOUT = _f(
    "عن علي لي برنامج البرنامج تطبيق التطبيق لعبه اخر احدث اصدار نسخه له لها منه منها the app program game latest "
    "newest version of for me up"
)


def in_store(folded: list[str]) -> bool:
    """Is the request about something in the Microsoft Store?"""
    return bool(_STORE.search(" ".join(folded)))


def store_search(folded: list[str], written: list[str]) -> str:
    """What to look for in the Store, "" when the request is another job
    (installing it is the planner's: a search alone would be half of it)."""
    if len(folded) != len(written) or len(folded) < 3 or folded[0] not in _LOOK:
        return ""
    text = " ".join(folded)
    m = _STORE.search(text)
    if m is None:
        return ""
    first = len(text[: m.start()].split())
    last = first + len(m.group().split())
    if first == 1 and last < len(folded):
        # "افتح متجر مايكروسوفت وابحث عن واتساب"
        first, last = last, len(folded)
        if folded[first] in _AND:
            first += 1
        if first >= last or folded[first].removeprefix("و") not in _LOOK:
            return ""
        said = range(first + 1, last)
    elif last == len(folded):
        said = range(1, first)
    else:
        return ""
    kept = [i for i in said if folded[i] not in _ABOUT and folded[i] not in _f("فيه فيها there")]
    if not kept or len(kept) > 6 or any(folded[i].removeprefix("و") in _LOOK | _f("نزل ثبت حمل install") for i in kept):
        return ""
    return " ".join(written[i] for i in kept)


_SAVE = _f("احفظ احفظي احفظلي حفظ تحفظ خزن save")
_DOC = _f(
    "المستند مستند الملف ملف الوثيقه وثيقه الورد الوورد وورد الورقه النص القصيده الرسمه it this the document file my "
    "هذا هذه هذي لي"
)
_NAMED = _f("باسم بعنوان اسمه اسمها سمه سمها وسمه وسمها as called named")
_IN_PLACE = _f("في ب داخل على علي in inside on to")
_BAD = re.compile(r'[\\/:*?"<>|]')


def save_as(folded: list[str], source) -> tuple[str, str] | None:
    """(folder, name) of "احفظ المستند على سطح المكتب باسم تقرير"; None
    unless both are said. `source(i, j)`: those words as they were written."""
    f = folded
    if len(f) < 4 or not (f[0] in _SAVE or _without_pronoun(f[0]) in _SAVE):
        return None
    i = 1
    while i < len(f) and f[i] in _DOC:
        i += 1
    n = next((k for k in range(i, len(f)) if f[k] in _NAMED), None)
    if n is None:
        return None
    if n > i:
        place, name = _place(f[i:n]), source(n + 1, len(f))
    else:
        at = max((k for k in range(n + 2, len(f)) if f[k] in _IN_PLACE), default=0)
        place, name = (_place(f[at:]), source(n + 1, at)) if at else ("", "")
    name = name.strip()
    return (place, name) if place and name and len(name) <= 80 and not _BAD.search(name) else None


_BROWSER = re.compile(r"(?:google )?chrome|(?:microsoft )?edge|firefox|brave|opera|browser", re.I)
_LOOKS_UP = _f("ابحث ابحثي ابحثلي بحث تبحث دور دوري دورلي search google lookup")
_WEB = _f(
    "كروم جوجل قوقل ايدج فايرفوكس متصفح المتصفح بروفايل موقع الموقع صفحه الصفحه رابط الرابط لينك نت النت انترنت الانترنت ويب "
    "جيميل يوتيوب تويتر فيسبوك انستقرام تبويب تاب chrome google edge firefox brave opera browser profile site website page "
    "link web internet online url tab gmail youtube www http https com"
)


def is_browser(name: str) -> bool:
    """`open "Chrome"`, with or without a profile."""
    return bool(_BROWSER.fullmatch(name.partition(" profile ")[0].strip()))


def about_the_web(folded: list[str]) -> bool:
    """Does the request leave room for a browser? It names one, a site or a
    page, or asks to look something up."""
    forms = {x for w in folded for x in (w, w.removeprefix("ال"), w[1:] if w[:1] in "بلوف" else w)}
    return bool(
        forms & (_WEB | _LOOKS_UP | _f("سعر طقس الطقس اخبار حجز احجز اشتر price weather news buy book"))
    ) or any("." in w for w in folded)
