"""Numbers as a page wrote them, and as a line repeats them.

A model that reads a price or a time off the picture gets digits wrong, and
the answer sounds as sure as a right one (0.9.17 live test). The text of the
page is exact, so a number that is said or written down is compared with it.
"""

from __future__ import annotations

import re

_LATIN = str.maketrans("٠١٢٣٤٥٦٧٨٩۰۱۲۳۴۵۶۷۸۹٫", "01234567890123456789.")
_NUMBER = re.compile(r"\d+(?:[,٬]\d{3})*(?:\.\d+)?")


def numbers(text: str) -> set[str]:
    """Every number in `text`: Latin digits, no thousands separators, no
    zeros that change nothing ("07" is 7, "1,250.00" is 1250)."""
    out = set()
    for m in _NUMBER.findall(text.translate(_LATIN)):
        whole, _, part = m.replace(",", "").replace("٬", "").partition(".")
        part = part.rstrip("0")
        out.add((whole.lstrip("0") or "0") + (f".{part}" if part else ""))
    return out


def unread(text: str, known: set[str]) -> list[str]:
    """The numbers of two digits or more in `text` that `known` lacks. A
    price said without its fraction is the page's price."""
    whole = known | {n.partition(".")[0] for n in known}
    return sorted(n for n in numbers(text) if len(n) >= 2 and n not in whole)
