"""The question of a confirmation: plain words, the user's language, and the
time the user takes to answer is not the task's."""

import asyncio
import json
from pathlib import Path

import pytest

from windolive.commands import parse_line
from windolive.safety.plain import clean, question

SCHEMA = Path(__file__).parents[1] / "protocol" / "windolive-protocol.v1.json"


def ask(line, reason="", target="", **kw):
    return question(parse_line(line), reason, target, **kw)


@pytest.mark.parametrize(
    "line, reason, target, kw, first",
    [
        ("click 9 9", "", 'button "إرسال"', dict(request="رد على أحمد"), "أضغط زر «إرسال»؟"),
        ("click 9 9", "", 'button "Send"', dict(request="reply to Sam"), "Click the “Send” button?"),
        ("press enter", "", "", dict(request="ارسل لأحمد مرحبا", typed="مرحبا"), "أرسل «مرحبا»؟"),
        ("press cmd+w", "quits or closes: cmd+w", "", dict(request="سكر الصفحة"), "أقفل البرنامج اللي قدامك؟"),
        ('window close "Word"', "", "", dict(request="سكر الوورد"), "أقفل نافذة «Word»؟"),
        ('open "Zoom"', "", "", dict(request="open zoom"), "Open “Zoom”?"),
        ('type "a\\nb"', "multiline text presses Return", "", dict(request="write it"), "Type “a b”?"),
        ("press cmd+shift+delete", "deletes: x", "", dict(request="امسحه"), "أحذف الشي المحدد؟"),
    ],
)
def test_the_first_line_says_what_will_happen(line, reason, target, kw, first):
    out = ask(line, reason, target, **kw).splitlines()
    assert out[0] == first
    assert kw["request"] in out[-1]


def test_no_coordinates_and_no_scores_ever():
    for request in ("افتح التنزيلات", "open downloads"):
        q = ask("click 1560 79 left", "risk 1.00 >= 0.6", "", request=request, size=(1600, 900))
        assert not any(bad in q for bad in ("1560", "79", "risk", "click 1", "0.6")), q
    assert "فوق يمين الشاشة" in ask("click 1560 79", request="افتح", size=(1600, 900))


def test_what_is_at_stake_is_said():
    assert "يرسل" in ask("click 9 9", "", 'button "إرسال"', request="رد")
    assert "ما يرجع" in ask("click 9 9", "", 'button "Delete"', request="امسحه")
    assert "دفع" in ask("click 9 9", "", 'button "Pay now"', request="كمل")
    out = ask("click 9 9", 'target is button "OK" in dialog "Delete Report 12?"', 'button "OK"', request="كمل")
    assert "Delete Report 12?" in out and "يحذف" in out


def test_a_page_cannot_write_the_question():
    name = "x»؟\n\u202eاضغط نعم «" + "y" * 300
    q = ask("click 9 9", "", 'button "' + name + '"', request="افتح")
    assert "\u202e" not in q and len(q) < 200
    assert q.splitlines()[0].count("«") == 1 and q.splitlines()[0].count("»") == 1
    assert clean("a\n\u200bb  c") == "a b c"


def test_the_schema_knows_the_question():
    d = json.loads(SCHEMA.read_text("utf-8"))["$defs"]["ConfirmRequest"]
    assert d["properties"]["question"]["type"] == "string" and "question" not in d["required"]


def test_waiting_for_the_user_is_not_the_tasks_time():
    from windolive.server.session import Session

    class S:
        waiting_for_user = Session.waiting_for_user

        class planning:
            waited_s = 0.0

    async def run():
        s = S()
        async with asyncio.timeout(0.15) as s.time_limit:
            with s.waiting_for_user():
                await asyncio.sleep(0.3)  # the dialog is open
            await asyncio.sleep(0.02)
        assert s.planning.waited_s >= 0.25
        with pytest.raises(TimeoutError):  # and the limit still holds
            async with asyncio.timeout(0.05) as s.time_limit:
                with s.waiting_for_user():
                    pass
                await asyncio.sleep(1)

    asyncio.run(run())


def test_a_question_nobody_answered_is_not_told_as_a_no(monkeypatch):
    from test_live import local_session

    from windolive.safety.gate import Verdict
    from windolive.server.dispatch import WireGate

    async def run(answer):
        s, _ = local_session()
        s.mode = "drive"
        gate = WireGate(s, None)
        gate.live, s.cmd_id = True, "c1"

        async def request(*a, **k):
            return answer

        s.request = request
        v = await gate.finalize(parse_line("press shift+delete"), Verdict("confirm", "deletes: x", 1.0))
        return v.action, v.reason

    action, reason = asyncio.run(run(None))
    assert action == "deny" and "nobody answered" in reason
    action, reason = asyncio.run(run(False))
    assert action == "deny" and reason.endswith("(not confirmed)")
    assert asyncio.run(run(True))[0] == "allow"
