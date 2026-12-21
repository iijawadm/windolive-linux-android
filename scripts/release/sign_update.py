"""Write and sign the update manifest for a release folder.

    WINDOLIVE_UPDATE_KEY=<base64 Ed25519 private key> \
        python3 scripts/release/sign_update.py dist TAG

Writes dist/windolive-update.json (schema 1, read by src/windolive/update.py)
and dist/windolive-update.json.sig (base64 Ed25519 signature of its exact
bytes), then checks the signature against the public keys the apps carry
(src/windolive/update_keys.json in this tree).

It fails, and leaves neither file behind, when the key is missing, is not an
Ed25519 private key, or does not match a key the apps carry. A release
without a manifest they can verify reaches nobody through the updater, and
nobody would notice: so the release stops here instead of shipping that way.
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
# The public keys built into the apps (and so into every installed copy).
APP_KEYS = Path(__file__).resolve().parents[2] / "src" / "windolive" / "update_keys.json"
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


def app_keys(path: Path) -> list[bytes]:
    """The raw Ed25519 public keys in an update_keys.json file."""
    try:
        entries = json.loads(path.read_text(encoding="utf-8"))["keys"]
        keys = [base64.b64decode(e["ed25519"], validate=True) for e in entries]
    except (OSError, ValueError, KeyError, TypeError) as exc:
        raise SystemExit(f"cannot read the apps' public keys in {path}: {exc}") from None
    if not keys or any(len(k) != 32 for k in keys):
        raise SystemExit(f"{path} holds no Ed25519 public key, so no app could verify this release")
    return keys


def verify(data: bytes, signature_b64: bytes, keys: list[bytes]) -> bool:
    """True when one of `keys` verifies the signature (as the apps do)."""
    from cryptography.exceptions import InvalidSignature
    from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey

    sig = base64.b64decode(b"".join(signature_b64.split()), validate=True)
    for key in keys:
        try:
            Ed25519PublicKey.from_public_bytes(key).verify(sig, data)
            return True
        except InvalidSignature:
            continue
    return False


def main(argv: list[str], keys_file: Path = APP_KEYS) -> int:
    if len(argv) != 3:
        print(__doc__.strip().splitlines()[2].strip(), file=sys.stderr)
        return 2
    dist, tag = Path(argv[1]), argv[2]
    key = os.environ.get("WINDOLIVE_UPDATE_KEY", "").strip()
    if not key:
        print(
            "::error::no WINDOLIVE_UPDATE_KEY secret: installed apps could not update to this release. "
            "Add the secret (Settings > Secrets and variables > Actions) and run the release again."
        )
        return 1
    keys = app_keys(keys_file)
    data = manifest(dist, tag)
    sig = sign(data, key)
    if not verify(data, sig, keys):
        print(
            f"::error::WINDOLIVE_UPDATE_KEY does not match the public key the apps carry ({keys_file.name}): "
            "installed apps would refuse this release. Put the matching private key in the secret."
        )
        return 1
    (dist / "windolive-update.json").write_bytes(data)
    (dist / "windolive-update.json.sig").write_bytes(sig)
    print(f"signed the update manifest for {tag}, checked against the apps' public key")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
