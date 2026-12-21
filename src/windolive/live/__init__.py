"""Live mode: one always-on realtime session (voice + screen) that acts
through Windolive line commands. See the Live mode section of the README."""

from __future__ import annotations

import importlib

from ..config import split_spec
from .agent import LIVE_PROMPT, TOOLS, LiveAgent
from .base import PER_MINUTE, PRICES, LiveBackend, LiveEvent, Usage
from .resolve import Found, ProviderGrounder, Resolver, match_ax

__all__ = [
    "LIVE_PROMPT",
    "TOOLS",
    "LiveAgent",
    "LiveBackend",
    "LiveEvent",
    "Usage",
    "PRICES",
    "PER_MINUTE",
    "Found",
    "ProviderGrounder",
    "Resolver",
    "match_ax",
    "make_backend",
    "fallbacks",
    "style",
    "DEFAULT_LIVE",
]

DEFAULT_LIVE = "gemini-live:gemini-live-1"
LIVE_VENDORS = {
    "gemini-live": "gemini",
    "gemini": "gemini",
    "gemini-duplex": "interactions",
    "openai-realtime": "openai",
    "realtime": "openai",
    "openai": "openai",
    "qwen": "qwen",
    "qwen-omni": "qwen",
    "dashscope": "qwen",
    "fake": "fake",
}


def make_backend(spec: str | None, config, **kw) -> LiveBackend:
    vendor, model = split_spec(spec or DEFAULT_LIVE)
    mod = LIVE_VENDORS.get(vendor)
    if mod is None:
        raise ValueError(f"unknown live provider {vendor!r}; known: {', '.join(sorted(LIVE_VENDORS))}")
    module = importlib.import_module(f"{__name__}.{mod}")
    return module.create(model, config, **kw)


# When the chosen Live model cannot connect (quota, model not served), the
# brain tries the next one from the same company and protocol family. Never
# another company: the app named this one to the user before Live started.
FALLBACKS: dict[tuple[str, str], tuple[str, ...]] = {
    ("gemini", "gemini-live-1"): ("gemini-live:gemini-4-live",),
    ("interactions", "gemini-live-duplex-1"): ("gemini-live:gemini-live-1", "gemini-live:gemini-4-live"),
}


def fallbacks(spec: str | None) -> tuple[str, ...]:
    """Specs to try, in order, after `spec` fails to connect."""
    vendor, model = split_spec(spec or DEFAULT_LIVE)
    return FALLBACKS.get((LIVE_VENDORS.get(vendor, ""), model), ())


# Speaking speed as OpenAI Realtime takes it (0.25-1.5, 1 = normal).
OPENAI_SPEEDS = {"slow": 0.85, "fast": 1.2}
# The other live models have no speed setting: they are asked in words.
PACE_NOTES = {
    "slow": "\n\nSpeak a little slower than usual, calmly and clearly.",
    "fast": "\n\nSpeak a little faster than usual and keep replies brief.",
}
# The backends that take a prebuilt voice name.
VOICED = {"gemini", "interactions", "openai"}


def style(spec: str | None, voice: str = "", speed: str = "") -> tuple[dict, str]:
    """What `spec`'s backend takes of the app's voice and speed settings:
    (keyword arguments for `make_backend`, a note for the end of the prompt).
    A setting a backend cannot take is left out, never an error."""
    vendor, _ = split_spec(spec or DEFAULT_LIVE)
    mod = LIVE_VENDORS.get(vendor, "")
    kw: dict = {}
    voice = (voice or "").strip()
    speed = (speed or "").strip().lower()
    if voice and mod in VOICED:
        kw["voice"] = voice[:64]
    note = ""
    if mod == "openai" and speed in OPENAI_SPEEDS:
        kw["speed"] = OPENAI_SPEEDS[speed]
    elif speed in PACE_NOTES:
        note = PACE_NOTES[speed]
    return kw, note
