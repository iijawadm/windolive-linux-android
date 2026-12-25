"""Push-to-talk audio recording, Groq Whisper AR+EN STT, and Gemini TTS playback."""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import tempfile
import threading
import urllib.error
import urllib.request
from pathlib import Path
from typing import Callable

SPEECH_BASE = "http://127.0.0.1:8178/v1"


class VoiceEngine:
    """Zero-VRAM speech I/O wired to local jarvis-speech-bridge (:8178)."""

    def __init__(self) -> None:
        self._rec_proc: subprocess.Popen[bytes] | None = None
        self._rec_path: Path | None = None
        self._play_proc: subprocess.Popen[bytes] | None = None
        self._lock = threading.Lock()
        self._max_timer: threading.Timer | None = None

    @property
    def recording(self) -> bool:
        with self._lock:
            return self._rec_proc is not None and self._rec_proc.poll() is None

    def start_recording(self, max_seconds: float = 30.0, on_auto_stop: Callable[[], None] | None = None) -> bool:
        with self._lock:
            if self._rec_proc is not None and self._rec_proc.poll() is None:
                return False
            self._stop_playback_locked()
            fd, tmp = tempfile.mkstemp(prefix="windolive-mic-", suffix=".wav")
            os.close(fd)
            self._rec_path = Path(tmp)
            if shutil.which("pw-record"):
                argv = ["pw-record", "--rate", "16000", "--channels", "1", "--format", "s16", tmp]
            elif shutil.which("arecord"):
                argv = ["arecord", "-q", "-f", "S16_LE", "-r", "16000", "-c", "1", tmp]
            else:
                try:
                    self._rec_path.unlink(missing_ok=True)
                except OSError:
                    pass
                self._rec_path = None
                return False
            try:
                self._rec_proc = subprocess.Popen(
                    argv,
                    stdin=subprocess.DEVNULL,
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                )
            except OSError:
                self._rec_path.unlink(missing_ok=True)
                self._rec_path = None
                return False
            if on_auto_stop is not None:
                self._max_timer = threading.Timer(max_seconds, on_auto_stop)
                self._max_timer.daemon = True
                self._max_timer.start()
            return True

    def stop_recording_and_transcribe(self, language: str = "") -> str:
        with self._lock:
            if self._max_timer is not None:
                self._max_timer.cancel()
                self._max_timer = None
            proc = self._rec_proc
            path = self._rec_path
            self._rec_proc = None
            self._rec_path = None
        if proc is not None:
            proc.terminate()
            try:
                proc.wait(timeout=2.0)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait(timeout=1.0)
        if path is None or not path.is_file():
            return ""
        try:
            audio = path.read_bytes()
        except OSError:
            return ""
        finally:
            path.unlink(missing_ok=True)
        if len(audio) < 800:
            return ""
        return self._transcribe_wav(audio, language=language)

    def _transcribe_wav(self, wav_bytes: bytes, language: str = "") -> str:
        boundary = "----WindoliveBoundary7MA4YWxk"
        parts: list[bytes] = []

        def add_field(name: str, val: str) -> None:
            parts.append(
                f"--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{val}\r\n".encode("utf-8")
            )

        add_field("model", "whisper-1")
        add_field("response_format", "json")
        if language:
            add_field("language", language)
        parts.append(
            f"--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"audio.wav\"\r\n"
            f"Content-Type: audio/wav\r\n\r\n".encode("utf-8")
            + wav_bytes
            + b"\r\n"
        )
        parts.append(f"--{boundary}--\r\n".encode("utf-8"))
        body = b"".join(parts)

        req = urllib.request.Request(
            f"{SPEECH_BASE}/audio/transcriptions",
            data=body,
            headers={"Content-Type": f"multipart/form-data; boundary={boundary}"},
            method="POST",
        )
        try:
            with urllib.request.urlopen(req, timeout=25) as resp:
                data = json.loads(resp.read().decode("utf-8", errors="ignore"))
                return str(data.get("text") or "").strip()
        except (urllib.error.URLError, ValueError, OSError):
            return ""

    def speak_async(self, text: str) -> None:
        cleaned = (text or "").strip()
        if not cleaned:
            return
        thread = threading.Thread(target=self._speak_worker, args=(cleaned,), daemon=True)
        thread.start()

    def _speak_worker(self, text: str) -> None:
        payload = json.dumps({"input": text[:600], "response_format": "wav"}).encode("utf-8")
        req = urllib.request.Request(
            f"{SPEECH_BASE}/audio/speech",
            data=payload,
            headers={"Content-Type": "application/json"},
            method="POST",
        )
        try:
            with urllib.request.urlopen(req, timeout=20) as resp:
                audio = resp.read()
        except (urllib.error.URLError, OSError):
            return
        if not audio:
            return
        fd, tmp = tempfile.mkstemp(prefix="windolive-tts-", suffix=".wav")
        os.close(fd)
        wav_path = Path(tmp)
        wav_path.write_bytes(audio)
        player = None
        if shutil.which("pw-play"):
            player = ["pw-play", tmp]
        elif shutil.which("ffplay"):
            player = ["ffplay", "-nodisp", "-autoexit", "-loglevel", "quiet", tmp]
        if player is None:
            wav_path.unlink(missing_ok=True)
            return
        with self._lock:
            self._stop_playback_locked()
            try:
                proc = subprocess.Popen(
                    player,
                    stdin=subprocess.DEVNULL,
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                )
                self._play_proc = proc
            except OSError:
                wav_path.unlink(missing_ok=True)
                return
        try:
            proc.wait(timeout=30)
        except subprocess.TimeoutExpired:
            proc.kill()
        finally:
            wav_path.unlink(missing_ok=True)
            with self._lock:
                if self._play_proc is proc:
                    self._play_proc = None

    def _stop_playback_locked(self) -> None:
        proc = self._play_proc
        self._play_proc = None
        if proc is not None and proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=0.5)
            except subprocess.TimeoutExpired:
                proc.kill()

    def stop_all(self) -> None:
        with self._lock:
            if self._max_timer is not None:
                self._max_timer.cancel()
                self._max_timer = None
            if self._rec_proc is not None and self._rec_proc.poll() is None:
                self._rec_proc.terminate()
            self._rec_proc = None
            if self._rec_path is not None:
                self._rec_path.unlink(missing_ok=True)
                self._rec_path = None
            self._stop_playback_locked()
