"""Monotonic session clock and the six per-action clocks.

The six clocks for one action (all milliseconds):

  observation   frame captured -> request sent (age of the newest frame the
                model sees, includes encode time)
  transport     request sent -> response headers received
  inference     response headers -> first token of this command's line
                (for the first command of a turn this is time to first token)
  dispatch      line complete -> OS event posted (or mapped, in dry-run);
                includes the safety gate and any risk decision
  app_response  event posted -> first changed frame after it (screen reacted)
  feedback      that changed frame -> next planner request that includes it

`line_ms` (first token of the line -> newline) is also recorded because it
shows how long the model took to write the command itself.
"""

from __future__ import annotations

import time
from dataclasses import asdict, dataclass, field
from datetime import datetime

CLOCKS = ("observation", "transport", "inference", "dispatch", "app_response", "feedback")


def local_now() -> str:
    """The day and time on this computer, for a model that is asked about
    "today" or "in an hour" (0.9.17: the voice gave the hour of another time
    zone). English names whatever the PC's language."""
    now = datetime.now()
    day = ("Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday")[now.weekday()]
    return f"{day} {now:%Y-%m-%d %H:%M}"


_DAYS = ("الاثنين", "الثلاثاء", "الأربعاء", "الخميس", "الجمعة", "السبت", "الأحد")
_MONTHS = (
    "يناير فبراير مارس أبريل مايو يونيو يوليو أغسطس سبتمبر أكتوبر نوفمبر ديسمبر".split(),
    "January February March April May June July August September October November December".split(),
)


def spoken_time(when: datetime, ar: bool, now: datetime | None = None) -> str:
    """A time as a person says it: 13:02:56 is "1:02 ظهراً"; with its day
    when that is not today, and its year when that is not this one."""
    now = now or datetime.now()
    h = when.hour
    if ar:
        part = "صباحاً" if h < 12 else "ظهراً" if h < 15 else "عصراً" if h < 18 else "مساءً"
    else:
        part = "AM" if h < 12 else "PM"
    clock = f"{h % 12 or 12}:{when.minute:02d} {part}"
    days = (now.date() - when.date()).days
    if days == 0:
        return clock
    if days == 1:
        return f"{'أمس' if ar else 'yesterday'} {clock}"
    day = f"{when.day} {_MONTHS[0 if ar else 1][when.month - 1]}"
    if when.year != now.year:
        day += f" {when.year}"
    if 0 < days < 7:
        day = f"{_DAYS[when.weekday()]} {day}" if ar else f"{when:%A} {day}"
    return f"{day}، {clock}" if ar else f"{day}, {clock}"


class SessionClock:
    """Seconds since session start on the monotonic clock."""

    def __init__(self) -> None:
        self.t0_mono = time.monotonic()
        self.t0_wall = time.time()

    def now(self) -> float:
        return time.monotonic() - self.t0_mono

    def from_mono(self, mono: float) -> float:
        return mono - self.t0_mono

    def wall(self, t: float) -> float:
        return self.t0_wall + t


def ms(a: float | None, b: float | None) -> float | None:
    if a is None or b is None:
        return None
    return round((b - a) * 1000.0, 1)


@dataclass
class ActionTiming:
    """Session-clock marks (seconds) for one command. Derived ms via clocks()."""

    turn: int
    index: int
    command: str
    frame_t: float | None = None
    request_t: float | None = None
    headers_t: float | None = None
    line_start_t: float | None = None
    line_done_t: float | None = None
    dispatched_t: float | None = None
    app_response_t: float | None = None
    feedback_t: float | None = None
    extra: dict = field(default_factory=dict)

    def clocks(self) -> dict[str, float | None]:
        headers = self.headers_t if self.headers_t is not None else self.request_t
        return {
            "observation": ms(self.frame_t, self.request_t),
            "transport": ms(self.request_t, self.headers_t),
            "inference": ms(headers, self.line_start_t),
            "dispatch": ms(self.line_done_t, self.dispatched_t),
            "app_response": ms(self.dispatched_t, self.app_response_t),
            "feedback": ms(self.app_response_t, self.feedback_t),
            "line": ms(self.line_start_t, self.line_done_t),
            "total": ms(self.frame_t, self.dispatched_t),
        }

    def format(self) -> str:
        c = self.clocks()

        def f(name: str, short: str) -> str:
            v = c[name]
            return f"{short}={'-' if v is None else f'{v:.0f}'}"

        return (
            " ".join(
                [
                    f("observation", "obs"),
                    f("transport", "net"),
                    f("inference", "inf"),
                    f("line", "line"),
                    f("dispatch", "disp"),
                    f("app_response", "app"),
                    f("feedback", "fb"),
                    f("total", "total"),
                ]
            )
            + " ms"
        )

    def to_dict(self) -> dict:
        d = asdict(self)
        d["clocks"] = self.clocks()
        return d
