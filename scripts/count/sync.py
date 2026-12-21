"""Keep the anonymous version count (src/windolive/count.py) working, on
GitHub alone. Run by .github/workflows/count.yml with the workflow's own
GITHUB_TOKEN; stdlib only.

1. The "count" release exists: a pre-release (so the update check, which
   skips pre-releases, and the site's "latest" never pick it), whose
   files are only there to be counted.
2. It has v-<version>.txt and up-<version>.txt for every published
   vX.Y.Z release, so a new version is counted from its first start.
3. Today's download counts of those files are written to history.json on
   the `count-data` branch (one entry per UTC day, cumulative; the stats
   page subtracts consecutive days). Kept for 400 days.

    GITHUB_TOKEN=... GITHUB_REPOSITORY=owner/repo python3 -I scripts/count/sync.py
"""

from __future__ import annotations

import base64
import datetime as dt
import json
import os
import re
import sys
import urllib.error
import urllib.request

TAG = "count"
BRANCH = "count-data"
HISTORY = "history.json"
KEEP_DAYS = 400
VERSION_TAG = re.compile(r"v?((0|[1-9]\d{0,5})\.(0|[1-9]\d{0,5})\.(0|[1-9]\d{0,5}))")
BODY = (
    "This is not a download. WINDOLIVE's optional, anonymous version count works by downloading one of "
    "these tiny files once a day (only if you said yes in Settings); GitHub's download count of each file "
    "is the statistic. Nothing else is sent: no id, no name, nothing from your PC. "
    "See PRIVACY.md and src/windolive/count.py."
)


class GitHub:
    def __init__(self, repo: str, token: str, api: str = "https://api.github.com"):
        self.repo, self.token, self.api = repo, token, api.rstrip("/")

    def call(self, method: str, path: str, body=None, *, data: bytes | None = None, url: str | None = None):
        req = urllib.request.Request(url or f"{self.api}{path}", method=method)
        req.add_header("Authorization", f"Bearer {self.token}")
        req.add_header("Accept", "application/vnd.github+json")
        req.add_header("X-GitHub-Api-Version", "2022-11-28")
        payload = data
        if body is not None:
            payload = json.dumps(body).encode()
            req.add_header("Content-Type", "application/json")
        elif data is not None:
            req.add_header("Content-Type", "text/plain")
        try:
            with urllib.request.urlopen(req, payload, timeout=30) as r:
                raw = r.read()
        except urllib.error.HTTPError as e:
            if e.code == 404:
                return None
            raise SystemExit(f"{method} {path or url}: HTTP {e.code} {e.read()[:300]!r}") from None
        return json.loads(raw) if raw else {}

    def releases(self) -> list:
        out, page = [], 1
        while True:
            got = self.call("GET", f"/repos/{self.repo}/releases?per_page=100&page={page}") or []
            out += got
            if len(got) < 100:
                return out
            page += 1


def versions(releases: list) -> list[str]:
    """Every published (not draft) vX.Y.Z release, pre-releases included."""
    out = set()
    for r in releases:
        m = VERSION_TAG.fullmatch(r.get("tag_name") or "")
        if m and not r.get("draft"):
            out.add(m.group(1))
    return sorted(out, key=lambda v: tuple(int(x) for x in v.split(".")))


def ensure_release(gh: GitHub, releases: list) -> dict:
    for r in releases:
        if r.get("tag_name") == TAG:
            if not r.get("prerelease"):
                # Never let it become "latest" (the site's download button).
                gh.call("PATCH", f"/repos/{gh.repo}/releases/{r['id']}", {"prerelease": True, "make_latest": "false"})
            return r
    print("creating the count release")
    return gh.call(
        "POST",
        f"/repos/{gh.repo}/releases",
        {
            "tag_name": TAG,
            "name": "Usage count (not a download)",
            "body": BODY,
            "prerelease": True,
            "make_latest": "false",
        },
    )


def ensure_files(gh: GitHub, release: dict, vs: list[str]) -> dict:
    """{file name: download count}, after adding any missing file."""
    assets = {a["name"]: a for a in release.get("assets") or []}
    upload = release["upload_url"].split("{", 1)[0]
    for v in vs:
        for name in (f"v-{v}.txt", f"up-{v}.txt"):
            if name not in assets:
                print(f"adding {name}")
                assets[name] = gh.call("POST", "", data=b"1\n", url=f"{upload}?name={name}")
    return {name: int(a.get("download_count") or 0) for name, a in sorted(assets.items())}


def merge(history: dict, today: str, counts: dict) -> dict:
    days = dict(history.get("days") or {})
    days[today] = counts
    cutoff = (dt.date.fromisoformat(today) - dt.timedelta(days=KEEP_DAYS)).isoformat()
    return {"schema": 1, "days": {d: c for d, c in sorted(days.items()) if d >= cutoff}}


def read_history(gh: GitHub) -> tuple[dict, str | None, bool]:
    """(history, file sha, branch exists)."""
    if gh.call("GET", f"/repos/{gh.repo}/branches/{BRANCH}") is None:
        return {}, None, False
    f = gh.call("GET", f"/repos/{gh.repo}/contents/{HISTORY}?ref={BRANCH}")
    if not f:
        return {}, None, True
    return json.loads(base64.b64decode(f["content"])), f["sha"], True


def write_history(gh: GitHub, history: dict, sha: str | None, exists: bool, today: str) -> None:
    text = json.dumps(history, indent=1, sort_keys=True) + "\n"
    if not exists:
        # An orphan branch: the count's data never mixes with the code.
        tree = gh.call(
            "POST",
            f"/repos/{gh.repo}/git/trees",
            {
                "tree": [
                    {"path": HISTORY, "mode": "100644", "type": "blob", "content": text},
                ]
            },
        )
        commit = gh.call(
            "POST",
            f"/repos/{gh.repo}/git/commits",
            {
                "message": f"count: {today}",
                "tree": tree["sha"],
                "parents": [],
            },
        )
        gh.call("POST", f"/repos/{gh.repo}/git/refs", {"ref": f"refs/heads/{BRANCH}", "sha": commit["sha"]})
        return
    body = {"message": f"count: {today}", "content": base64.b64encode(text.encode()).decode(), "branch": BRANCH}
    if sha:
        body["sha"] = sha
    gh.call("PUT", f"/repos/{gh.repo}/contents/{HISTORY}", body)


def main(environ=os.environ, today: str | None = None, api: str = "https://api.github.com") -> int:
    gh = GitHub(environ["GITHUB_REPOSITORY"], environ["GITHUB_TOKEN"], api)
    today = today or dt.datetime.now(dt.timezone.utc).date().isoformat()
    releases = gh.releases()
    release = ensure_release(gh, releases)
    counts = ensure_files(gh, release, versions(releases))
    history, sha, exists = read_history(gh)
    write_history(gh, merge(history, today, counts), sha, exists, today)
    print(json.dumps(counts, indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main())
