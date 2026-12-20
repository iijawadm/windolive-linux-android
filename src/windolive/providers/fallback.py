"""A planner that does not stop at one model: when its model is retired, or
stays rate-limited or overloaded, before it said anything, the next model of
the same company takes over for the rest of the run."""

from __future__ import annotations

import logging
import re
from collections.abc import AsyncIterator, Callable, Sequence
from typing import Any

from ..commands import coordinate_space
from .base import Frame, Message, Provider, ProviderError, ToolSpec

log = logging.getLogger(__name__)

# 404: the model is gone, switch now. 429 / 5xx / overloaded: busy; the
# brain retries a blip once, so a second failure in a row switches. A wrong
# key (401/403) or an empty balance (402) is the person's to fix, and another
# model would fail the same way.
_GONE = re.compile(r"^HTTP 404 from ")
_BUSY = re.compile(r"^HTTP (408|429|5\d\d) from |overloaded|RESOURCE_EXHAUSTED|UNAVAILABLE", re.IGNORECASE)


def should_move_on(exc: Exception) -> bool:
    return isinstance(exc, ProviderError) and bool(_GONE.search(str(exc)) or _BUSY.search(str(exc)))


class FallbackProvider:
    def __init__(self, first: str, backups: Sequence[str], make: Callable[[str], Provider]):
        self._specs = [first, *backups]
        self._make = make
        self._at = 0
        self._busy = 0
        self._current = make(first)
        # The brain reads the coordinate space once: a backup must use the same.
        self._space = coordinate_space(self._current)

    @property
    def name(self) -> str:
        return self._current.name

    def __getattr__(self, attr: str) -> Any:
        return getattr(self._current, attr)

    def _next(self) -> Provider | None:
        while self._at + 1 < len(self._specs):
            self._at += 1
            try:
                p = self._make(self._specs[self._at])
            except Exception as exc:  # noqa: BLE001 - no key, unknown vendor: try the next
                log.warning("fallback %s unavailable: %s", self._specs[self._at], exc)
                continue
            if coordinate_space(p) == self._space:
                return p
        return None

    async def stream(
        self,
        messages: list[Message],
        *,
        images: Sequence[Frame] = (),
        tools: Sequence[ToolSpec] = (),
        max_tokens: int = 800,
    ) -> AsyncIterator[str]:
        while True:
            said = False
            try:
                async for text in self._current.stream(messages, images=images, tools=tools, max_tokens=max_tokens):
                    said = True
                    yield text
                self._busy = 0
                return
            except Exception as exc:
                if said or not should_move_on(exc):
                    raise
                gone = bool(_GONE.search(str(exc)))
                self._busy = 0 if gone else self._busy + 1
                if not gone and self._busy < 2:
                    raise  # the brain retries a blip once on the same model
                nxt = self._next()
                if nxt is None:
                    raise
                log.warning("planner %s failed (%s); using %s", self._current.name, exc, nxt.name)
                self._current, self._busy = nxt, 0
