"""The app's voice and speaking-speed settings reach the live models, and a
voice a model refuses never stops Live from starting."""

import asyncio

from test_live import local_session

from windolive.live import style
from windolive.live.fake import FakeLiveBackend
from windolive.live.openai import OpenAIRealtimeBackend
from windolive.providers.gemini_live import LiveSessionConfig, build_setup_message


def test_style_gives_each_backend_only_what_it_takes():
    assert style("gemini-live:gemini-live-1", "Kore", "fast") == (
        {"voice": "Kore"},
        "\n\nSpeak a little faster than usual and keep replies brief.",
    )
    kw, note = style("openai-realtime", "marin", "slow")
    assert kw == {"voice": "marin", "speed": 0.85} and note == ""
    # Qwen and the fixture take no voice; the speed is asked in words.
    assert style("qwen:x", "Kore", "")[0] == {}
    assert style("fake:fixture", "Kore", "normal") == ({}, "")
    assert style(None, "", "") == ({}, "")


def test_gemini_setup_names_the_voice_only_when_chosen():
    plain = build_setup_message("gemini-live-1", LiveSessionConfig())
    assert "speechConfig" not in plain["setup"]["generationConfig"]
    voiced = build_setup_message("gemini-live-1", LiveSessionConfig(voice_name="Puck"))
    assert voiced["setup"]["generationConfig"]["speechConfig"] == {
        "voiceConfig": {"prebuiltVoiceConfig": {"voiceName": "Puck"}}
    }


def test_openai_session_carries_voice_and_speed():
    from windolive.live import TOOLS

    b = OpenAIRealtimeBackend(api_key="k", speak=True, voice="cedar", speed=1.2)
    out = b.session_update("sys", TOOLS)["session"]["audio"]["output"]
    assert out == {"voice": "cedar", "speed": 1.2}
    silent = OpenAIRealtimeBackend(api_key="k", speak=False, voice="cedar")
    assert "output" not in silent.session_update("sys", TOOLS)["session"]["audio"]
    assert "output" not in OpenAIRealtimeBackend(api_key="k", speak=True).session_update("s", TOOLS)["session"]["audio"]


def test_a_refused_voice_falls_back_to_the_models_own(monkeypatch):
    tried = []

    def fake_make(spec, cfg, **kw):
        tried.append(dict(kw))
        if "voice" in kw:
            raise RuntimeError("voice not available")
        return FakeLiveBackend(silence_ms=kw.get("silence_ms", 300))

    # The fixture takes no voice: pretend it is a Gemini model that does.
    monkeypatch.setattr("windolive.live.style", lambda spec, voice, speed: ({"voice": voice}, "\n\npace"))
    monkeypatch.setattr("windolive.live.make_backend", fake_make)

    async def run():
        s, _ = local_session()
        s.cfg.live_voice, s.cfg.live_speed = "Nope", "fast"
        await s.live_start()
        try:
            assert s.live is not None, "Live started with the model's own voice"
            assert s.live.pace == "\n\npace"
            assert [("voice" in k) for k in tried] == [True, False]
        finally:
            await s.close()

    asyncio.run(run())
