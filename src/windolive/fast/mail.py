"""A new message, written and never sent.

"ادخل على الجيميل واكتب رسالة إلى sami@example.com ومحتواها نتقابل بكرة"
opens the compose page with the address and the text filled in. The person
reads it and presses Send themselves: Windolive never sends.

On 0.9.11 this request went to the model, which pressed a numbered button
that had moved (`stale_target`) and then opened another browser profile.

Only a request that holds one written address is taken: who a name is, is
never guessed.
"""

from __future__ import annotations

import re
from urllib.parse import quote

from ..commands import MAX_LINK_CHARS
from .text import fold, words

_ADDRESS = re.compile(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+")
_GMAIL = frozenset(fold(w) for w in "جيميل الجيميل gmail".split())
_WRITE = frozenset(
    fold(w)
    for w in "اكتب اكتبي واكتب واكتبي ارسل ارسلي وارسل ابعث وابعث ابعت وابعت جهز وجهز write send compose".split()
)
_MESSAGE = frozenset(fold(w) for w in "رساله الرساله ايميل الايميل ايميلا بريد البريد message email mail".split())
_OTHER = frozenset(
    fold(w)
    for w in (
        "ادخل ادخلي افتح افتحي روح روحي على علي ع في من و الى الي ل لي جديده جديد لو سمحت ممكن "
        "open go to in on the a an new and please"
    ).split()
)
# What opens the text of the message.
_BODY = re.compile(
    r"^[\s،,.:؛]*(?:و\s*)?(?:محتواها|ومحتواها|محتواه|المحتوى|نصها|ونصها|النص|اكتب فيها|واكتب فيها|قل فيها|وقل فيها|"
    r"قول فيها|وقول فيها|فيها|وفيها|saying|that says|with the text|and say|body)\s*[:،,]?\s*",
    re.I,
)
COMPOSE = "https://mail.google.com/mail/?view=cm&fs=1"


def is_compose(link: str) -> bool:
    """A link `compose` made: its text is the person's, as typed text is."""
    return link.lower().startswith(("mailto:", COMPOSE))


def compose(text: str) -> tuple[str, str, bool] | None:
    """(link, address, in Gmail) for a request to write a message to one
    written address; None for anything else."""
    found = _ADDRESS.findall(text)
    if len(found) != 1:
        return None
    address = found[0]
    head, _, tail = text.partition(address)
    said = [fold(w) for w in words(head)]
    if not said or not set(said) <= _GMAIL | _WRITE | _MESSAGE | _OTHER:
        return None
    if not set(said) & _WRITE or not set(said) & (_MESSAGE | _GMAIL):
        return None
    body = ""
    if tail.strip(" .،,؟?!"):
        if (m := _BODY.match(tail)) is None:
            return None  # words after the address that are not the message: the planner's
        body = tail[m.end() :].strip()
    gmail = bool(set(said) & _GMAIL)
    if gmail:
        link = f"{COMPOSE}&to={quote(address, safe='')}" + (f"&body={quote(body, safe='')}" if body else "")
    else:
        link = f"mailto:{quote(address, safe='@')}" + (f"?body={quote(body, safe='')}" if body else "")
    return (link, address, gmail) if len(link) <= MAX_LINK_CHARS else None
