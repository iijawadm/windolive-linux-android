"""The Windows planner prompt: every command it teaches is one the parser
takes, and the rules that came from real mistakes are in it."""

from __future__ import annotations

import re

from windolive.brain.prompt import system_prompt
from windolive.commands import Command, parse_line

PROMPT = system_prompt(platform="windows", app_client=True, elements=True)


def test_every_line_the_prompt_teaches_is_a_real_command():
    lines = re.findall(r'\b(?:open|window \w+) "[^"\n]+"|\bwindow (?:desktop|restore_all)\b', PROMPT)
    lines += [f"press {k}" for k in re.findall(r"\bpress ((?:ctrl|alt|win|shift)\+[\w+]+|win)\b", PROMPT)]
    lines = [line for line in lines if "ACTION" not in line and '"Name"' not in line]
    assert len(lines) > 20
    for line in lines:
        assert isinstance(parse_line(line), Command), line


def test_windows_jobs_come_before_clicks():
    order = [PROMPT.index(s) for s in ('  1. open "Name"', "  2. A keyboard", "  3. An element", "  4. Coordinates")]
    assert order == sorted(order)
    assert "taskbar" in PROMPT and 'open "Claude Code"' in PROMPT


def test_it_asks_instead_of_picking_and_never_repeats_a_refused_step():
    assert "Do not pick one" in PROMPT
    assert "did not allow is final" in PROMPT
    assert "nothing more" in PROMPT


def test_other_clients_do_not_see_commands_they_do_not_have():
    for other in (
        system_prompt(platform="windows"),
        system_prompt(platform="macos", app_client=True),
        system_prompt(platform="linux", app_client=True),
    ):
        assert "window minimize" not in other
