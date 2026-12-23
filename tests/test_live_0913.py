"""0.9.13 on a real laptop, 23 Dec 2026: one test per finding."""

from __future__ import annotations

import pytest
from test_live_0912 import play

from windolive.fast import mail
from windolive.server.session import NOT_SENT_NOTE


@pytest.mark.parametrize(
    "said",
    [
        "أرسل رسالة إلى sami@example.com وقل له إنه في اجتماع بكرة الساعة 7 صباحاً",
        "اكتب جيميل جديد عنوانه تجربة ونص مرحبا",
        "write an email to sami@example.com subject Hello body See you soon",
    ],
)
def test_the_voice_is_told_that_a_new_message_was_opened_and_not_sent(monkeypatch, said):
    """The voice said "تم إرسال الرسالة" three times: the note only said done,
    and the person's own word was "send"."""

    async def script(pc):
        lines = await pc.ask(said)
        assert len(lines) == 1 and mail.COMPOSE in lines[0]
        task = pc.s.tasks.recent(1)[0]
        assert NOT_SENT_NOTE.strip() in str(pc.s.describe(task))
        assert task.id not in pc.s.plain_done, "never the two-word 'done' for a message"

    play(monkeypatch, script)


def test_an_ordinary_command_still_gets_the_short_done(monkeypatch):
    async def script(pc):
        await pc.ask("افتح المفكرة")
        task = pc.s.tasks.recent(1)[0]
        assert "sent" not in str(pc.s.describe(task)) and task.id in pc.s.plain_done

    play(monkeypatch, script)
