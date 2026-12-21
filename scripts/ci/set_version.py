"""Give this checkout another version, in every copy the app and brain read.

    python3 scripts/ci/set_version.py 0.9.4

For the update test on a Windows runner (clients/windows/packaging/
check-update.ps1): it builds the MSI twice, the second time as a newer
version, so the updater moves between two builds that really report
different versions. Never used for a release (bump those by hand, with
tests/test_version.py watching every copy). Stdlib only.

Rewrites pyproject.toml, src/windolive/__init__.py, the workspace version in
clients/Cargo.toml and the workspace crates' entries in clients/Cargo.lock
(the MSI build runs cargo with --locked).
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SEMVER = re.compile(r"\d+\.\d+\.\d+")


def _read(path: Path) -> str:
    # As stored: a Windows checkout may have CRLF line ends, and they stay.
    return path.read_bytes().decode("utf-8")


def _write(path: Path, text: str) -> None:
    path.write_bytes(text.encode("utf-8"))


def _sub_once(path: Path, pattern: str, repl: str) -> None:
    new, n = re.subn(pattern, repl, _read(path), count=1)
    if n != 1:
        raise SystemExit(f"{path}: the version line was not found")
    _write(path, new)


def set_version(root: Path, version: str) -> None:
    if not SEMVER.fullmatch(version):
        raise SystemExit(f"{version!r} is not MAJOR.MINOR.PATCH")
    _sub_once(root / "pyproject.toml", r'(?m)^(version = ")[^"]+(")', rf"\g<1>{version}\g<2>")
    _sub_once(root / "src" / "windolive" / "__init__.py", r'(?m)^(__version__ = ")[^"]+(")', rf"\g<1>{version}\g<2>")
    _sub_once(
        root / "clients" / "Cargo.toml",
        r'(?ms)^(\[workspace\.package\].*?^version = ")[^"]+(")',
        rf"\g<1>{version}\g<2>",
    )
    lock = root / "clients" / "Cargo.lock"
    text = _read(lock)
    # A workspace crate's entry has no `source` line (crates.io ones do).
    new, n = re.subn(
        r'(?m)^(name = "windolive-[\w-]+"\r?\nversion = ")[^"]+("\r?\n(?!source))',
        rf"\g<1>{version}\g<2>",
        text,
    )
    if n == 0:
        raise SystemExit(f"{lock}: no workspace crates found")
    _write(lock, new)


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print(__doc__.strip().splitlines()[2].strip(), file=sys.stderr)
        return 2
    set_version(ROOT, argv[1])
    print(f"version set to {argv[1]}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
