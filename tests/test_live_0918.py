"""What went wrong on his PC with 0.9.18 (25 December 2026), one test each."""

import pytest
from test_fast_flow import play

from windolive import fast
from windolive.brain.loop import SAVES
from windolive.commands import parse_line
from windolive.server import broker
from windolive.server.broker import Broker
from windolive.server.job import FAILED, OK, Job

# -------------------------------------------- the text that nobody gave


@pytest.mark.parametrize(
    "said",
    [
        "اكتب",
        "اكتب في المفكرة",
        "اكتب لي في الوورد",
        "افتح المفكرة واكتب",
        "افتح المفكرة واكتب فيها",
        "افتح المفكرة، اكتب فيها",
        "اكتب في ملف جديد",
        "اكتب في المفكرة واحفظ الملف",
        "اكتب هنا",
        "open notepad and write",
        "write in notepad",
    ],
)
def test_a_request_to_write_that_does_not_say_what(said):
    assert fast.lacks_object(said) == "write"


@pytest.mark.parametrize(
    "said",
    [
        "اكتب مرحبا",
        "اكتب في المفكرة مرحبا",
        "اكتب في المفكرة، مرحبا",
        "اكتب في المفكرة: مرحبا",
        "افتح المفكرة واكتب فيها مرحبا",
        "اكتب المفكرة",
        "اكتب في الوورد تقرير عن البحر",
        "اكتب لي فيها شي",
        "انسخ السعر واكتبه",
        "انسخ السعر واكتب في المفكرة",
        "ابحث عن سعر التذكرة واكتب في المفكرة",
        "اكتب «في المفكرة»",
        "افتح المفكرة",
        "سو بحث",
    ],
)
def test_a_request_that_says_what_or_where_it_comes_from(said):
    assert fast.lacks_object(said) is None


@pytest.mark.parametrize(
    "said, orders",
    [
        ("غير اسم الملف إلى تجربة واضغط حفظ", True),
        ("اضغط زر الحفظ", True),
        ("اضغط على الحفظ", True),
        ("احفظ الملف", True),
        ("اكتب مرحبا واحفظه.", True),
        ("press save", True),
        ("اختر عدم الحفظ", False),
        ("اضغط عدم حفظ", False),
        ("سكر المفكرة ولا تحفظ", False),
        ("سكرها بدون حفظ", False),
        ("وين محفظة الصور", False),
        ("don't save", False),
    ],
)
def test_every_order_to_save_is_known_as_one(said, orders):
    assert bool(SAVES.search(said)) is orders


def task(pc):
    return pc.s.tasks.recent(1)[0]


def note(pc):
    return pc.s.tasks.notes(task(pc).id)[-1]


def test_nothing_starts_before_the_text_is_said(monkeypatch):
    """[finding 3] It wrote a greeting of its own and said "تمت الكتابة"."""

    async def script(pc):
        assert await pc.ask("اكتب في المفكرة") == []
        assert pc.said == ["وش أكتب لك؟"]

    play(monkeypatch, script, planner='open "Notepad"\ntype "السلام عليكم"\ndone "تمت الكتابة"\n', decider="local")


def test_the_planner_never_makes_up_the_text(monkeypatch):
    """The planner got the request after all: the code asks, once."""

    async def script(pc):
        pc.s.note_question("افتح كروم", "أي بروفايل؟")
        pc.observed['type "السلام عليكم"'] = {"via": "paste", "typed": "seen"}
        ran = await pc.ask("اكتب في المفكرة", wait=20)
        assert not [x for x in ran if x.startswith("type")]
        assert pc.said == ["وش أكتب لك؟"]
        assert pc.s.jobs.get(task(pc).id).outcome == "asked"
        assert pc.s.open_question[1:4] == ("اكتب في المفكرة", "وش أكتب لك؟", "text")

    play(monkeypatch, script, planner='type "السلام عليكم"\ndone "تمت الكتابة"\n', decider="local")


def test_the_text_may_stand_in_the_request_before_the_question(monkeypatch):
    async def script(pc):
        pc.s.note_question("اكتب مرحبا", "وين أكتبها؟")
        pc.observed['type "مرحبا"'] = {"via": "paste", "typed": "seen"}
        assert 'type "مرحبا"' in await pc.ask("اكتب في المفكرة", wait=20)

    play(monkeypatch, script, planner='type "مرحبا"\ndone "تم"\n', decider="local")


# ------------------------------------------------ a setting nobody spoke of


@pytest.mark.parametrize(
    "line",
    ['window brightness "+10"', "window mute", "press volumeup", 'window volume "50"', "window bluetooth_off"],
)
def test_a_setting_the_request_does_not_name_stays_as_it_is(monkeypatch, line):
    """[31] "إعدادات سطح المكتب" also made the screen brighter."""

    async def script(pc):
        ran = await pc.ask("جهز لي إعدادات سطح المكتب حقتي", wait=20)
        assert line not in ran and task(pc).id in pc.s.unseen

    play(monkeypatch, script, planner=[f'{line}\ndone "تم"\n', 'done "تم"\n'], decider="local")


@pytest.mark.parametrize(
    "said, line",
    [
        ("الشاشة مظلمة مرة ما أشوف زين", 'window brightness "+20"'),
        ("ما أسمع شي من الفيديو هذا", 'window volume "+20"'),
        ("خلي الجهاز صامت لين يخلص الاجتماع", "window mute"),
        ("السماعة ما تشتغل معي شوفها", "window bluetooth_on"),
    ],
)
def test_a_complaint_about_a_setting_names_it(monkeypatch, said, line):
    async def script(pc):
        assert line in await pc.ask(said, wait=20)

    play(monkeypatch, script, planner=f'{line}\ndone "تم"\n', decider="local")


def test_what_names_a_setting():
    from windolive.fast import levels

    assert levels.names(["وطيه", "شوي"], "sound")
    assert not levels.names(["ارفع", "الملف", "على", "الدرايف", "حق", "الشغل"], "sound")
    assert levels.changes(switch="Wi-Fi") == "wifi" and levels.changes(switch="Wide view") is None
    assert levels.changes(action="close") is None and levels.changes(keys=["control", "s"]) is None


# -------------------------------------------------------- the place he said


def test_what_is_made_goes_where_he_said(monkeypatch):
    async def script(pc):
        ran = await pc.ask("سو لي مجلد يناسب صور السفر على سطح المكتب", wait=20)
        assert ran == ['open "Desktop new folder السفر"']

    play(
        monkeypatch,
        script,
        planner=['open "Documents new folder السفر"\n', 'open "Desktop new folder السفر"\ndone "تم"\n'],
        decider="local",
    )


def test_no_place_said_is_left_to_the_planner(monkeypatch):
    async def script(pc):
        assert 'open "Documents new folder السفر"' in await pc.ask("سو لي مجلد يناسب صور السفر حقتي", wait=20)

    play(monkeypatch, script, planner='open "Documents new folder السفر"\ndone "تم"\n', decider="local")


# --------------------------------------------- "done" only for what he asked


def test_a_press_is_not_the_whole_request(monkeypatch):
    from windolive.fast import buttons, clean

    assert buttons.only_a_press(clean("اضغط على موافق").folded)
    assert not buttons.only_a_press(clean("حدد أحدث لقطة").folded)


def test_a_tick_in_the_apps_own_list_is_nothing_done(monkeypatch):
    """[32], and also when a hosted model judged the screen."""

    async def script(pc):
        await pc.ask("كمل الموضوع حق أمس", wait=20)
        assert task(pc).id in pc.s.unseen
        assert note(pc).startswith("ما سويت شي على الجهاز لهذا الطلب.")

    for decider in ("local", "fake"):
        play(monkeypatch, script, planner='done "تم تنفيذ المهمة"\n', decider=decider)


def test_a_question_still_gets_its_answer(monkeypatch):
    async def script(pc):
        await pc.ask("وش سعر التذكرة اللي قدامي؟", wait=20)
        assert note(pc).startswith("403 ريال")

    play(monkeypatch, script, planner='done "403 ريال"\n', decider="local")


def test_a_text_windolive_worded_is_told_back(monkeypatch):
    poem = "البحر أزرق والموج عالي"

    async def script(pc):
        pc.observed[f'type "{poem}"'] = {"via": "paste", "typed": "seen"}
        await pc.ask("اكتب قصيدة قصيرة عن الطبيعة", wait=20)
        assert f"كتبت: «{poem}»" in note(pc)

    play(monkeypatch, script, planner=f'press ctrl+n\ntype "{poem}"\ndone "تم"\n', decider="local")


# --------------------------------------------------- what the record backs


class Clock:
    t = 1000.0

    def __call__(self):
        return self.t


def test_an_older_close_does_not_back_a_new_claim():
    """[17] "قفلتها", about a request that failed, minutes after another close."""
    door = Broker(clock := Clock())

    def ended(said, state, *did):
        r = door.add(said, broker.VOICE)
        door.run(r, r.n)
        door.end(r, state)
        r.did = frozenset(did)

    ended("اقفل كروم", broker.DONE, "close")
    clock.t += 200
    spoke = clock.t
    assert door.backs("close", spoke)  # nothing new was asked: he may speak of that one
    ended("اقفل نافذة الطقس", broker.FAILED)
    assert not door.backs("close", spoke)
    ended("اقفل نافذة الطقس الثانية", broker.DONE, "close")
    assert door.backs("close", spoke)


def test_a_step_that_worked_under_another_name_was_done():
    job = Job(1, "x")

    def step(line, state):
        job.add(parse_line(line, width=100, height=100), state)

    step('window close "طقس الرياض"', FAILED)
    step('open "Excel"', FAILED)
    step("click 5 5", FAILED)
    step('window close "طقس الرياض - Google Chrome"', OK)
    step('open "Word"', OK)
    step("click 7 7", OK)
    assert [c.raw for c in job.never_done()] == ['open "Excel"']


def test_a_named_file_is_opened_by_its_name_before_any_click(monkeypatch):
    """[35] A blind double click, before the open line that worked."""

    async def script(pc):
        ran = await pc.ask("سكر المفكرة وافتح ملاحظة 1 واقرأ لي اللي فيها", wait=20)
        assert 'open "ملاحظة 1"' in ran and not [x for x in ran if x.startswith("double")]

    play(monkeypatch, script, planner=["double 50 50\n", 'open "ملاحظة 1"\ndone "تم"\n'], decider="local")


@pytest.mark.parametrize(
    "part, name",
    [
        ("افتح ملاحظة 1 واقرأ لي اللي فيها", "Files/ملاحظة 1"),
        ("افتح مجلد الرحلة", "Files/الرحلة"),
        ("افتح تقرير المبيعات", "Files/تقرير المبيعات"),
        ("افتح ملاحظة", ""),
        ("افتح القائمة الجانبية", ""),
        ("سكر ملاحظة 1", ""),
    ],
)
def test_which_file_a_part_of_a_request_opens(part, name):
    from windolive.fast import clean, named

    assert named.one_to_open(clean(part)) == name


# ------------------------------------------- the window that was picked

ASKED = "choose_window: طقس الرياض - Google Chrome | طقس جدة - Google Chrome"


@pytest.mark.parametrize("answer", ["أغلق نافذة طقس الرياض", "سكر طقس الرياض", "قفلها، الأولى", "طقس الرياض", "الأولى"])
def test_the_verb_said_again_still_answers_which_window(monkeypatch, answer):
    async def script(pc):
        assert await pc.ask("أغلق كروم") == ['window close "Chrome"']
        assert await pc.ask(answer) == ['window close "طقس الرياض - Google Chrome"']
        assert pc.confirms == []

    play(monkeypatch, script, errors={'window close "Chrome"': ASKED})


def test_another_verb_is_no_answer_to_which_window():
    c = fast.choices.parse(ASKED, 'window close "Chrome"', text="أغلق كروم")
    assert fast.choices.answer(c, "كبر نافذة طقس الرياض") is None
    assert not fast.choices.wants_all(c, "كبرها كلها")
    assert not fast.choices.wants_all(c, "أغلق كل البرامج")
    for said in ("أغلقها كلها", "كلها", "سكرهم كلهم", "اقفل كل النوافذ", "close them all", "both", "الثنتين"):
        assert fast.choices.wants_all(c, said), said


def test_close_them_all_is_one_question_with_their_names(monkeypatch):
    async def script(pc):
        await pc.ask("أغلق كروم")
        assert await pc.ask("أغلقها كلها") == [
            'window close "طقس الرياض - Google Chrome"',
            'window close "طقس جدة - Google Chrome"',
        ]
        assert len(pc.confirms) == 1
        q = pc.confirms[0]["question"]
        assert "طقس الرياض" in q and "طقس جدة" in q and "(2)" in q

    play(monkeypatch, script, errors={'window close "Chrome"': ASKED})


@pytest.mark.parametrize("said", ["أغلق مستكشف الملفات", "سكر المستكشف", "close file explorer"])
def test_file_explorer_is_closed_by_what_it_is(said):
    plan, _ = fast.plan(said, platform="windows")
    assert plan is not None and plan.lines == ('window close "File Explorer"',)


def test_a_folder_window_closes_without_a_question():
    from types import SimpleNamespace

    from windolive.server.dispatch import WireGate

    gate = WireGate.__new__(WireGate)
    opened = [
        {"app": "File Explorer", "title": "ملاحظات", "minimized": False},
        {"app": "Notepad", "title": "تقرير", "minimized": False},
        {"app": "File Explorer", "title": "تقرير", "minimized": False},
    ]
    gate.s = SimpleNamespace(planning=SimpleNamespace(elements=SimpleNamespace(open=opened)))
    assert gate._folder_window(parse_line('window close "ملاحظات"'))
    assert not gate._folder_window(parse_line('window close "تقرير"')), "a program has the same name"
    assert not gate._folder_window(parse_line('window close "Word"'))
    assert not gate._folder_window(parse_line("window close"))
