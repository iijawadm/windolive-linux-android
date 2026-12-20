import asyncio

import pytest

from windolive.providers import fallbacks_for
from windolive.providers.base import ProviderError
from windolive.providers.fallback import FallbackProvider, should_move_on


class Stub:
    supports_images = True
    supports_audio_in = False

    def __init__(self, name, errors=(), space="pixels"):
        self.name = name
        self.errors = list(errors)
        self.coordinate_space = space

    async def stream(self, messages, *, images=(), tools=(), max_tokens=800):
        if self.errors:
            raise ProviderError(self.errors.pop(0))
        yield f"from {self.name}"


def run(p):
    async def go():
        return [t async for t in p.stream([])]

    return asyncio.run(go())


def test_a_retired_model_switches_at_once_and_stays_switched():
    made = {}

    def make(spec):
        made[spec] = Stub(spec, ["HTTP 404 from x: gone"] if spec == "a" else [])
        return made[spec]

    p = FallbackProvider("a", ["b", "c"], make)
    assert run(p) == ["from b"]
    assert run(p) == ["from b"] and p.name == "b" and "c" not in made
    assert p.supports_images is True


def test_busy_is_retried_on_the_same_model_once_before_switching():
    first = Stub("a", ["HTTP 503 from x: busy", "HTTP 503 from x: busy"])
    p = FallbackProvider("a", ["b"], lambda s: first if s == "a" else Stub(s))
    with pytest.raises(ProviderError):
        run(p)  # the brain's own retry comes next
    assert run(p) == ["from b"]
    one_blip = Stub("a", ["HTTP 429 from x: slow down"])
    q = FallbackProvider("a", ["b"], lambda s: one_blip if s == "a" else Stub(s))
    with pytest.raises(ProviderError):
        run(q)
    assert run(q) == ["from a"]


def test_a_backup_with_another_coordinate_space_is_skipped():
    p = FallbackProvider("a", ["b"], lambda s: Stub(s, ["HTTP 404 from x"]) if s == "a" else Stub(s, space="norm1000"))
    with pytest.raises(ProviderError):
        run(p)


def test_key_problems_are_not_hidden():
    p = FallbackProvider("a", ["b"], lambda s: Stub(s, ["HTTP 402 from x: empty balance"]))
    with pytest.raises(ProviderError, match="402"):
        run(p)
    assert should_move_on(ProviderError("HTTP 429 from x: quota"))
    assert not should_move_on(ProviderError("HTTP 401 from x: bad key"))


def test_backups_never_switch_company():
    listed = "openrouter:anthropic/claude-haiku-5.5,openrouter:google/gemini-3.8-flash"
    assert fallbacks_for("openrouter:anthropic/claude-sonnet-5.5", listed) == ["openrouter:anthropic/claude-haiku-5.5"]
    assert fallbacks_for("gemini:gemini-4-carbon", "gemini:gemini-3.8-flash,openai:gpt-6-luna") == [
        "gemini:gemini-3.8-flash"
    ]
