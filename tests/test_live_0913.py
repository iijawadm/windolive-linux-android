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


# ------------------------------------------------------------- notepad, save


@pytest.mark.parametrize(
    ("said", "lines"),
    [
        (
            "احفظي المفكرة باسم سامي داخل مجلد التجربة المفتوح",
            ['window save_as "Files/التجربة/سامي"'],
        ),
        ("احفظ الملف باسم سامي جوا مجلد التجربة", ['window save_as "Files/التجربة/سامي"']),
        # Many people call a folder "ملف"; where a file is saved it can only be one.
        ("احفظ الملف باسم سامي في ملف التجربة", ['window save_as "Files/التجربة/سامي"']),
        (
            "افتحي مفكرة جديدة واكتبي عليها سامي الأحمد واحفظي ملف المفكرة باسم سامي جوا ملف التجربة",
            [
                'open "Notepad"',
                "press control+n",
                'type "سامي الأحمد"',
                'window save_as "Files/التجربة/سامي"',
            ],
        ),
        (
            "افتح المفكرة واكتب مرحبا واحفظ الملف باسم سامي في مجلد التجربة",
            ['open "Notepad"', "press control+n", 'type "مرحبا"', 'window save_as "Files/التجربة/سامي"'],
        ),
    ],
)
def test_a_note_is_written_and_saved_by_name_without_the_model(said, lines):
    """The model typed the folder into the name field, Windows said the path
    does not exist, and "saved" was said three times."""
    from windolive import fast

    plan, why = fast.plan(said, platform="windows", phrases=None, front_app=None, last=None)
    assert plan is not None, why
    assert [x for x in plan.lines if not x.startswith("wait ")] == lines


@pytest.mark.parametrize(
    "said",
    [
        "افتحي مفكرة جديدة واكتبي عليها سامي واحفظي ملف المفكرة جوا مجلد التجربة",  # no name: never made up
        "افتح المفكرة واكتب قصيدة عن البحر واحفظها باسم بحر في المستندات",  # the words have to be written first
        "افتح كروم واكتب مرحبا",  # where in Chrome? look first
        "احفظ الملف باسم سامي في ملف pdf",  # a kind of file, not a folder
    ],
)
def test_what_cannot_be_known_is_left_to_a_look_at_the_screen(said):
    from windolive import fast

    plan, _ = fast.plan(said, platform="windows", phrases=None, front_app=None, last=None)
    assert plan is None


def test_the_reason_a_save_failed_is_the_programs_own_words():
    from windolive.fast import speak

    error = "save_asks: the file is not there; the program says: المسار غير موجود. تحقق من المسار"
    assert "المسار غير موجود" in speak.why(error, "", True)
    assert "the program says" in speak.why(error, "", False)
    plain = "save_asks: the file is not there yet; the program may be asking something"
    assert speak.why(plain, "", True) == "الملف لسه ما ظهر هناك، شوف إذا البرنامج يسألك عن شي"


def test_a_press_that_changed_the_screen_does_not_prove_a_save(monkeypatch):
    """Save was pressed, the screen changed (to "the path does not exist"),
    and that change was taken as proof. Where a file is saved the model has
    to look at the result."""
    import test_fast_flow as flow
    import test_live_0910 as before
    from test_instant import frame, send
    from test_numbers import button, ready

    real_ack = flow.ack

    async def ack(ws, c, **kw):
        await real_ack(ws, c, **kw)
        if c["line"] == "press #1":
            await ws.send(frame(seq=40, color="red", ts=9.0))  # something came up
            await send(ws, "media.frame.meta", seq=40, display=7)

    monkeypatch.setattr(flow, "ack", ack)

    async def script(pc):
        ready(pc, button("Save", 10))
        await pc.ask("احفظي ملف المفكرة داخل مجلد التجربة مباشرة", wait=20)

    built = before.play(
        monkeypatch,
        script,
        planner=['press #1\ndone "تم حفظ الملف"\n', 'say "الملف ما انحفظ"\n', 'done "ok"\n'],
        decider="local",
    )
    assert len(built) >= 2 and "Find on it the thing that proves" in str(built[1])
