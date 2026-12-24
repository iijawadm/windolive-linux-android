"""Where a request works: a new page, the page that is open, or the web page
in front. One rule for the direct commands and for a model's lines:

- "write ..." goes on a new page;
- a follow-up ("go on", "add", "under it", "here") stays where he is;
- "clear it and write ..." is one wish, so it is asked about once.

Words only: what is in front is the caller's to know.
"""

from __future__ import annotations

import re

from . import catalog, named
from .matcher import clean
from .text import fold


def _f(words: str) -> frozenset[str]:
    return frozenset(fold(w) for w in words.split())


# He goes on with what is there already.
_GOES_ON = _f(
    "كمل كملي اكمل كمله كملها تابع واصل زود زودي زيد زيدي ضيف اضف ضيفي اضيف كمان نفس نفسه نفسها "
    "continue append add also same"
)
_HERE = _f("هنا هنيه تحت تحته تحتها فوق فوقه فوقها بعده بعدها جنبه here below under above after")
# He changes what is there already.
_CLEARS = _f("امسح امسحي امسحه امسحها امسحلي مسح فضي فضيه فضيها clear erase wipe")
_CHANGES = _f("عدل عدلي بدل بدله غير غيره صحح صلح استبدل replace edit fix correct change") | _CLEARS
_IN_IT = _f("فيها فيه عليها عليه داخلها داخله")
_FILE = _f("ملف الملف ملفي مستند المستند مستندي وثيقه الوثيقه file document")
_NEW = _f("جديد جديده فاضي فاضيه فارغ فارغه new blank empty")
# Steps on the page he is looking at.
_ON_THE_PAGE = _f(
    "اضغط اضغطي اختر اختار اختاري حدد حط عبي عب دخل انزل اطلع الصفحه صفحه press click choose select fill set page"
)

# A program whose window is a page to write on, by the name Windows gives it.
_WRITER = re.compile(r"\b(?:notepad|wordpad|winword|word)\b|المفكرة", re.IGNORECASE)


def writer(app: str | None) -> bool:
    return bool(app and _WRITER.search(app))


def _plain(word: str) -> str:
    """Without the "and" that is written onto the next word."""
    return word[1:] if len(word) > 3 and word[0] == "و" else word


def _said(text: str) -> tuple[list[str], int | None]:
    """The words of a request, and which of them is "write"."""
    words = clean(text).folded
    return words, next((i for i, w in enumerate(words) if named._WRITE.match(w)), None)


def new_page(text: str) -> bool:
    """Does "write ..." ask for a page of its own? What he wants written is
    not read as an order, but for the words next to the verb and the last."""
    words, at = _said(text)
    if at is None:
        return False
    before = {_plain(w) for w in words[:at]}
    near = set(words[at + 1 : at + 3])
    if before & (_GOES_ON | _HERE | _CHANGES) or near & (_GOES_ON | _HERE) or set(words[-1:]) & _HERE:
        return False
    if (before | near) & _NEW:
        return True
    if (before | set(words[at + 1 : at + 4])) & _FILE:
        return False  # a file he has
    return not near & _IN_IT or bool(before & catalog.OPEN_VERBS)


def clears_and_writes(text: str) -> bool:
    """ "Clear what is written and write ...": one wish in two steps. Never a
    request that names files: a delete of those is asked about by itself."""
    words, at = _said(text)
    before = [_plain(w) for w in words[:at]] if at else []
    return bool(set(before) & _CLEARS) and not set(before) & (named.FILE_WORDS | _FILE)


def on_this_page(text: str) -> bool:
    """A step on the web page in front, and no other page is asked for."""
    words = {_plain(w) for w in clean(text).folded}
    if words & (catalog.OPEN_VERBS | _NEW | _f("ابحث ابحثلي بحث دور تبويب تاب موقع search google tab site website")):
        return False
    return bool(words & (_GOES_ON | _HERE | _ON_THE_PAGE))
