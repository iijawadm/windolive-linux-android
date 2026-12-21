"""The anonymous version count: one GitHub download a day, named after the
version, plus one on the day an update arrives. No id, no body."""

from __future__ import annotations

import datetime as dt
import json
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import pytest

from windolive import count, update

DAY = dt.date(2026, 12, 21)
NEXT = DAY + dt.timedelta(days=1)


class Spy:
    def __init__(self):
        self.names = []

    def __call__(self, name):
        self.names.append(name)


def test_once_a_day_per_version(tmp_path):
    spy = Spy()
    assert count.send("0.9.5", tmp_path, today=DAY, getter=spy)["files"] == ["v-0.9.5.txt"]
    assert count.send("0.9.5", tmp_path, today=DAY, getter=spy)["status"] == "already"
    count.send("0.9.5", tmp_path, today=NEXT, getter=spy)
    assert spy.names == ["v-0.9.5.txt", "v-0.9.5.txt"]


def test_an_update_is_counted_once_on_the_day_it_arrives(tmp_path):
    spy = Spy()
    count.send("0.9.5", tmp_path, today=DAY, getter=spy)
    count.send("1.0.0", tmp_path, today=DAY, getter=spy)  # updated the same day
    count.send("1.0.0", tmp_path, today=NEXT, getter=spy)
    assert spy.names == ["v-0.9.5.txt", "v-1.0.0.txt", "up-1.0.0.txt", "v-1.0.0.txt"]


def test_a_first_count_or_a_rollback_is_not_an_update():
    assert count.file_names("1.0.0", None) == ["v-1.0.0.txt"]
    assert count.file_names("0.9.5", "1.0.0") == ["v-0.9.5.txt"]
    assert count.file_names("0.9.10", "0.9.9") == ["v-0.9.10.txt", "up-0.9.10.txt"]
    assert count.file_names("1.0.0", "garbage") == ["v-1.0.0.txt"]


def test_nothing_about_the_pc_is_kept_or_sent(tmp_path):
    count.send("0.9.5", tmp_path, today=DAY, getter=Spy())
    assert json.loads((tmp_path / count.STATE_FILE).read_text()) == {"day": "2026-12-21", "version": "0.9.5"}


def test_a_failed_download_is_tried_again(tmp_path):
    def down(name):
        raise count.CountError("down")

    with pytest.raises(count.CountError):
        count.send("0.9.5", tmp_path, today=DAY, getter=down)
    assert not (tmp_path / count.STATE_FILE).exists()
    spy = Spy()
    assert count.send("0.9.5", tmp_path, today=DAY, getter=spy)["status"] == "sent"


def test_forget(tmp_path):
    count.send("0.9.5", tmp_path, today=DAY, getter=Spy())
    assert count.forget(tmp_path)["had_file"] is True
    assert not (tmp_path / count.STATE_FILE).exists()
    assert count.forget(tmp_path)["had_file"] is False


def test_not_a_version_is_refused(tmp_path):
    with pytest.raises(count.CountError):
        count.send("../../evil", tmp_path, getter=Spy())


class FakeGitHub:
    """github.com redirects a release download to the file host, as the real one does."""

    def __init__(self):
        self.seen = []
        fake = self

        class Handler(BaseHTTPRequestHandler):
            def do_GET(self):
                fake.seen.append((self.path, {k.lower(): v for k, v in self.headers.items()}))
                if self.path.startswith("/files/"):
                    self.send_response(200)
                    self.send_header("Content-Length", "2")
                    self.end_headers()
                    self.wfile.write(b"1\n")
                elif "/releases/download/count/" in self.path and "missing" not in self.path:
                    self.send_response(302)
                    self.send_header("Location", "/files/count.txt")  # a fixed target, not built from the request
                    self.end_headers()
                else:
                    self.send_response(404)
                    self.end_headers()

            def log_message(self, *a):
                pass

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.feed = update.Feed.loopback(f"http://127.0.0.1:{self.server.server_port}")

    def close(self):
        self.server.shutdown()


def test_the_real_request_on_the_wire(tmp_path):
    gh = FakeGitHub()
    try:
        count.send("0.9.5", tmp_path, today=DAY, feed=gh.feed)
    finally:
        gh.close()
    (first, headers), (second, _) = gh.seen
    assert first == f"/{update.FEED_REPO}/releases/download/count/v-0.9.5.txt"
    assert second == "/files/count.txt"
    assert set(headers) == {"host", "accept", "user-agent"}
    assert headers["user-agent"] == "Windolive-count"


def test_a_missing_file_is_an_error_and_not_marked_counted(tmp_path, monkeypatch):
    gh = FakeGitHub()
    monkeypatch.setattr(count, "file_names", lambda v, b: ["missing.txt"])
    try:
        with pytest.raises(count.CountError, match="not found"):
            count.send("0.9.5", tmp_path, today=DAY, feed=gh.feed)
    finally:
        gh.close()
    assert not (tmp_path / count.STATE_FILE).exists()


def test_only_github_hosts_are_contacted():
    with pytest.raises(update.UpdateError):
        update.Feed().check_url("https://stats.example.com/v-1.0.0.txt")


def test_cli_json(tmp_path, capsys, monkeypatch):
    from windolive.cli import main

    assert main(["count", "forget", "--json", "--dir", str(tmp_path)]) == 0
    assert json.loads(capsys.readouterr().out)["status"] == "forgotten"
    assert main(["count", "show", "--json", "--dir", str(tmp_path)]) == 0
    shown = json.loads(capsys.readouterr().out)
    assert shown["downloads"][0].startswith("https://github.com/")
    assert main(["count", "send", "--version", "x", "--json", "--dir", str(tmp_path)]) == 1
