"""The Windows app's "ask only before risky steps" (ask_unknown_focus off):
Return or Space with no named focus no longer asks by itself; a press on a
target named send still does."""

import asyncio

import pytest

from windolive.commands import parse_line
from windolive.config import load_config
from windolive.decide.fake import FakeDecider
from windolive.safety.gate import SafetyGate

from brain_host import as_brain_host


@pytest.fixture(autouse=True)
def windows_brain(monkeypatch):
    as_brain_host(monkeypatch, "windows")


def verdict(line, under="", **kw):
    gate = SafetyGate(FakeDecider({"risk": 1}), platform="windows", live=True, **kw)
    return asyncio.run(gate.assess(parse_line(line), None, "Task: x", under=under))


def test_unknown_focus_asks_by_default_and_not_when_turned_off():
    careful = verdict("press return")
    assert careful.action == "confirm" and "focused element is unknown" in careful.reason
    assert verdict("press return", ask_unknown_focus=False).action == "allow"
    assert verdict("press space", ask_unknown_focus=False).action == "allow"


def test_a_send_button_still_asks_when_turned_off():
    v = verdict("press return", under='button "Send"', ask_unknown_focus=False)
    assert v.action == "confirm"


def test_a_risky_score_still_asks_when_turned_off():
    gate = SafetyGate(FakeDecider({"risk": 5}), platform="windows", live=True, ask_unknown_focus=False)
    assert asyncio.run(gate.assess(parse_line("press return"), None, "Task: x")).action == "confirm"


def test_the_setting_is_read_from_the_environment(monkeypatch):
    monkeypatch.setenv("WINDOLIVE_ASK_UNKNOWN_FOCUS", "false")
    assert load_config().ask_unknown_focus is False
