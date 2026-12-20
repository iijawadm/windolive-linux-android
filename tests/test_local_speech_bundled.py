import pytest

from windolive.audio import local_speech as ls


def fill(folder, spec):
    folder.mkdir(parents=True)
    for name, (_, size, _) in ls.MODELS[spec].files.items():
        (folder / name).write_bytes(b"\0" * size)


def test_the_installer_copy_is_read_and_never_written(tmp_path, monkeypatch):
    spec = "whisper:small"
    bundled, user = tmp_path / "bundled", tmp_path / "user"
    monkeypatch.delenv("WINDOLIVE_MODELS_DIR", raising=False)
    monkeypatch.setattr(ls, "bundled_models", lambda: bundled)
    monkeypatch.setattr(ls, "models_root", lambda: user)
    # Not bundled yet: the user's folder.
    assert ls.model_dir(spec) == user / ls.MODELS[spec].folder
    fill(bundled / ls.MODELS[spec].folder, spec)
    assert ls.installed(spec) and ls.model_dir(spec).is_relative_to(bundled)
    assert ls.install(spec).is_relative_to(bundled) and not user.exists()
    with pytest.raises(ls.LocalSpeechError):
        ls.remove(spec)
    # Another model still goes to the user's folder.
    other = next(s for s in ls.MODELS if s != spec)
    assert ls.model_dir(other) == user / ls.MODELS[other].folder
