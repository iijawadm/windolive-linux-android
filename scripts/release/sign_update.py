"""Write and sign the update manifest for a release folder.

    WINDOLIVE_UPDATE_KEY=<base64 Ed25519 private key> \
        python3 scripts/release/sign_update.py dist TAG

Writes dist/windolive-update.json (schema 1, read by src/windolive/update.py)
and dist/windolive-update.json.sig (base64 Ed25519 signature of its exact
bytes). Without the key it writes nothing and says so: the release still
ships, but apps cannot update to it on their own.
"""

from __future__ import annotations

import base64
import hashlib
import json
import os
import re
import sys
from datetime import datetime, timezone
from pathlib import Path

REPO = "mustafabushra/WINDOLIVE"
PLATFORM_FILES = {"windows-x64": "Windolive-windows-x64.msi"}


def manifest(dist: Path, tag: str) -> bytes:
    m = re.fullmatch(r"v?(\d+\.\d+\.\d+)", tag)
    if not m:
        raise SystemExit(f"tag {tag!r} is not vMAJOR.MINOR.PATCH")
    assets = {}
    for plat, name in PLATFORM_FILES.items():
        f = dist / name
        if f.is_file():
            data = f.read_bytes()
            assets[plat] = {
                "name": name,
                "sha256": hashlib.sha256(data).hexdigest(),
                "size": len(data),
                "publisher": None,
            }
    if not assets:
        raise SystemExit("no installer in the release folder")
    doc = {
        "schema": 1,
        "version": m.group(1),
        "tag": tag,
        "published": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "notes_url": f"https://github.com/{REPO}/releases/tag/{tag}",
        "assets": assets,
    }
    return json.dumps(doc, indent=2, sort_keys=True).encode() + b"\n"


def sign(data: bytes, key_b64: str) -> bytes:
    from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey

    raw = base64.b64decode("".join(key_b64.split()), validate=True)
    if len(raw) != 32:
        raise SystemExit("WINDOLIVE_UPDATE_KEY is not a base64 Ed25519 private key (32 bytes)")
    return base64.b64encode(Ed25519PrivateKey.from_private_bytes(raw).sign(data)) + b"\n"


def main(argv: list[str]) -> int:
    if len(argv) != 3:
        print(__doc__.strip().splitlines()[2].strip(), file=sys.stderr)
        return 2
    dist, tag = Path(argv[1]), argv[2]
    key = os.environ.get("WINDOLIVE_UPDATE_KEY", "").strip()
    if not key:
        print("::warning::no WINDOLIVE_UPDATE_KEY secret: this release is not signed for automatic updates")
        return 0
    data = manifest(dist, tag)
    (dist / "windolive-update.json").write_bytes(data)
    (dist / "windolive-update.json.sig").write_bytes(sign(data, key))
    print(f"signed the update manifest for {tag}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
