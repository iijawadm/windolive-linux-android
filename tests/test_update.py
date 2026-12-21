"""Built-in updates against a fake GitHub on 127.0.0.1 (tests/fake_github.py).

The client's host check is pointed at the fake through Feed.loopback, the
same test-only path the end-to-end script uses."""

from __future__ import annotations

import hashlib
import io
import json
import os
import sys
from pathlib import Path
from unittest.mock import Mock

import pytest

sys.path.insert(0, str(Path(__file__).parent))

from fake_github import FakeGitHub, keygen, keys_json, manifest_for, sign, write_release  # noqa: E402
from windolive import update  # noqa: E402
from windolive.cli import build_parser, main  # noqa: E402
from windolive.update import Feed, UpdateError  # noqa: E402

DMG = b"fake dmg bytes " * 1000


@pytest.fixture
def key(tmp_path):
    priv, pub = keygen()
    keys = tmp_path / "keys.json"
    keys.write_text(keys_json(pub))
    return priv, keys


@pytest.fixture
def feed_dir(tmp_path):
    d = tmp_path / "feed"
    d.mkdir()
    return d


@pytest.fixture
def gh(feed_dir):
    with FakeGitHub(feed_dir) as fake:
        yield fake


def feed(gh, keys) -> Feed:
    return Feed.loopback(gh.base, keys_file=keys)


def release(feed_dir, version, priv, **kw):
    return write_release(feed_dir, version, {"macos-arm64": DMG}, priv, **kw)


# ---------------------------------------------------------------- choosing
def test_newer_release_found(gh, feed_dir, key):
    priv, keys = key
    release(feed_dir, "0.2.0", priv)
    release(feed_dir, "0.3.0", priv, team_id="ABCDE12345")
    out = update.check("0.2.0", "macos-arm64", feed(gh, keys))
    assert out["status"] == "available"
    assert out["version"] == "0.3.0" and out["tag"] == "v0.3.0"
    assert out["asset"] == {
        "name": "Windolive-macOS.dmg",
        "size": len(DMG),
        "sha256": hashlib.sha256(DMG).hexdigest(),
        "team_id": "ABCDE12345",
        "publisher": None,
    }
    assert out["notes_url"].endswith("/releases/tag/v0.3.0")


@pytest.mark.parametrize("kw", [{"draft": True}, {"prerelease": True}])
def test_draft_and_prerelease_ignored(gh, feed_dir, key, kw):
    priv, keys = key
    release(feed_dir, "0.9.0", priv, **kw)
    assert update.check("0.2.0", "macos-arm64", feed(gh, keys))["status"] == "up_to_date"


@pytest.mark.parametrize("version", ["0.2.0", "0.1.9", "0.0.1"])
def test_same_and_older_ignored(gh, feed_dir, key, version):
    priv, keys = key
    release(feed_dir, version, priv)
    assert update.check("0.2.0", "macos-arm64", feed(gh, keys))["status"] == "up_to_date"


def test_newest_of_several_picked_and_bad_tags_skipped(gh, feed_dir, key):
    priv, keys = key
    for v in ("0.3.0", "0.10.0", "0.4.1"):
        release(feed_dir, v, priv)
    listing = json.loads((feed_dir / "releases.json").read_text())
    listing.append(
        {
            "tag_name": "v9.0.0-beta",
            "draft": False,
            "prerelease": False,
            "assets": [{"name": "windolive-update.json"}, {"name": "windolive-update.json.sig"}],
        }
    )
    listing.append({"tag_name": "v8.0.0", "draft": False, "prerelease": False, "assets": []})  # no manifest
    (feed_dir / "releases.json").write_text(json.dumps(listing))
    assert update.check("0.2.0", "macos-arm64", feed(gh, keys))["version"] == "0.10.0"


def test_signed_manifest_cannot_downgrade(gh, feed_dir, key):
    """A release tagged newer whose signed manifest names an older version."""
    priv, keys = key
    old = (json.dumps(manifest_for("0.1.0", {"macos-arm64": DMG})) + "\n").encode()
    d = release(feed_dir, "0.3.0", priv, manifest=old)
    assert d.exists()
    with pytest.raises(UpdateError, match="v0.1.0, not v0.3.0"):
        update.check("0.2.0", "macos-arm64", feed(gh, keys))


def test_no_build_for_platform(gh, feed_dir, key):
    priv, keys = key
    release(feed_dir, "0.3.0", priv)
    out = update.check("0.2.0", "linux-x86_64", feed(gh, keys))
    assert out["status"] == "no_build"


# --------------------------------------------------------------- signature
def test_invalid_signature_refused(gh, feed_dir, key):
    priv, keys = key
    release(feed_dir, "0.3.0", priv, signature=b"bm90IGEgc2lnbmF0dXJl\n")
    with pytest.raises(UpdateError, match="signature is not readable"):
        update.check("0.2.0", "macos-arm64", feed(gh, keys))


def test_tampered_manifest_refused(gh, feed_dir, key):
    priv, keys = key
    d = release(feed_dir, "0.3.0", priv)
    m = (d / "windolive-update.json").read_bytes()
    (d / "windolive-update.json").write_bytes(m.replace(hashlib.sha256(DMG).hexdigest().encode(), b"0" * 64))
    with pytest.raises(UpdateError, match="not signed by Windolive"):
        update.check("0.2.0", "macos-arm64", feed(gh, keys))


def test_wrong_key_refused(gh, feed_dir, key, tmp_path):
    priv, _ = key
    _, other_pub = keygen()
    other = tmp_path / "other.json"
    other.write_text(keys_json(other_pub))
    release(feed_dir, "0.3.0", priv)
    with pytest.raises(UpdateError, match="not signed by Windolive"):
        update.check("0.2.0", "macos-arm64", feed(gh, other))


def test_rotated_keys_any_listed_key_verifies(gh, feed_dir, tmp_path):
    old_priv, old_pub = keygen()
    _, new_pub = keygen()
    keys = tmp_path / "k.json"
    keys.write_text(keys_json(new_pub, old_pub))
    release(feed_dir, "0.3.0", old_priv)
    assert update.check("0.2.0", "macos-arm64", feed(gh, keys))["status"] == "available"


@pytest.mark.parametrize("content", [None, json.dumps({"schema": 1, "keys": []})])
def test_empty_or_missing_key_list_means_no_verified_updates_and_no_request(gh, feed_dir, key, tmp_path, content):
    priv, _ = key
    release(feed_dir, "0.3.0", priv)
    keys = tmp_path / "none.json"
    if content is not None:
        keys.write_text(content)
    out = update.check("0.2.0", "macos-arm64", feed(gh, keys))
    assert out["status"] == "no_key"
    assert gh.requests == []  # nothing could be verified, so nothing was asked
    with pytest.raises(UpdateError, match="no update key"):
        update.download("0.2.0", tmp_path / "dl", "macos-arm64", feed(gh, keys))


def test_shipped_key_file_is_valid():
    assert isinstance(update.load_keys(), list)


def test_damaged_key_file_refused(tmp_path):
    bad = tmp_path / "bad.json"
    bad.write_text(json.dumps({"schema": 1, "keys": [{"id": "x", "ed25519": "AAAA"}]}))
    with pytest.raises(UpdateError, match="not an Ed25519"):
        update.load_keys(bad)


# ----------------------------------------------------------------- manifest
def _m(**changes):
    m = manifest_for("0.3.0", {"macos-arm64": DMG})
    m.update(changes)
    return json.dumps(m).encode()


@pytest.mark.parametrize(
    "raw",
    [
        _m(schema=2),
        _m(version="0.3"),
        _m(tag="v0.3.1"),
        _m(extra=1),
        _m(assets={"macos-arm64": {"name": "../x.dmg", "sha256": "0" * 64, "size": 1, "team_id": None}}),
        _m(assets={"macos-arm64": {"name": "a.dmg", "sha256": "0" * 64, "size": 1, "team_id": None, "url": "x"}}),
        _m(assets={"macos-arm64": {"name": "a.dmg", "sha256": "0" * 64, "size": 0, "team_id": None}}),
        _m(assets={"macos-arm64": {"name": "a.dmg", "sha256": "0" * 64, "size": 1, "team_id": "bad"}}),
        _m(assets={"plan9": {"name": "a", "sha256": "0" * 64, "size": 1}}),
        b"not json",
    ],
)
def test_manifest_schema_is_strict(raw):
    with pytest.raises(UpdateError, match="manifest is not valid"):
        update.parse_manifest(raw)


# ---------------------------------------------------------------- download
def test_download_verifies_and_writes_only_into_folder(gh, feed_dir, key, tmp_path):
    priv, keys = key
    release(feed_dir, "0.3.0", priv)
    out_dir = tmp_path / "profile" / "updates"
    before = set(tmp_path.rglob("*"))
    seen = []
    out = update.download("0.2.0", out_dir, "macos-arm64", feed(gh, keys), progress=lambda g, t: seen.append(g))
    assert out["status"] == "downloaded"
    assert Path(out["path"]) == out_dir / "Windolive-macOS.dmg"
    assert Path(out["path"]).read_bytes() == DMG
    assert seen[-1] == len(DMG)
    if sys.platform != "win32":  # POSIX modes; Windows reports 0o777 for any folder
        assert oct(out_dir.stat().st_mode & 0o777) == "0o700"
    new = set(tmp_path.rglob("*")) - before
    assert all(p == out_dir.parent or out_dir in p.parents or p == out_dir for p in new), new
    assert sorted(p.name for p in out_dir.iterdir()) == ["Windolive-macOS.dmg"]


def _asset_gets(gh, name):
    return [r for r in gh.requests if r[1].endswith("/" + name)]


def test_a_verified_download_already_there_is_not_fetched_again(gh, feed_dir, key, tmp_path):
    """The app checks at every start; a 233 MB installer it already has,
    whole and matching the signed manifest, is kept, not downloaded again."""
    priv, keys = key
    release(feed_dir, "0.3.0", priv)
    out_dir = tmp_path / "dl"
    first = update.download("0.2.0", out_dir, "macos-arm64", feed(gh, keys))
    assert len(_asset_gets(gh, "Windolive-macOS.dmg")) == 1
    (out_dir / ".download-cut-off.part").write_bytes(b"half")  # a download that was interrupted
    again = update.download("0.2.0", out_dir, "macos-arm64", feed(gh, keys))
    assert again["path"] == first["path"] and Path(again["path"]).read_bytes() == DMG
    assert len(_asset_gets(gh, "Windolive-macOS.dmg")) == 1  # not fetched again
    # The manifest and its signature were still checked again.
    assert len(_asset_gets(gh, "windolive-update.json.sig")) == 2
    assert sorted(p.name for p in out_dir.iterdir()) == ["Windolive-macOS.dmg"]


@pytest.mark.parametrize("damage", ["other bytes", "cut short"])
def test_a_damaged_or_swapped_download_already_there_is_replaced(gh, feed_dir, key, tmp_path, damage):
    priv, keys = key
    release(feed_dir, "0.3.0", priv)
    out_dir = tmp_path / "dl"
    out_dir.mkdir()
    bad = b"Y" * len(DMG) if damage == "other bytes" else DMG[:-1]
    (out_dir / "Windolive-macOS.dmg").write_bytes(bad)
    out = update.download("0.2.0", out_dir, "macos-arm64", feed(gh, keys))
    assert Path(out["path"]).read_bytes() == DMG
    assert len(_asset_gets(gh, "Windolive-macOS.dmg")) == 1


def test_the_rollback_copy_already_there_is_not_fetched_again(gh, feed_dir, key, tmp_path):
    priv, keys = key
    release(feed_dir, "0.3.0", priv)
    release(feed_dir, "0.4.0", priv)
    for _ in range(2):
        out = update.fetch_version("0.3.0", tmp_path / "rollback", "macos-arm64", feed(gh, keys))
        assert Path(out["path"]).read_bytes() == DMG
    assert len([r for r in gh.requests if r[1].endswith("/v0.3.0/Windolive-macOS.dmg")]) == 1


def test_sha256_mismatch_refused_and_deleted(gh, feed_dir, key, tmp_path):
    priv, keys = key
    d = release(feed_dir, "0.3.0", priv)
    (d / "Windolive-macOS.dmg").write_bytes(b"X" * len(DMG))  # same size, other bytes
    out_dir = tmp_path / "dl"
    with pytest.raises(UpdateError, match="SHA-256"):
        update.download("0.2.0", out_dir, "macos-arm64", feed(gh, keys))
    assert list(out_dir.iterdir()) == []


def test_size_over_cap_refused_and_deleted(gh, feed_dir, key, tmp_path):
    priv, keys = key
    d = release(feed_dir, "0.3.0", priv)
    (d / "Windolive-macOS.dmg").write_bytes(DMG + b"more")
    out_dir = tmp_path / "dl"
    with pytest.raises(UpdateError, match="larger than the signed manifest"):
        update.download("0.2.0", out_dir, "macos-arm64", feed(gh, keys))
    assert list(out_dir.iterdir()) == []


def test_short_download_refused(gh, feed_dir, key, tmp_path):
    priv, keys = key
    d = release(feed_dir, "0.3.0", priv)
    (d / "Windolive-macOS.dmg").write_bytes(DMG[:-10])
    with pytest.raises(UpdateError, match="stopped early"):
        update.download("0.2.0", tmp_path / "dl", "macos-arm64", feed(gh, keys))


def test_redirect_to_foreign_host_refused(gh, feed_dir, key, tmp_path):
    priv, keys = key
    release(feed_dir, "0.3.0", priv)
    gh.redirects["Windolive-macOS.dmg"] = "http://127.0.0.2:9/evil.dmg"
    with pytest.raises(UpdateError, match="Refused a download from http://127.0.0.2:9"):
        update.download("0.2.0", tmp_path / "dl", "macos-arm64", feed(gh, keys))
    gh.redirects["Windolive-macOS.dmg"] = "https://evil.example.com/x.dmg"
    with pytest.raises(UpdateError, match="evil.example.com"):
        update.download("0.2.0", tmp_path / "dl", "macos-arm64", feed(gh, keys))
    assert list((tmp_path / "dl").iterdir()) == []


def test_redirect_within_allowed_host_followed(gh, feed_dir, key, tmp_path):
    priv, keys = key
    d = release(feed_dir, "0.3.0", priv)
    (d / "moved.dmg").write_bytes(DMG)
    gh.redirects["Windolive-macOS.dmg"] = f"{gh.base}/{update.FEED_REPO}/releases/download/v0.3.0/moved.dmg"
    assert update.download("0.2.0", tmp_path / "dl", "macos-arm64", feed(gh, keys))["status"] == "downloaded"


def test_timeout(gh, feed_dir, key):
    priv, keys = key
    release(feed_dir, "0.3.0", priv)
    gh.delay = 1.0
    with pytest.raises(UpdateError, match="did not answer"):
        update.check("0.2.0", "macos-arm64", feed(gh, keys), timeout=0.2)


def test_requests_carry_no_cookies_auth_or_body(gh, feed_dir, key, tmp_path, monkeypatch):
    priv, keys = key
    release(feed_dir, "0.3.0", priv)
    monkeypatch.setenv("GITHUB_TOKEN", "ghp_should_never_be_sent")
    monkeypatch.setenv("HTTP_PROXY", "http://127.0.0.1:9")
    update.download("0.2.0", tmp_path / "dl", "macos-arm64", feed(gh, keys))
    assert len(gh.requests) == 4  # releases, manifest, signature, installer
    for method, _path, headers, body in gh.requests:
        assert method == "GET" and body == 0
        assert {h.lower() for h in headers} == {"host", "accept", "user-agent"}, headers
        assert headers["User-Agent"] == "Windolive-update-check"
    assert gh.requests[0][1] == f"/api/repos/{update.FEED_REPO}/releases?per_page=20"


# ------------------------------------------------------------- allow-list
@pytest.mark.parametrize(
    "url",
    [
        "http://github.com/x",
        "https://github.com.evil.com/x",
        "https://user:pw" + "@github.com/x",  # userinfo
        "https://evil.com/x",
        "ftp://github.com/x",
        "https://raw.githubusercontent.com/x",
    ],
)
def test_real_feed_allows_only_github_https(url):
    with pytest.raises(UpdateError, match="Refused"):
        Feed().check_url(url)


@pytest.mark.parametrize(
    "url",
    [
        "https://github.com/a",
        "https://api.github.com/a",
        "https://objects.githubusercontent.com/a",
        "https://release-assets.githubusercontent.com/a",
    ],
)
def test_real_feed_github_hosts_ok(url):
    Feed().check_url(url)


@pytest.mark.parametrize(
    "base", ["http://10.0.0.1:80", "https://127.0.0.1:443", "http://127.0.0.1", "http://evil.com:80"]
)
def test_test_feed_only_on_loopback(base):
    with pytest.raises(UpdateError):
        Feed.loopback(base)


def test_default_feed_is_github_and_test_env_needs_loopback():
    assert update.default_feed({}) == Feed()
    with pytest.raises(UpdateError):
        update.default_feed({update.TEST_FEED_ENV: "http://example.com:80"})
    f = update.default_feed({update.TEST_FEED_ENV: "http://127.0.0.1:4000"})
    assert f.keys_file is None  # the test feed still uses the shipped keys unless a test key file is named


def test_versions():
    assert update.parse_version("1.2.3") == (1, 2, 3)
    for bad in ("1.2", "01.2.3", "1.2.3-rc1", "v1.2.3", ""):
        with pytest.raises(UpdateError):
            update.parse_version(bad)
    assert update.tag_version("v0.10.0") > update.tag_version("v0.9.9")
    assert update.platform_id("Darwin", "arm64") == "macos-arm64"
    assert update.platform_id("Darwin", "x86_64") == "darwin-x86_64"


# --------------------------------------------------------------------- CLI
@pytest.mark.parametrize("encoding", ["cp1252", "utf-8"])
@pytest.mark.parametrize("as_json", [False, True])
def test_download_reports_a_unicode_path_once(monkeypatch, encoding, as_json):
    folder = r"D:\李\Téléchargements"
    path = folder + r"\Windolive-0.3.0-x64.msi"
    result = {"status": "downloaded", "version": "0.3.0", "path": path}
    download = Mock(return_value=result)
    monkeypatch.setattr(update, "download", download)
    stream = io.BytesIO()
    stdout = io.TextIOWrapper(stream, encoding=encoding, write_through=True)
    monkeypatch.setattr(sys, "stdout", stdout)

    args = ["update", "download", "--to", folder, "--platform", "windows-x64"]
    assert main(args + (["--json"] if as_json else [])) == 0
    download.assert_called_once()
    output = stream.getvalue().decode(encoding)
    if as_json:
        assert json.loads(output) == result
    else:
        shown = path.replace("李", r"\u674e") if encoding == "cp1252" else path
        assert output.splitlines() == [f"Windolive 0.3.0 downloaded and verified: {shown}"]


def test_update_failure_keeps_its_exit_code_on_a_windows_pipe(monkeypatch):
    check = Mock(side_effect=UpdateError("Cannot check 模型"))
    monkeypatch.setattr(update, "check", check)
    stream = io.BytesIO()
    monkeypatch.setattr(sys, "stdout", io.TextIOWrapper(stream, encoding="cp1252", write_through=True))

    assert main(["update", "check"]) == 1
    check.assert_called_once()
    assert stream.getvalue().strip() == b"Cannot check \\u6a21\\u578b"


def test_cli_check_and_download_json(gh, feed_dir, key, tmp_path, monkeypatch, capsys):
    priv, keys = key
    release(feed_dir, "0.3.0", priv)
    monkeypatch.setenv(update.TEST_FEED_ENV, gh.base)
    monkeypatch.setenv(update.TEST_KEYS_ENV, str(keys))
    assert main(["update", "check", "--json", "--current", "0.2.0", "--platform", "macos-arm64"]) == 0
    out = json.loads(capsys.readouterr().out)
    assert out["status"] == "available" and out["version"] == "0.3.0"
    dl = tmp_path / "dl"
    assert (
        main(
            [
                "update",
                "download",
                "--json",
                "--current",
                "0.2.0",
                "--platform",
                "macos-arm64",
                "--to",
                str(dl),
                "--progress",
            ]
        )
        == 0
    )
    cap = capsys.readouterr()
    out = json.loads(cap.out)
    assert out["status"] == "downloaded" and Path(out["path"]).read_bytes() == DMG
    assert json.loads(cap.err.strip().splitlines()[-1]) == {"progress": len(DMG), "total": len(DMG)}


def test_cli_error_is_json_with_exit_1(gh, feed_dir, key, monkeypatch, capsys):
    priv, keys = key
    release(feed_dir, "0.3.0", priv, signature=sign(keygen()[0], b"other"))
    monkeypatch.setenv(update.TEST_FEED_ENV, gh.base)
    monkeypatch.setenv(update.TEST_KEYS_ENV, str(keys))
    assert main(["update", "check", "--json", "--current", "0.2.0", "--platform", "macos-arm64"]) == 1
    out = json.loads(capsys.readouterr().out)
    assert out["status"] == "error" and "not signed" in out["error"]


def test_cli_parser_has_update():
    args = build_parser().parse_args(["update", "download", "--to", "x", "--json"])
    assert args.update_cmd == "download" and args.json


def test_check_makes_no_request_without_being_called(monkeypatch):
    """Building the CLI (what every other command does) never touches the network."""
    calls = []
    monkeypatch.setattr(update.http.client.HTTPSConnection, "connect", lambda self: calls.append(1))
    monkeypatch.setattr(update.http.client.HTTPConnection, "connect", lambda self: calls.append(1))
    build_parser().parse_args(["doctor"])
    assert calls == []
    assert os.environ.get(update.TEST_FEED_ENV) is None


# ---------------------------------------------------------------- rollback copy
def test_fetch_version_gets_the_running_versions_own_signed_installer(gh, feed_dir, key, tmp_path):
    priv, keys = key
    release(feed_dir, "0.3.0", priv)
    release(feed_dir, "0.4.0", priv)
    out = update.fetch_version("0.3.0", tmp_path / "rollback", "macos-arm64", feed(gh, keys))
    assert out["status"] == "downloaded" and out["version"] == "0.3.0"
    assert Path(out["path"]).read_bytes() == DMG
    with pytest.raises(UpdateError):
        update.fetch_version("0.9.0", tmp_path / "rollback", "macos-arm64", feed(gh, keys))  # no such release


def test_a_tag_without_v_is_the_same_version():
    assert update.tag_version("0.8.0") == (0, 8, 0)
    m = json.loads(_m())
    m["tag"] = m["version"]
    assert update.parse_manifest(json.dumps(m).encode()).tag == m["version"]


def test_release_signing_script_matches_the_reader(tmp_path, monkeypatch):
    import base64
    import importlib.util

    from cryptography.hazmat.primitives import serialization as s
    from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey

    spec = importlib.util.spec_from_file_location(
        "sign_update", Path(__file__).parent.parent / "scripts" / "release" / "sign_update.py"
    )
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    k = Ed25519PrivateKey.generate()
    raw = k.private_bytes(s.Encoding.Raw, s.PrivateFormat.Raw, s.NoEncryption())
    pub = k.public_key().public_bytes(s.Encoding.Raw, s.PublicFormat.Raw)
    (tmp_path / "Windolive-windows-x64.msi").write_bytes(b"msi" * 100)
    monkeypatch.setenv("WINDOLIVE_UPDATE_KEY", base64.b64encode(raw).decode())
    app_keys = tmp_path / "app_keys.json"
    app_keys.write_text(keys_json(pub))
    assert mod.main(["x", str(tmp_path), "v0.8.0"], keys_file=app_keys) == 0
    data = (tmp_path / "windolive-update.json").read_bytes()
    update.verify_signature(data, (tmp_path / "windolive-update.json.sig").read_bytes(), [pub])
    m = update.parse_manifest(data)
    assert m.version == "0.8.0" and m.assets["windows-x64"].size == 300
    monkeypatch.delenv("WINDOLIVE_UPDATE_KEY")
    (tmp_path / "windolive-update.json").unlink()
    (tmp_path / "windolive-update.json.sig").unlink()
    # No key: the release stops; a release no installed app can verify reaches nobody.
    assert mod.main(["x", str(tmp_path), "v0.8.0"], keys_file=app_keys) == 1
    assert not (tmp_path / "windolive-update.json").exists()


def _sign_update_module():
    import importlib.util

    spec = importlib.util.spec_from_file_location(
        "sign_update", Path(__file__).parent.parent / "scripts" / "release" / "sign_update.py"
    )
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def test_release_signing_refuses_a_key_the_apps_do_not_carry(tmp_path, monkeypatch, capsys):
    """A rotated or mistyped secret would sign releases every installed app
    refuses. The release stops instead, and writes no manifest."""
    import base64

    mod = _sign_update_module()
    secret, _ = keygen()
    _, other_pub = keygen()
    keys = tmp_path / "keys.json"
    keys.write_text(keys_json(other_pub))
    dist = tmp_path / "dist"
    dist.mkdir()
    (dist / "Windolive-windows-x64.msi").write_bytes(b"msi" * 100)
    monkeypatch.setenv("WINDOLIVE_UPDATE_KEY", base64.b64encode(secret).decode())
    assert mod.main(["x", str(dist), "v1.0.0"], keys_file=keys) == 1
    assert "does not match" in capsys.readouterr().out
    assert sorted(p.name for p in dist.iterdir()) == ["Windolive-windows-x64.msi"]


def test_release_signing_checks_against_the_shipped_app_keys(tmp_path, monkeypatch):
    """By default the check uses src/windolive/update_keys.json, the file the
    apps are built with, and a matching key passes."""
    import base64

    mod = _sign_update_module()
    assert mod.APP_KEYS == Path(update.__file__).with_name("update_keys.json").resolve()
    assert mod.app_keys(mod.APP_KEYS) == update.load_keys()
    secret, pub = keygen()
    keys = tmp_path / "keys.json"
    keys.write_text(keys_json(b"\x01" * 32, pub))  # an old key first: any carried key may match
    dist = tmp_path / "dist"
    dist.mkdir()
    (dist / "Windolive-windows-x64.msi").write_bytes(b"msi" * 100)
    monkeypatch.setenv("WINDOLIVE_UPDATE_KEY", base64.b64encode(secret).decode())
    assert mod.main(["x", str(dist), "v1.0.0"], keys_file=keys) == 0
    data = (dist / "windolive-update.json").read_bytes()
    update.verify_signature(data, (dist / "windolive-update.json.sig").read_bytes(), [pub])


def test_release_signing_refuses_an_empty_key_file(tmp_path, monkeypatch):
    import base64

    mod = _sign_update_module()
    secret, _ = keygen()
    keys = tmp_path / "keys.json"
    keys.write_text(json.dumps({"schema": 1, "keys": []}))
    dist = tmp_path / "dist"
    dist.mkdir()
    (dist / "Windolive-windows-x64.msi").write_bytes(b"msi")
    monkeypatch.setenv("WINDOLIVE_UPDATE_KEY", base64.b64encode(secret).decode())
    with pytest.raises(SystemExit, match="no Ed25519 public key"):
        mod.main(["x", str(dist), "v1.0.0"], keys_file=keys)
