"""Command accuracy, measured on every version (tests/command_accuracy.py)."""

import statistics
import time

import command_accuracy
from windolive import fast

FLOOR = 0.99  # of the set, with no model; raise it when the score rises


def test_no_command_ever_runs_the_wrong_lines_and_the_score_holds():
    rows, wrong, planned = command_accuracy.score()
    print("\n" + command_accuracy.report())
    assert wrong == []
    right, total = (sum(r[i] for r in rows.values()) for i in (0, 1))
    assert total >= 550
    assert right / total >= FLOOR, planned
    for dialect in ("sa", "eg", "lv", "ms", "en"):
        assert rows[dialect][0] / rows[dialect][1] >= 0.97, dialect


def test_understanding_a_command_takes_milliseconds():
    phrases = [p for _, said in command_accuracy.EXPECTED for ps in said.values() for p in ps]
    took = []
    for p in phrases + command_accuracy.PLANNER:
        t0 = time.perf_counter()
        fast.plan(p, platform="windows")
        took.append((time.perf_counter() - t0) * 1000)
    print(f"\nunderstanding: median {statistics.median(took):.2f} ms, slowest {max(took):.1f} ms")
    assert statistics.median(took) < 10


def test_top_everyday_jobs_are_all_known():
    """The twenty jobs people ask for most: every one, in Arabic and English."""
    jobs = [
        ("افتح المتصفح", "open the browser"), ("افتح التنزيلات", "open downloads"), ("افتح الواتساب", "open whatsapp"),
        ("افتح يوتيوب", "open youtube"), ("ارفع الصوت", "volume up"), ("وطي الصوت", "volume down"),
        ("اكتم الصوت", "mute"), ("خذ سكرين شوت", "take a screenshot"), ("روح لسطح المكتب", "show the desktop"),
        ("صغر النافذة", "minimize the window"), ("كبر النافذة", "maximize the window"), ("سكر النافذة", "close the window"),
        ("افتح ابدأ", "open the start menu"), ("افتح الملفات", "open file explorer"), ("افتح الاعدادات", "open settings"),
        ("افتح الوورد", "open word"), ("افتح الحاسبة", "open the calculator"), ("انسخ", "copy"), ("الصق", "paste"),
        ("تراجع", "undo"),
    ]  # fmt: skip
    assert len(jobs) == 20
    for ar, en in jobs:
        a, b = (fast.plan(t, platform="windows")[0] for t in (ar, en))
        assert a is not None and b is not None and a.lines == b.lines, (ar, a, en, b)
