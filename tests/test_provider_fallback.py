import asyncio

from windolive.providers.base import ProviderError
from windolive.providers.fallback import FallbackProvider, should_move_on


class Stub:
    supports_images = True
    supports_audio_in = False

    def __init__(self, name, error=None):
        self.name = name
        self.error = error
        self.calls = 0

    async def stream(self, messages, *, images=(), tools=(), max_tokens=800):
        self.calls += 1
        if self.error:
            raise ProviderError(self.error)
        yield f"from {self.name}"


def run(p):
    async def go():
        return [t async for t in p.stream([])]

    return asyncio.run(go())


def test_moves_to_the_next_model_and_stays_there():
    made = {}

    def make(spec):
        made[spec] = Stub(spec, "HTTP 404 from x: gone" if spec == "a" else None)
        return made[spec]

    p = FallbackProvider("a", ["b", "c"], make)
    assert run(p) == ["from b"]
    assert run(p) == ["from b"] and p.name == "b" and "c" not in made
    assert p.supports_images is True


def test_key_problems_are_not_hidden():
    p = FallbackProvider("a", ["b"], lambda s: Stub(s, "HTTP 402 from x: empty balance"))
    try:
        run(p)
    except ProviderError as e:
        assert "402" in str(e)
    else:
        raise AssertionError("402 must surface")
    assert should_move_on(ProviderError("HTTP 429 from x: quota"))
    assert should_move_on(ProviderError("HTTP 503 from x: busy"))
    assert not should_move_on(ProviderError("HTTP 401 from x: bad key"))
