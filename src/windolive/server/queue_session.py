"""Requests that wait their turn.

A request made while another one runs used to be refused ("busy") or, by
voice, to replace the running job. With the `queue` capability it waits:
requests run one after another, in the order they were made, and the app
shows what is next (`queue.updated`).

The rules, in the order `ask` applies them while a job runs:

- "stop" (the word, Esc twice, the user taking the mouse, the "got me
  wrong" button) stops the job and empties the queue: `Session.stop`.
- "undo" stops the running job at once and nothing else. Which older
  command it could mean is a guess while a job runs, and an undo is never
  guessed. What waits stays.
- "forget the rest" empties the queue; the running job goes on.
- The volume and the screen's brightness touch nothing a job uses, so they
  are set at once, beside the job (`_beside`): one native line, sent under
  an id of its own so the job's own commands and acknowledgements are not
  disturbed.
- The same words as the running request, or as one that waits, are not
  added twice.
- Anything else waits.

A job that ends with a question to the user holds the queue for a while:
the next request is probably the answer, and it runs first.

A client without the capability gets the old behaviour, unchanged.
"""

from __future__ import annotations

import asyncio
from collections import deque
from collections.abc import Callable
from dataclasses import dataclass, replace

from .. import fast
from ..audio.utterance import is_stop
from ..commands import Command, parse_line, quote
from .fast_session import arabic

CAPABILITY = "queue"
# Eight requests in hand at most: the one that runs and seven that wait. The
# ninth is refused, and said so.
MAX_WAITING = 7
# How long a question of ours holds the queue for its answer.
ANSWER_S = 30.0
# A level line beside a job: the client runs it after the command it is on.
BESIDE_TIMEOUT_S = 8.0
# Lines that touch nothing a running job uses (commands.LEVEL_ACTIONS and mute).
BESIDE_ACTIONS = frozenset({"volume", "brightness", "brighter", "dimmer", "mute", "unmute"})
TITLE_CHARS = 80


def log(line: str) -> None:
    from .session import log as session_log  # session imports this module

    session_log(line)


_REST = frozenset(
    fast.key_of(p)
    for p in (
        "امسح الطابور",
        "فضي الطابور",
        "الغي الباقي",
        "الغ الباقي",
        "الغي اللي بعده",
        "انسى الباقي",
        "انس الباقي",
        "خلاص الباقي",
        "لا تسوي الباقي",
        "clear the queue",
        "cancel the rest",
        "forget the rest",
        "skip the rest",
    )
)


def clears_rest(text: str) -> bool:
    """Does `text` ask to drop what waits, and nothing else?"""
    return fast.key_of(text) in _REST


def beside(lines) -> bool:
    """True when every line only sets a level: nothing else may run beside a job."""
    if not lines:
        return False
    for line in lines:
        cmd = parse_line(line)
        if not isinstance(cmd, Command) or cmd.verb != "window" or cmd.args.get("action") not in BESIDE_ACTIONS:
            return False
    return True


_ON_FRONT = frozenset({"minimize", "maximize", "close", "restore", "left", "right"})


def _in_front(line: str, front: str | None) -> str:
    """`window close` (the window in front) with that window named, so the
    line still means it later; unchanged when it names one already."""
    if front is None or not line.startswith("window "):
        return line
    action = line.removeprefix("window ").strip()
    return f"window {action} {quote(front)}" if action in _ON_FRONT else line


@dataclass
class Waiting:
    text: str
    user: bool = False
    context: str = ""
    learn: bool | None = None
    pointer: dict | None = None
    # A command kept for later whose time has come: its lines, ready to run.
    plan: object | None = None
    # Told the task it became (`Session.describe`), or why it never started.
    started: Callable[[dict], None] | None = None
    dropped: Callable[[str], None] | None = None


class QueueSession:
    """The queue's half of server.session.Session."""

    def _queue_init(self) -> None:
        self._job = None
        self.waiting: deque[Waiting] = deque()
        self._advancing = False
        self._hold_until: float | None = None
        self._hold_timer = None
        self._job_task = None  # the task the newest job belongs to
        self._beside_n = 0
        self._cleared = 0  # counts every emptying: a request being started then is not
        self._later: list = []  # [timer, plan, words]: commands kept for a time
        self.beside_ids: set[str] = set()
        self._beside_tasks: set = set()

    # Every job of the session is set through here, so the queue moves on
    # when any of them ends: a planner task, a fast command, a reply, an
    # insert or an MCP act.
    @property
    def job(self):
        return self._job

    @job.setter
    def job(self, task) -> None:
        self._job = task
        if task is not None:
            self._job_task = getattr(self, "current", None)
            task.add_done_callback(self._turn_freed)

    def queues(self) -> bool:
        return CAPABILITY in self.capabilities

    def _turn_freed(self, task=None) -> None:
        if task is not None and task is not self._job:
            return  # an older job: the newest one decides
        if not self.waiting:
            return
        if self._job_task is not None and self._job_task in self.asked:
            # It asked the user something: the answer comes first.
            self._hold(ANSWER_S)
            return
        self._advance()

    def _hold(self, seconds: float) -> None:
        loop = asyncio.get_running_loop()
        self._unhold()
        self._hold_until = self.clock.now() + seconds
        self._hold_timer = loop.call_later(seconds, self._held_out)

    def _held_out(self) -> None:
        self._hold_until, self._hold_timer = None, None
        self._advance()

    def _unhold(self) -> None:
        if self._hold_timer is not None:
            self._hold_timer.cancel()
        self._hold_until, self._hold_timer = None, None

    def _advance(self) -> None:
        if self._advancing or not self.waiting or self._hold_until is not None or self.turn_busy():
            return
        self._advancing = True
        task = asyncio.get_running_loop().create_task(self._next())
        self._advance_task = task  # kept: a task nobody holds can be collected

    async def _next(self) -> None:
        try:
            while self.waiting and not self.turn_busy() and self._hold_until is None:
                item, cleared = self.waiting.popleft(), self._cleared
                await self._tell_queue()
                if cleared != self._cleared:
                    # "وقف" landed while this one was being taken: it was
                    # waiting when he said it, so it goes with the rest.
                    self._drop(item, "stopped")
                    continue
                if self.guard_tripped():
                    self._drop(item, "the screen guard stopped the session")
                    continue
                self.request_pointer = item.pointer
                try:
                    if item.plan is not None:
                        t = self._run_plan(item.text, item.plan, None, None, False, False)
                    else:
                        t = await self.start(item.text, user=item.user, context=item.context, learn=item.learn)
                except Exception as exc:  # noqa: BLE001 - one request that cannot start never blocks the rest
                    log(f"queue: a waiting request did not start ({type(exc).__name__})")
                    self._drop(item, str(exc))
                    await self.emit("error", code="queue", message=self._not_started(item.text, exc))
                    continue
                if item.started is not None:
                    item.started(t)
                return  # its end moves the queue on
        finally:
            self._advancing = False

    @staticmethod
    def _not_started(text: str, exc: Exception) -> str:
        said = " ".join(text.split())[:TITLE_CHARS]
        if arabic(text):
            return f"ما قدرت أبدأ «{said}»، فكمّلت باللي بعده."[:300]
        return f"Could not start “{said}” ({str(exc)[:120]}); went on with the next one."[:300]

    @staticmethod
    def _drop(item: Waiting, why: str) -> None:
        if item.dropped is not None:
            item.dropped(why)

    async def _tell_queue(self) -> None:
        if not self.queues():
            return
        nxt = " ".join(self.waiting[0].text.split())[:TITLE_CHARS] if self.waiting else ""
        await self.emit("queue.updated", count=len(self.waiting), next=nxt)

    # ------------------------------------------------------------ for later
    def later_add(self, seconds: float, plan, said: str) -> None:
        """Run `plan` when `seconds` have passed ("بعد دقيقتين"): it takes its
        turn like any request, after whatever is running then."""
        loop = asyncio.get_running_loop()
        entry: list = [None, plan, said]
        entry[0] = loop.call_later(seconds, self._later_due, entry)
        self._later.append(entry)
        log(f"later: one command kept for {seconds:.0f} s ({len(self._later)} kept)")

    def _later_due(self, entry) -> None:
        if entry not in self._later:
            return
        self._later.remove(entry)
        if self.guard_tripped() or len(self.waiting) >= MAX_WAITING:
            log("later: a kept command was dropped (no room, or the screen guard)")
            return
        log("later: a kept command is due")
        self.waiting.append(Waiting(entry[2], plan=entry[1]))
        self._advance()

    def later_count(self) -> int:
        return len(self._later)

    def later_clear(self) -> int:
        """Forget every command kept for later. How many there were."""
        kept, self._later = self._later, []
        for entry in kept:
            entry[0].cancel()
        if kept:
            log(f"later: {len(kept)} kept command(s) dropped")
        return len(kept)

    def clear_queue(self, why: str = "stopped") -> int:
        """Drop everything that waits, and everything kept for later. How
        many there were."""
        self._unhold()
        self._cleared += 1
        later = self.later_clear()
        dropped, self.waiting = list(self.waiting), deque()
        if later and not dropped:
            return later
        for item in dropped:
            self._drop(item, why)
        if dropped:
            log(f"queue: {len(dropped)} waiting request(s) dropped ({why})")
        return len(dropped) + later

    def _same(self, text: str) -> int | None:
        """0 when `text` is the running request, its place when it waits
        already, None when it is new."""
        key = fast.key_of(text)
        if not key:
            return None
        current = self.tasks.get(self.current) if self.current is not None else None
        if current is not None and fast.key_of(current.title) == key:
            return 0
        for i, item in enumerate(self.waiting, 1):
            if fast.key_of(item.text) == key:
                return i
        return None

    async def ask(self, text, *, user=False, context="", learn=None, started=None, dropped=None, wait=True) -> dict:
        """Start `text`, or let it wait its turn. The task as `start` gives
        it, or a dict that says what happened instead: `queued` (its place),
        `beside` (a level set at once), `stopped`, `cleared`.

        wait=False is for the connection's own reader: it cannot wait for
        the app's answer to a level set beside the job, because that answer
        arrives through it. The level is then set in the background."""
        if not self.queues():
            return await self.start(text, user=user, context=context, learn=learn)
        if not text.strip():
            raise ValueError("empty task")
        busy = self.turn_busy()
        if not busy and (not self.waiting or self._hold_until is not None):
            # The turn is free: nothing waits, or we asked and this is the answer.
            self._unhold()
            return await self.start(text, user=user, context=context, learn=learn)
        ar = arabic(text)
        if is_stop(text):
            # Typed, or passed on by the voice: the stop word beats everything.
            # The job ends, what waits is dropped, the app is told to stop.
            n = await self.stop(why="the user said stop")
            say = (
                ("وقفت." if not n else f"وقفت، وشلت {n} من الانتظار.")
                if ar
                else ("Stopped." if not n else f"Stopped, and dropped {n} waiting.")
            )
            await self.emit("say", text=say)
            return {"stopped": True, "cleared": n, "say": say}
        if clears_rest(text):
            n = self.clear_queue("the user said to forget the rest")
            await self._tell_queue()
            say = (
                ("ما فيه شي ينتظر." if not n else f"شلت {n} من الانتظار، واللي شغال يكمّل.")
                if ar
                else ("Nothing was waiting." if not n else f"Dropped {n} waiting; the running one goes on.")
            )
            await self.emit("say", text=say)
            return {"cleared": n, "say": say}
        if busy and fast.undo.bare(text):
            title = self._running_title()
            await self.stop(why="the user said undo while it ran", keep_queue=True)
            say = (f"وقفت «{title}»." if title else "وقفت.") if ar else (f"Stopped “{title}”." if title else "Stopped.")
            await self.emit("say", text=say)
            return {"stopped": True, "say": say}
        if busy and (plan := self._beside_plan(text)) is not None:
            if wait:
                return await self._beside(plan, ar)
            task = asyncio.get_running_loop().create_task(self._beside(plan, ar))
            self._beside_tasks.add(task)
            task.add_done_callback(self._beside_tasks.discard)
            return {"beside": None}
        if (place := self._same(text)) is not None:
            return {"queued": place, "count": len(self.waiting), "same": True}
        if len(self.waiting) >= MAX_WAITING:
            raise ValueError(f"busy: {MAX_WAITING} requests are waiting already")
        item = Waiting(text, user, context, learn, self.request_pointer, started, dropped)
        item.plan = self._meant_now(text)
        self.waiting.append(item)
        log(f"queue: a request waits ({len(self.waiting)} waiting)")
        await self._tell_queue()
        if not busy:
            self._advance()
        return {"queued": len(self.waiting), "count": len(self.waiting)}

    def _meant_now(self, text: str):
        """The plan of a request about "it" ("صغّرها", "سكرها"), fixed while
        the window he means is still the one it is about: by the time its
        turn comes another window is in front. None for every request that
        names what it wants, which is read when its turn comes."""
        if self.mode != "drive" or self.local or not self.fast_windows():
            return None
        front = self.state.get("frontmost_app")
        front = front if isinstance(front, str) and front.strip() else None
        last = self.fast_last()

        def plan(about):
            p, _ = fast.plan(text, platform=self.platform, phrases=self.fast_phrases(), front_app=front, last=about)
            return p

        with_it, alone = plan(last), plan(None)
        if with_it is None or with_it.kind in ("learned", "several") or with_it.scroll:
            return None
        if alone is not None and alone.lines == with_it.lines:
            # Named, or about the window in front: name that window now.
            lines = tuple(_in_front(line, front) for line in with_it.lines)
            return None if lines == with_it.lines else replace(with_it, lines=lines)
        return with_it  # about the last thing done: these lines name it

    def _running_title(self) -> str:
        t = self.tasks.get(self.current) if self.current is not None else None
        return " ".join(t.title.split())[:TITLE_CHARS] if t is not None else ""

    # ------------------------------------------------- a level, beside a job
    def _beside_plan(self, text: str):
        """The plan that sets the volume or the brightness now, while a job
        runs. None when `text` is not such a request, or it cannot be done
        safely beside one: then it waits like any other."""
        if self.mode != "drive" or self.local or not self.fast_windows() or self.frames_held is not None:
            return None
        if self.ring.newest() is None:
            return None
        plan, _ = fast.plan(text, platform=self.platform, phrases=self.fast_phrases(), front_app=None, last=None)
        return plan if plan is not None and beside(plan.lines) else None

    async def _beside(self, plan, ar: bool) -> dict:
        frame = self.ring.newest()
        for line in plan.lines:
            self._beside_n += 1
            cmd_id = f"q_{self._beside_n:012d}"
            self.beside_ids.add(cmd_id)
            try:
                item = dict(cmd_id=cmd_id, line=line, seq=frame.seq, frame_seq=frame.seq, mode=self.mode)
                reply = await self.request(cmd_id, "computer.commands", BESIDE_TIMEOUT_S, cmds=[item])
            finally:
                self.beside_ids.discard(cmd_id)
            if not reply or reply.get("ok") is not True:
                error = str((reply or {}).get("error") or "no acknowledgement")
                log(f"queue: beside the job, not done: {line.split()[1]} ({error.split(':')[0]})")
                say = fast.speak.failed(line, error, "", ar)
                await self.emit("error", code="instant", message=say[:300])
                return {"beside": False, "say": say}
        log(f"queue: beside the job: {plan.label}")
        say = f"تم: {plan.label}." if ar else f"Done: {plan.label}."
        await self.emit("say", text=say)
        return {"beside": True, "say": say}
