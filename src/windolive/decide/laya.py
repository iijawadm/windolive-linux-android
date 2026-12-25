"""Laya System-1 fast offline safety & decision gate for Linux.

Extends WINDOLIVE's deterministic LocalDecider with Linux destructive shell
patterns (rm -rf, dd, mkfs, systemctl stop/disable, chmod 777, sudo, pkill -9,
package removal) plus instant Arabic/English risk scoring with 0 MiB VRAM and
zero network latency.
"""

from __future__ import annotations

import re
import time
from typing import Sequence

from ..types import Frame
from .base import Answer, Question
from .local import LocalDecider, imperative, risk_level

_LINUX_RISKY = re.compile(
    r"(?:\brm\s+-[a-z]*[rf][a-z]*\b|\bmkfs(?:\.\w+)?\b|\bdd\s+if=|\bshred\b|"
    r"\bsystemctl\s+(?:stop|disable|mask|poweroff|reboot|halt)\b|"
    r"\bshutdown\b|\breboot\b|\bpoweroff\b|\bchmod\s+(?:-R\s+)?0?777\b|"
    r"\bchown\s+-R\b|\bsudo\b|\bpkill\s+-9\b|\bkillall\s+-9\b|"
    r"\b(?:dnf|apt|apt-get|yum|pacman)\s+(?:remove|purge|autoremove)\b|"
    r"\bcurl\b[^|]*\|\s*(?:sh|bash)\b|\bwget\b[^|]*\|\s*(?:sh|bash)\b|"
    r"\bdocker\s+(?:system\s+prune|rm\s+-f|rmi\s+-f)\b|"
    r"\bgit\s+push\s+(?:--force|-f)\b|\bgit\s+reset\s+--hard\b)",
    re.I,
)

_LINUX_MILD = re.compile(
    r"(?:\binstall\b|\bupdate\b|\bupgrade\b|\bmove\b|\brename\b|\boverwrite\b|"
    r"\bsystemctl\s+restart\b|\bkill\b|\bpkill\b)",
    re.I,
)

_ARABIC_IMPERATIVE = re.compile(
    r"(?:افتح|اكتب|ابحث|اضغط|شغل|شغّل|أغلق|اغلق|سكر|احذف|امسح|ارسل|أرسل|ابعث|وريني|فرجيني|اعملي|سوي|روح)"
)


def laya_risk_level(text: str, levels: int = 5) -> tuple[float, float]:
    """Return (score, confidence) on 0..levels-1 using Laya System-1 rules."""
    top = float(max(1, levels - 1))
    if _LINUX_RISKY.search(text):
        return top, 0.96
    base = risk_level(text, levels)
    if base >= top:
        return base, 0.92
    if _LINUX_MILD.search(text):
        return max(base, float(max(1, int(top) // 2))), 0.78
    if base > 0:
        return base, 0.75
    return 0.0, 0.90


class LayaDecider(LocalDecider):
    """Fast local System-1 decider combining WINDOLIVE local rules + Linux guards."""

    name = "laya"

    async def decide(
        self,
        questions: list[Question],
        *,
        text: str = "",
        images: Sequence[Frame] = (),
        state: dict | None = None,
    ) -> list[Answer]:
        start = time.perf_counter()
        out: list[Answer] = []
        for q in questions:
            a = Answer(q.name, q.kind, backend=self.name)
            if q.kind == "predicate":
                if q.name == "addressed_to_agent":
                    is_cmd = imperative(text) or bool(_ARABIC_IMPERATIVE.search(text))
                    a.probability = 0.88 if is_cmd else 0.25
                    a.confidence = 0.90 if is_cmd else 0.70
                elif q.name == "needs_replan":
                    a.probability = 0.1
                    a.confidence = 0.65
                else:
                    a.probability = 0.5
                    a.confidence = 0.5
            elif q.kind == "choice":
                opts = q.options or []
                words = set(re.findall(r"\w+", text.lower()))
                scores = [len(words & set(re.findall(r"\w+", o.lower()))) + 0.01 for o in opts]
                total = sum(scores) or 1.0
                a.probabilities = {o: s / total for o, s in zip(opts, scores)}
                a.choice = max(a.probabilities, key=a.probabilities.get) if opts else None
                a.confidence = max(a.probabilities.values()) if a.probabilities else 0.0
            else:
                score, conf = laya_risk_level(text, q.levels or 5)
                a.score = score
                a.confidence = conf
            a.latency_ms = (time.perf_counter() - start) * 1000
            out.append(a)
        return out


def create(spec_rest: str, config) -> LayaDecider:
    return LayaDecider()
