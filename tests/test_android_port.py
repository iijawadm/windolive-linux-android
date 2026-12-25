"""Tests for Android platform support in the WINDOLIVE brain."""

from __future__ import annotations

import asyncio

from brain_host import as_brain_host
from windolive import platforms
from windolive.brain.prompt import system_prompt
from windolive.config import Config
from windolive.server.session import Session


def test_android_platform_and_prompt():
    assert "android" in platforms.PLATFORMS
    assert platforms.PLATFORM_NAMES["android"] == "Android"
    p = system_prompt(platform="android")
    assert "operates a Android computer" in p or "Android touch device" in p
    assert "press back" in p
    assert "press home" in p
    assert "press recents" in p
    assert "open \"App Name\"" in p


def test_session_create_accepts_android(monkeypatch):
    as_brain_host(monkeypatch, "android")

    async def run():
        s = Session(Config(provider="fake", decider="fake"))
        try:
            await s.create({"mode": "dry-run", "modes": ["dry-run", "guide", "drive"], "platform": "android"})
            return s.platform, s.brain().cfg.platform
        finally:
            s.tasks.close()

    assert asyncio.run(run()) == ("android", "android")
