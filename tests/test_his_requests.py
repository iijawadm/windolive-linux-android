"""His own requests, as he said them, with every version.

Each line here is a request the owner made on his own laptop and marked "ما
فهمني", or one a live test found wrong (project notes: live-test-0.9.7 to
0.9.10). A bug fixed once cannot come back unnoticed: the request, and the
command lines the brain must hand to the app for it, without any model.
`None`: it must NOT run as a direct command (the model plans it, with the
words as they were said).
"""

import asyncio

import pytest
from test_fast_flow import play

DIRECT = [
    # 0.9.10, marked by him.
    ("اعلي السطوع", ["window brighter"]),
    ("نقصي السطوع إلى 10%", ['window brightness "10"']),
    ("افتح تطبيق ويندو لايف", ["window settings"]),
    ("افتح لوحة التحكم", ['open "Control Panel"']),
    ("شغل البلوتوث", ["window bluetooth_on"]),
    ("قفل تطبيق ChatGPT", ['window close "ChatGPT"']),
    ("افتح المفكرة المفتوحة حالياً", ['window front "Notepad"']),
    ("ممكن تخفي أيقونات سطح المكتب؟", ["window hide_icons"]),
    ("إظهار أيقونات سطح المكتب", ["window show_icons"]),
    ("الآن أظهر أيقونات", ["window show_icons"]),
    # 0.9.7 to 0.9.9 live tests.
    ("افتح التنزيلات", ['open "Downloads"']),
    ("افتح الاوتلوك", ['open "Outlook"']),
    ("ابحث في ايدج عن الطقس", ['open "Edge search الطقس"']),
    ("افتح مايكروسوفت ستور وابحث عن واتساب", ['open "Microsoft Store search واتساب"']),
    ("خلي الصوت 30", ['window volume "30"']),
    ("نزلي السطوع", ["window dimmer"]),
    ("سجل الشاشة", ["window record_start"]),
    ("قفل برنامج الرسام", ['window close "Paint"']),
    ("افتح المفكرة واكتبي مرحبا", ['open "Notepad"', "press control+n", 'type "مرحبا"']),
]

# Never a direct command: a negation, a question about the screen, a job
# that needs eyes. The model gets the words as they were said.
PLANNED = [
    "لا تفتح كروم، افتح فايرفوكس",
    "اكتب مصطفى بالقلم في برنامج الرسام",
    "أكمل رسم الشجرة في برنامج الرسام بشكل أوضح",
    "اختر عدم الحفظ لقفل برنامج الرسام",
]


@pytest.mark.parametrize(("said", "lines"), DIRECT, ids=[s for s, _ in DIRECT])
def test_his_request_runs_directly_and_exactly(monkeypatch, said, lines):
    async def script(pc):
        assert await pc.ask(said) == lines
        assert not pc.problems

    play(monkeypatch, script)


@pytest.mark.parametrize("said", PLANNED, ids=PLANNED)
def test_his_request_is_left_to_the_planner(monkeypatch, said):
    async def script(pc):
        ran = await pc.ask(said, wait=20)
        assert ran == [], ran

    play(monkeypatch, script, planner='done "ok"\n', decider="local")


def test_the_timed_request_runs_its_second_half_later(monkeypatch):
    """«شغل البلوتوث، وخليه شغال لمدة دقيقتين، ثم قفله»: on now, off on a
    timer; 0.9.10 turned it off three seconds later and said two minutes."""

    async def script(pc):
        assert await pc.ask("شغل البلوتوث، وخليه شغال لمدة دقيقتين، ثم قفله") == ["window bluetooth_on"]
        (timer, plan, _), *_ = pc.s._later
        assert plan.lines == ("window bluetooth_off",)
        left = timer.when() - asyncio.get_running_loop().time()
        assert 115 <= left <= 120, left

    play(monkeypatch, script)


def test_stop_and_undo_are_never_queued_or_planned(monkeypatch):
    async def script(pc):
        await pc.ask("افتح التنزيلات")
        assert pc.s.plain_done, "a direct command that ran is answered with a word, not a sentence"
        assert await pc.ask("تراجع") == ['window minimize "Downloads"']

    play(monkeypatch, script)
