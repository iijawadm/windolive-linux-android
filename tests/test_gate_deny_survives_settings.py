"""Hard deny rules hold whatever the user's safety settings are.

`confirmations=False` turns a `confirm` into `allow` (except quit and close
shortcuts) and `mode="off"` skips the model's risk check, but neither may
let a denied text through. Every text the parity fixture
(clients/brain/gate/tests/fixtures/gate_cases.json) records as denied, by
the deny rules on any platform or the Windows shell rules on Windows, goes
through the whole gate (`SafetyGate.check`, not only the rule layer) as a
pixel `type` line and as an element `type #N` line, which may take the fast
path, under the most permissive settings. Every one must still be denied.
"""

from __future__ import annotations

import asyncio
import json
from functools import lru_cache
from pathlib import Path

import pytest
from brain_host import as_brain_host

from windolive.commands import Command
from windolive.safety import gate as g

FIXTURE = Path(__file__).resolve().parents[1] / "clients/brain/gate/tests/fixtures/gate_cases.json"
# A plain, named text field: an element `type #N` into it may take the fast path.
FIELD = {"n": 3, "role": "field", "title": "Name", "x": 1, "y": 1, "w": 10, "h": 10}
PERMISSIVE = [
    pytest.param(dict(confirmations=False), id="confirmations-off"),
    pytest.param(dict(confirmations=False, mode="off"), id="confirmations-and-risk-check-off"),
]


@lru_cache(maxsize=1)
def denied() -> dict[str, list[str]]:
    texts = json.loads(FIXTURE.read_text(encoding="utf-8"))["texts"]
    # Flags: 1 the deny rules, 2 the Windows shell deny rules, 4 Windows asks.
    return {
        "linux": [t for t, flags, *_ in texts if flags & 1],
        "windows": [t for t, flags, *_ in texts if flags & 3],
    }


def lines(text: str) -> list[Command]:
    return [
        Command("type", {"text": text}, raw=""),
        Command("el_type", {"element": FIELD, "text": text}, raw=""),
    ]


@pytest.mark.parametrize("settings", PERMISSIVE)
@pytest.mark.parametrize("platform", ["linux", "windows"])
def test_every_denied_text_stays_denied(platform, settings, monkeypatch):
    as_brain_host(monkeypatch, platform)
    texts = denied()[platform]
    assert len(texts) > 1000, "the fixture lost its denied texts"

    async def run():
        let_through = []
        for text in texts:
            gate = g.SafetyGate(platform=platform, **settings)
            for cmd in lines(text):
                v = await gate.check(cmd)
                if v.action != "deny":
                    let_through.append((cmd.verb, text, v.action, v.reason))
        return let_through

    let_through = asyncio.run(run())
    assert not let_through, f"{len(let_through)} denied texts let through, first: {let_through[:5]}"
