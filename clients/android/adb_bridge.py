#!/usr/bin/env python3
"""USB ADB bridge helper linking an Android phone to the local WINDOLIVE Linux brain.

Usage:
  python3 clients/android/adb_bridge.py status
  python3 clients/android/adb_bridge.py reverse
  python3 clients/android/adb_bridge.py install [path/to/app-debug.apk]
"""

from __future__ import annotations

import shutil
import socket
import subprocess
import sys
from pathlib import Path

DEFAULT_APK = Path(__file__).resolve().parent / "app" / "build" / "outputs" / "apk" / "debug" / "app-debug.apk"
PORTS = (8765, 8178)


def port_open(port: int) -> bool:
    try:
        with socket.create_connection(("127.0.0.1", port), timeout=0.4):
            return True
    except OSError:
        return False


def run_adb(*args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(["adb", *args], capture_output=True, text=True, check=False)


def main() -> int:
    if not shutil.which("adb"):
        print("ERROR: adb not found in PATH. Install android-tools.", file=sys.stderr)
        return 1
    cmd = sys.argv[1] if len(sys.argv) > 1 else "status"
    if cmd == "status":
        print("=== Connected ADB devices ===")
        print(run_adb("devices").stdout.strip())
        print("=== Reverse port forwards ===")
        print(run_adb("reverse", "--list").stdout.strip() or "(none)")
        for p in PORTS:
            state = "listening" if port_open(p) else "not running"
            print(f"Host 127.0.0.1:{p}: {state}")
        return 0
    if cmd == "reverse":
        for p in PORTS:
            res = run_adb("reverse", f"tcp:{p}", f"tcp:{p}")
            if res.returncode != 0:
                print(f"ERROR forwarding tcp:{p}: {res.stderr.strip()}", file=sys.stderr)
                return 1
            print(f"Forwarded device 127.0.0.1:{p} -> host 127.0.0.1:{p}")
        return 0
    if cmd == "install":
        apk = Path(sys.argv[2]) if len(sys.argv) > 2 else DEFAULT_APK
        if not apk.is_file():
            print(f"ERROR: APK not found at {apk}", file=sys.stderr)
            return 1
        res = run_adb("install", "-r", str(apk))
        print(res.stdout.strip())
        if res.returncode != 0:
            print(res.stderr.strip(), file=sys.stderr)
            return res.returncode
        print("Installed! Open WINDOLIVE on your phone, enable Accessibility Service, and run `reverse`.")
        return 0
    print(__doc__)
    return 2


if __name__ == "__main__":
    raise SystemExit(main())
