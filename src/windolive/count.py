"""The anonymous version count: how many PCs run each Windolive version, and
how many moved to a new one each day. It lives on GitHub alone: no server,
no account, no id.

Off until the person says yes (Settings, or the one-time question in the
Windows app). Then, at most once a UTC day, the app runs `windolive count
send --version X`, which downloads one tiny file from this project's public
"count" release on GitHub:

    https://github.com/<repo>/releases/download/count/v-1.0.0.txt

and, on the first day a newer version runs on this PC (an update arrived),
one more: `up-1.0.0.txt`. GitHub counts each file's downloads, and that
count is the whole statistic (.github/workflows/count.yml keeps a daily
copy). The request is the same plain GET as the update check: two headers
(`Accept`, `User-Agent: Windolive-count`), no cookies, no body, no id of
any kind. GitHub sees the connection's IP address, as it does for every
update check and download.

What stays on the PC: `count.json` with the last day and version counted
(so it counts once a day, and can tell an update). Turning the count off
deletes it (`windolive count forget`).
"""

from __future__ import annotations

import datetime as _dt
import json
import os
import sys
from pathlib import Path

from . import update

COUNT_TAG = "count"  # the GitHub release whose files are counted
USER_AGENT = "Windolive-count"
STATE_FILE = "count.json"
MAX_FILE_BYTES = 64
SEMVER = update.SEMVER


class CountError(Exception):
    pass


def state_dir(environ: dict | None = None) -> Path:
    """%LOCALAPPDATA%\\Windolive\\updates on Windows (the update files' folder),
    else ~/.windolive."""
    env = os.environ if environ is None else environ
    local = env.get("LOCALAPPDATA")
    if local:
        return Path(local) / "Windolive" / "updates"
    return Path.home() / ".windolive"


def file_names(version: str, before: str | None) -> list[str]:
    """The files to download for `version` today: v-<version>.txt, and
    up-<version>.txt when this PC last ran an older version."""
    names = [f"v-{version}.txt"]
    if before and SEMVER.fullmatch(before) and update.parse_version(before) < update.parse_version(version):
        names.append(f"up-{version}.txt")
    return names


def _read_state(path: Path) -> dict:
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {}
    return data if isinstance(data, dict) else {}


def _write_state(path: Path, data: dict) -> None:
    path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    tmp = path.with_suffix(".tmp")
    tmp.write_text(json.dumps(data, sort_keys=True), encoding="utf-8")
    os.replace(tmp, path)


def _get(feed: update.Feed, name: str) -> None:
    """One counted download, through the update check's GitHub-only HTTPS
    client (redirects only to GitHub hosts)."""
    url = feed.asset_url(COUNT_TAG, name)
    try:
        update.fetch(feed, url, MAX_FILE_BYTES, accept="application/octet-stream", user_agent=USER_AGENT)
    except update.UpdateError as exc:
        raise CountError(str(exc)) from None


def send(
    version: str,
    directory: Path,
    *,
    today: _dt.date | None = None,
    feed: update.Feed | None = None,
    getter=None,
) -> dict:
    """Count this PC once today. Returns {"status": "sent", "files": [...]}
    or {"status": "already"}; raises CountError when GitHub cannot be
    reached (tried again at the next start or 6 hours later)."""
    if not SEMVER.fullmatch(version):
        raise CountError(f"Not a version: {version!r}")
    day = (today or _dt.datetime.now(_dt.timezone.utc).date()).isoformat()
    path = directory / STATE_FILE
    state = _read_state(path)
    if state.get("day") == day and state.get("version") == version:
        return {"status": "already", "version": version}
    before = state.get("version") if isinstance(state.get("version"), str) else None
    names = file_names(version, before)
    get = getter or (lambda name: _get(feed or update.default_feed(), name))
    for name in names:
        get(name)
    _write_state(path, {"day": day, "version": version})
    return {"status": "sent", "version": version, "files": names}


def forget(directory: Path) -> dict:
    path = directory / STATE_FILE
    try:
        path.unlink()
    except FileNotFoundError:
        return {"status": "forgotten", "had_file": False}
    return {"status": "forgotten", "had_file": True}


def cmd_count(args) -> int:
    directory = Path(args.dir) if args.dir else state_dir()
    try:
        if args.count_cmd == "send":
            out = send(args.version, directory)
        elif args.count_cmd == "forget":
            out = forget(directory)
        else:
            feed = update.default_feed()
            out = {
                "status": "show",
                "downloads": [feed.asset_url(COUNT_TAG, n) for n in ("v-<version>.txt", "up-<version>.txt")],
                "headers": {"Accept": "application/octet-stream", "User-Agent": USER_AGENT},
                "file": str(directory / STATE_FILE),
            }
    except CountError as exc:
        out = {"status": "error", "error": str(exc)}
    if getattr(args, "json", False):
        print(json.dumps(out, sort_keys=True))
    else:
        print(out.get("error") or json.dumps(out, indent=2), file=sys.stdout)
    return 1 if out["status"] == "error" else 0


def add_parser(sub) -> None:
    c = sub.add_parser("count", help="the anonymous version count (off unless you said yes in the app)")
    csub = c.add_subparsers(dest="count_cmd", required=True)
    s = csub.add_parser("send", help="count this PC once today for VERSION")
    s.add_argument("--version", required=True)
    csub.add_parser("forget", help="delete what the count keeps on this PC")
    csub.add_parser("show", help="print exactly what is downloaded and from where")
    for p in csub.choices.values():
        p.add_argument("--json", action="store_true", help="print one JSON object")
        p.add_argument("--dir", help="folder of count.json (default: the update files' folder)")
    c.set_defaults(func=cmd_count)
