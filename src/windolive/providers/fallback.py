"""A planner that never stops at one model: when its model is retired,
rate-limited or overloaded before it said anything, the next model of the
same company takes over for the rest of the run."""

from __future__ import annotations

import logging
import re
from collections.abc import AsyncIterator, Callable, Sequence
from typing import Any

from .base import Frame, Message, Provider, ProviderError, ToolSpec

log = logging.getLogger(__name__)

# 404: model gone. 429: rate limit or daily quota. 5xx / overloaded: the
# service is busy. A wrong key (401/403) or an empty balance (402) is the
# person's to fix, and another model would fail the same way.
_MOVE_ON = re.compile(r"^HTTP (404|408|429|5\d\d) from |overloaded|RESOURCE_EXHAUSTED|UNAVAILABLE", re.IGNORECASE)


def should_move_on(exc: Exception) -> bool:
    return isinstance(exc, ProviderError) and bool(_MOVE_ON.search(str(exc)))


class FallbackProvider:
    def __init__(self, first: str, backups: Sequence[str], make: Callable[[str], Provider]):
        self._specs = [first, *backups]
        self._make = make
        self._at = 0
        self._current = make(first)

    @property
    def name(self) -> str:
        return self._current.name

    def __getattr__(self, attr: str) -> Any:
        return getattr(self._current, attr)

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
                return
            except Exception as exc:
                if said or not should_move_on(exc) or self._at + 1 >= len(self._specs):
                    raise
                nxt = None
                while self._at + 1 < len(self._specs):
                    self._at += 1
                    try:
                        nxt = self._make(self._specs[self._at])
                        break
                    except Exception as make_exc:  # noqa: BLE001 - no key, unknown vendor: try the next
                        log.warning("fallback %s unavailable: %s", self._specs[self._at], make_exc)
                if nxt is None:
                    raise
                log.warning("planner %s failed (%s); using %s", self._current.name, exc, nxt.name)
                self._current = nxt
