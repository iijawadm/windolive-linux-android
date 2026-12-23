"""A new message, written and never sent.

"ادخل على الجيميل واكتب رسالة إلى sami@example.com ومحتواها نتقابل بكرة" and
"اكتب جيميل جديد عنوانه تجربة ونصه مرحبا" open Gmail's compose page with the
address, the subject and the text filled in. The person reads it and presses
Send themselves: Windolive never sends.

On 0.9.11 the first went to the model, which pressed a numbered button that
had moved (`stale_target`). On 0.9.12 the second did: the model pressed
Compose twice, wrote the subject into "To" and the text into the subject,
pressed Enter and said the message was sent.

Who a name is, is never guessed: only an address that is written out is
filled in. A text that has to be made up first ("... عن خطوات المشروع") is the
planner's.
"""

from __future__ import annotations

import re
from urllib.parse import quote

from ..commands import MAX_LINK_CHARS
from .text import fold

_EDGES = ' .،,؟?!:؛"«»'
_ADDRESS = re.compile(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+")


def _f(said: str) -> frozenset[str]:
    return frozenset(fold(w) for w in said.split())


_GMAIL = _f("جيميل الجيميل gmail")
_WRITE = _f("اكتب اكتبي واكتب واكتبي ارسل ارسلي وارسل ابعث وابعث ابعت وابعت جهز وجهز سوي انشئ write send compose")
_MESSAGE = _f("رساله الرساله ايميل الايميل ايميلا بريد البريد message email mail")
_OTHER = _f(
    "ادخل ادخلي افتح افتحي روح روحي على علي ع في من و الى الي ل لي جديده جديد لو سمحت ممكن "
    "open go to in on the a an new and please"
)
_TO = _f("الى الي ل to")
MAX_NAME_WORDS = 4  # "إلى سامي الأحمد sami@example.com": the name is not used, the address is
# What opens the subject, and what opens the text. A marker of two words
# ("اكتب فيها") is written with its space.
_SUBJECT = _f("عنوانه عنوانها بعنوان العنوان موضوعه موضوعها بموضوع الموضوع subject titled")
_BODY = _f("محتواها محتواه المحتوي نصها نصه النص نص فيها saying body")
_BODY_2 = {(fold(a), fold(b)) for a in "اكتب اكتبي قل قول قولي".split() for b in "فيها فيه له لها".split()} | {
    ("that", "says"),
    ("and", "say"),
    ("with", "text"),
}
# The text has to be thought up: not these words themselves.
_MADE_UP = _f("عن حول بخصوص قائمه قصيده قصه مقال ملخص تلخيص اقتراح افتراضي افتراضيه about list poem story summary")
_FILL = _f("هو هي is")
# A second job after the text ("... وبعدين أرسلها"): the planner's, and the
# send is asked about there.
_THEN = _f("وبعدين بعدين ثم وارسلها وارسله وارسل ارسلها ارسله وابعثها وابعتها then")
COMPOSE = "https://mail.google.com/mail/?view=cm&fs=1"


def is_compose(link: str) -> bool:
    """A link `compose` made: its text is the person's, as typed text is."""
    return link.lower().startswith(("mailto:", COMPOSE))


def _marker(f: list[str], i: int) -> tuple[str, int] | None:
    """("subject" | "body", how many words) of the marker at word i."""
    word = f[i].removeprefix("و") if len(f[i]) > 2 else f[i]
    if i + 1 < len(f) and ((word, f[i + 1]) in _BODY_2 or (f[i], f[i + 1]) in _BODY_2):
        return "body", 2
    if word in _SUBJECT:
        return "subject", 1
    if word in _BODY:
        return "body", 1
    return None


def compose(text: str) -> tuple[str, str, bool] | None:
    """(link, address or "", in Gmail) for a request to write a message:
    to one written address, with a subject, with a text, or several of them.
    None for anything else."""
    found = _ADDRESS.findall(text)
    if len(found) > 1 or set(fold(w) for w in text.split()) & _THEN:
        return None
    address = found[0] if found else ""
    said = [w for w in text.split() if w.strip(_EDGES)]  # as it was said: the text keeps its marks
    raw = [w.strip(_EDGES) for w in said]
    f = [w if w == address else fold(w) for w in raw]
    at = f.index(address) if address in f else None
    if address and at is None:
        return None  # the address is glued to other letters
    first = next((i for i in range(len(f)) if i != at and _marker(f, i)), len(f))
    head = f[: min(first, at if at is not None else first)]
    if at is not None and at > first:
        return None  # "... نصها كذا وأرسلها إلى ...": the planner's
    if at is not None:
        # "إلى سامي الأحمد sami@example.com": a few words of a name before it.
        to = max((i for i, x in enumerate(head) if x in _TO), default=None)
        if to is not None and 0 < len(head) - to - 1 <= MAX_NAME_WORDS:
            head = head[: to + 1]
    if not head or not set(head) <= _GMAIL | _WRITE | _MESSAGE | _OTHER:
        return None
    if not set(head) & _WRITE or not set(head) & (_MESSAGE | _GMAIL):
        return None
    fields = {"subject": "", "body": ""}
    i = (at + 1) if at is not None else first
    if i < len(f) and _marker(f, i) is None:
        return None  # words after the address that are not the message: the planner's
    while i < len(f):
        kind, n = _marker(f, i)
        i += n
        while i < len(f) and f[i] in _FILL:
            i += 1
        # The subject ends where the text begins; the text runs to the end,
        # or to a "وعنوانها" after it.
        end = next(
            (
                k
                for k in range(i + 1, len(f))
                if (m := _marker(f, k)) and m[0] != kind and (kind == "subject" or f[k].startswith("و"))
            ),
            len(f),
        )
        if fields[kind] or end == i:
            return None
        if kind == "body" and set(f[i:end]) & _MADE_UP:
            return None
        fields[kind] = " ".join(said[i:end]).strip(' "«»' if kind == "body" else _EDGES)
        i = end
    if not (address or fields["subject"] or fields["body"]):
        return None  # a plain "new email" is the catalogue's
    link = COMPOSE + "".join(
        f"&{key}={quote(value, safe='')}"
        for key, value in (("to", address), ("su", fields["subject"]), ("body", fields["body"]))
        if value
    )
    return (link, address, True) if len(link) <= MAX_LINK_CHARS else None
