"""scripts/count/sync.py against a fake GitHub API: the count release is a
pre-release with a file pair per version, and history.json grows a day at a time."""

from __future__ import annotations

import base64
import importlib.util
import json
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

import pytest

SPEC = importlib.util.spec_from_file_location("count_sync", Path(__file__).parents[1] / "scripts/count/sync.py")
sync = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(sync)

REPO = "o/r"


class Fake:
    def __init__(self, releases):
        self.releases = releases
        self.branches = {}
        self.calls = []
        fake = self

        class H(BaseHTTPRequestHandler):
            def _send(self, code, obj=None):
                raw = b"" if obj is None else json.dumps(obj).encode()
                self.send_response(code)
                self.send_header("Content-Length", str(len(raw)))
                self.end_headers()
                self.wfile.write(raw)

            def _body(self):
                n = int(self.headers.get("Content-Length") or 0)
                return self.rfile.read(n)

            def do_GET(self):
                fake.calls.append(("GET", self.path))
                p = self.path.split("?")[0]
                if p == f"/repos/{REPO}/releases":
                    page = int(self.path.split("&page=")[1])
                    return self._send(200, fake.releases if page == 1 else [])
                if p.startswith(f"/repos/{REPO}/branches/"):
                    return self._send(200, {}) if "count-data" in fake.branches else self._send(404)
                if p == f"/repos/{REPO}/contents/history.json":
                    text = fake.branches.get("count-data")
                    if text is None:
                        return self._send(404)
                    return self._send(200, {"content": base64.b64encode(text.encode()).decode(), "sha": "s1"})
                self._send(404)

            def do_POST(self):
                body = self._body()
                fake.calls.append(("POST", self.path))
                p = self.path.split("?")[0]
                if p == f"/repos/{REPO}/releases":
                    r = {
                        **json.loads(body),
                        "id": 99,
                        "assets": [],
                        "upload_url": fake.base + "/upload/99{?name,label}",
                    }
                    fake.releases.append(r)
                    return self._send(201, r)
                if p == "/upload/99":
                    assert body == b"1\n"
                    name = self.path.split("name=")[1]
                    a = {"name": name, "download_count": 0}
                    next(r for r in fake.releases if r["tag_name"] == "count")["assets"].append(a)
                    return self._send(201, a)
                if p.endswith("/git/trees"):
                    fake.tree = json.loads(body)["tree"][0]["content"]
                    return self._send(201, {"sha": "t"})
                if p.endswith("/git/commits"):
                    assert json.loads(body)["parents"] == []
                    return self._send(201, {"sha": "c"})
                if p.endswith("/git/refs"):
                    fake.branches["count-data"] = fake.tree
                    return self._send(201, {})
                self._send(404)

            def do_PUT(self):
                body = json.loads(self._body())
                fake.calls.append(("PUT", self.path))
                assert body["branch"] == "count-data" and body["sha"] == "s1"
                fake.branches["count-data"] = base64.b64decode(body["content"]).decode()
                self._send(200, {})

            def do_PATCH(self):
                fake.calls.append(("PATCH", json.loads(self._body())))
                self._send(200, {})

            def log_message(self, *a):
                pass

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), H)
        self.base = f"http://127.0.0.1:{self.server.server_port}"
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def run(self, today):
        env = {"GITHUB_REPOSITORY": REPO, "GITHUB_TOKEN": "t"}
        return sync.main(env, today=today, api=self.base)

    def history(self):
        return json.loads(self.branches["count-data"])


@pytest.fixture
def fake():
    f = Fake(
        [
            {"tag_name": "v0.9.0", "draft": False, "prerelease": False},
            {"tag_name": "v0.9.5", "draft": False, "prerelease": True},
            {"tag_name": "v1.0.0", "draft": True, "prerelease": False},  # not published yet
            {"tag_name": "nightly", "draft": False, "prerelease": True},
        ]
    )
    yield f
    f.server.shutdown()


def test_first_run_makes_the_release_files_and_branch(fake):
    assert fake.run("2026-12-21") == 0
    count = next(r for r in fake.releases if r["tag_name"] == "count")
    assert count["prerelease"] is True and count["make_latest"] == "false"
    assert sorted(a["name"] for a in count["assets"]) == [
        "up-0.9.0.txt",
        "up-0.9.5.txt",
        "v-0.9.0.txt",
        "v-0.9.5.txt",
    ]
    assert fake.history()["days"]["2026-12-21"]["v-0.9.5.txt"] == 0


def test_next_days_add_entries_and_new_versions(fake):
    fake.run("2026-12-21")
    count = next(r for r in fake.releases if r["tag_name"] == "count")
    for a in count["assets"]:
        a["download_count"] = 7
    fake.releases[2]["draft"] = False  # 1.0.0 published
    fake.run("2026-12-22")
    days = fake.history()["days"]
    assert days["2026-12-22"]["v-0.9.0.txt"] == 7
    assert "v-1.0.0.txt" in days["2026-12-22"] and "v-1.0.0.txt" not in days["2026-12-21"]
    assert ("PUT", f"/repos/{REPO}/contents/history.json") in fake.calls


def test_a_count_release_made_by_hand_as_latest_is_turned_into_a_prerelease(fake):
    fake.releases.append(
        {"tag_name": "count", "id": 5, "prerelease": False, "assets": [], "upload_url": fake.base + "/upload/99{?name}"}
    )
    fake.run("2026-12-21")
    assert ("PATCH", {"prerelease": True, "make_latest": "false"}) in fake.calls


def test_old_days_are_dropped():
    h = sync.merge({"days": {"2025-01-01": {}, "2026-12-01": {"v-1.0.0.txt": 3}}}, "2026-12-21", {"v-1.0.0.txt": 5})
    assert list(h["days"]) == ["2026-12-01", "2026-12-21"]


def test_the_update_check_never_picks_the_count_release():
    from windolive import update

    count = {
        "tag_name": "count",
        "draft": False,
        "prerelease": True,
        "assets": [{"name": update.MANIFEST_NAME}, {"name": update.SIGNATURE_NAME}],
    }
    assert update.pick_release([count], (0, 0, 1)) is None
