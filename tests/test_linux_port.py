"""Tests for the WINDOLIVE Linux port and enhancements."""

from __future__ import annotations

import asyncio
import sys
from types import SimpleNamespace

from windolive import platforms
from windolive.act import focus, interrupt
from windolive.act.backend import live_backend
from windolive.act.linux import LinuxBackend
from windolive.capture import backends as cap_backends
from windolive.capture import displays_linux
from windolive.config import Config
from windolive.decide import get_decider
from windolive.decide.base import Question
from windolive.providers import get_provider
from windolive.safety import egress


def test_local_platform_reports_linux(monkeypatch):
    monkeypatch.setattr(platforms, "sys", SimpleNamespace(platform="linux"))
    assert platforms.local_platform() == "linux"
    monkeypatch.setattr(platforms, "sys", SimpleNamespace(platform="win32"))
    assert platforms.local_platform() == "windows"
    monkeypatch.setattr(platforms, "sys", SimpleNamespace(platform="darwin"))
    assert platforms.local_platform() == "macos"


def test_laya_decider_risk_and_arabic_imperative():
    dec = get_decider("laya")
    assert dec.name == "laya"

    async def run():
        risky_q = [Question(name="risk", kind="score", instructions="", levels=5)]
        cmd_q = [Question(name="addressed_to_agent", kind="predicate", instructions="")]
        r_safe = (await dec.decide(risky_q, text="open vivaldi and read the news"))[0]
        r_shell = (await dec.decide(risky_q, text="run rm -rf /tmp/foo"))[0]
        r_sys = (await dec.decide(risky_q, text="sudo systemctl stop sshd"))[0]
        r_ar = (await dec.decide(risky_q, text="احذف كل الملفات"))[0]
        c_ar = (await dec.decide(cmd_q, text="افتح المتصفح وابحث عن الطقس"))[0]
        return r_safe, r_shell, r_sys, r_ar, c_ar

    r_safe, r_shell, r_sys, r_ar, c_ar = asyncio.run(run())
    assert r_safe.score == 0.0
    assert r_shell.score == 4.0 and r_shell.confidence >= 0.9
    assert r_sys.score == 4.0
    assert r_ar.score == 4.0
    assert c_ar.probability >= 0.85


def test_jarvis_bridge_and_ofm_providers_are_local_keyless():
    cfg = Config()
    assert cfg.base_url("jarvis-bridge") == "http://127.0.0.1:8178/v1"
    assert cfg.base_url("ofm") == "http://127.0.0.1:18900/v1"
    assert egress.is_local("provider", "jarvis-bridge:gemini-3.1-flash-lite", cfg)
    assert egress.is_local("provider", "ofm:combo:recommended-free", cfg)
    assert egress.is_local("decider", "laya", cfg)
    prov = get_provider("jarvis-bridge:gemini-3.1-flash-lite", cfg)
    assert prov.base_url == "http://127.0.0.1:8178/v1"
    assert "authorization" not in prov.headers()


def test_linux_backends_wire_cleanly():
    if sys.platform.startswith("linux"):
        assert isinstance(live_backend(), LinuxBackend)
        assert isinstance(focus.make_front_app(), focus.LinuxFrontApp)
        assert interrupt.ESC_KEYCODE == 1
        assert len(displays_linux.list_displays()) >= 1
        backend = cap_backends.make_backend("auto")
        assert backend.name in ("linux-wayland", "mss")
