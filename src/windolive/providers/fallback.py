"""A planner that does not stop at one model: when its model is retired, or
stays rate-limited or overloaded, before it said anything, the next model of
the same company takes over for the rest of the run."""

from __future__ import annotations

import re
import sys
import time
from collections.abc import AsyncIterator, Awaitable, Callable, Sequence
from typing import Any

from ..commands import coordinate_space
from ..redact import error_text
from .base import Frame, Message, Provider, ProviderError, ToolSpec, blip_delay

# 404: the model is gone. 429 / 5xx / overloaded / a timeout or dropped
# connection: busy. Either way the next model of the same company takes
# over at once, so one busy model never stops the task. A wrong key
# (401/403) or an empty balance (402) is the person's to fix, and another
# model would fail the same way.
_GONE = re.compile(r"^HTTP 404 from ")
_BUSY = re.compile(r"^HTTP (408|429|5\d\d) from |overloaded|RESOURCE_EXHAUSTED|UNAVAILABLE", re.IGNORECASE)

# After a switch, the chosen model gets another chance this many seconds later.
RETRY_FIRST_AFTER_S = 300.0


def should_move_on(exc: Exception) -> bool:
    if isinstance(exc, ProviderError) and (_GONE.search(str(exc)) or _BUSY.search(str(exc))):
        return True
    return blip_delay(exc) is not None


def _why(exc: Exception) -> str:
    """gone, limit (too many requests, or the free daily limit) or busy."""
    text = str(exc)
    if _GONE.search(text):
        return "gone"
    return "limit" if text.startswith("HTTP 429") or "RESOURCE_EXHAUSTED" in text else "busy"


def note(text: str) -> None:
    """A line for the app's log (the app copies the brain's stderr)."""
    print(f"planner: {text}", file=sys.stderr, flush=True)


class FallbackProvider:
    def __init__(
        self,
        first: str,
        backups: Sequence[str],
        make: Callable[[str], Provider],
        clock: Callable[[], float] = time.monotonic,
    ):
        self._specs = [first, *backups]
        self._make = make
        self._clock = clock
        self._at = 0
        self._switched_at: float | None = None
        self._first = make(first)
        self._current = self._first
        # The brain reads the coordinate space once: a backup must use the same.
        self._space = coordinate_space(self._current)
        # Told once per switch: (model that failed, the one that took over,
        # why). The person chose the first one; a smaller one makes more
        # mistakes, and without a word they blame the app.
        self.on_switch: Callable[[str, str, str], Awaitable[None]] | None = None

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
                note(f"backup {self._specs[self._at]} unavailable: {exc}")
                continue
            if coordinate_space(p) == self._space:
                return p
        return None

    def _back_to_first(self) -> None:
        self._current, self._at, self._switched_at = self._first, 0, None

    async def stream(
        self,
        messages: list[Message],
        *,
        images: Sequence[Frame] = (),
        tools: Sequence[ToolSpec] = (),
        max_tokens: int = 800,
    ) -> AsyncIterator[str]:
        if self._switched_at is not None and self._clock() - self._switched_at >= RETRY_FIRST_AFTER_S:
            note(f"trying {self._first.name} again")
            self._back_to_first()
        while True:
            said = False
            try:
                async for text in self._current.stream(messages, images=images, tools=tools, max_tokens=max_tokens):
                    said = True
                    yield text
                return
            except Exception as exc:
                if said or not should_move_on(exc):
                    raise
                failed = self._current.name
                nxt = self._next()
                if nxt is None:
                    # Every model of the company failed this turn: the brain
                    # retries the turn once, from the chosen model again.
                    if len(self._specs) > 1:
                        note(f"{failed} failed too ({error_text(exc, limit=160)}); no other model left")
                        self._back_to_first()
                    raise
                note(f"{failed} failed ({error_text(exc, limit=160)}); switching to {nxt.name}")
                self._current, self._switched_at = nxt, self._clock()
                if self.on_switch is not None:
                    await self.on_switch(failed, nxt.name, _why(exc))
