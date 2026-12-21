"""scripts/ci/set_version.py: the update test builds a second, newer MSI; every
copy the app and brain read must then carry the new version."""

from __future__ import annotations

import importlib.util
import shutil
import tomllib
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("set_version", ROOT / "scripts" / "ci" / "set_version.py")
set_version = importlib.util.module_from_spec(spec)
spec.loader.exec_module(set_version)

FILES = ("pyproject.toml", "src/windolive/__init__.py", "clients/Cargo.toml", "clients/Cargo.lock")


@pytest.fixture
def tree(tmp_path):
    for f in FILES:
        (tmp_path / f).parent.mkdir(parents=True, exist_ok=True)
        shutil.copy(ROOT / f, tmp_path / f)
    return tmp_path


def test_every_copy_gets_the_new_version(tree):
    set_version.set_version(tree, "7.8.9")
    assert tomllib.loads((tree / "pyproject.toml").read_text())["project"]["version"] == "7.8.9"
    assert '__version__ = "7.8.9"' in (tree / "src/windolive/__init__.py").read_text()
    assert tomllib.loads((tree / "clients/Cargo.toml").read_text())["workspace"]["package"]["version"] == "7.8.9"
    lock = tomllib.loads((tree / "clients/Cargo.lock").read_text())
    ours = {
        p["name"]: p["version"] for p in lock["package"] if p["name"].startswith("windolive-") and "source" not in p
    }
    assert ours and set(ours.values()) == {"7.8.9"}
    # Nothing else changed: crates.io packages keep their versions.
    before = tomllib.loads((ROOT / "clients/Cargo.lock").read_text())
    theirs = lambda lk: {(p["name"], p["version"]) for p in lk["package"] if "source" in p}  # noqa: E731
    assert theirs(lock) == theirs(before)
    # Only version lines changed, and line ends are kept.
    for f in FILES:
        a, b = (ROOT / f).read_bytes().splitlines(True), (tree / f).read_bytes().splitlines(True)
        assert len(a) == len(b), f
        assert all(x == y or b"version" in x for x, y in zip(a, b, strict=True)), f


def test_a_version_that_is_not_semver_is_refused(tree):
    with pytest.raises(SystemExit, match="not MAJOR.MINOR.PATCH"):
        set_version.set_version(tree, "1.0")


def test_crlf_line_ends_are_kept(tree):
    """A Windows checkout (core.autocrlf) has CRLF files; they stay CRLF."""
    for f in FILES:
        p = tree / f
        p.write_bytes(p.read_bytes().replace(b"\r\n", b"\n").replace(b"\n", b"\r\n"))
    set_version.set_version(tree, "7.8.9")
    for f in FILES:
        data = (tree / f).read_bytes()
        assert b"\n" not in data.replace(b"\r\n", b""), f
    lock = tomllib.loads((tree / "clients/Cargo.lock").read_text())
    assert {p["version"] for p in lock["package"] if p["name"].startswith("windolive-") and "source" not in p} == {
        "7.8.9"
    }
