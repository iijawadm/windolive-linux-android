"""Standalone live continuous VAD clause-streaming voice engine (zero Jarvis dependency).

Uses the user's own configured API key (Gemini, OpenAI, or OpenAI-compatible STT)
for transcription, and local PipeWire/Pulse/espeak-ng/spd-say for zero-VRAM playback.
"""

from __future__ import annotations

import base64
import json
import math
import re
import shutil
import struct
import subprocess
import threading
import urllib.error
import urllib.request
import wave
import io
from typing import Callable

SAMPLE_RATE = 16000
CHUNK_SAMPLES = 1600  # 100 ms @ 16 kHz mono int16
CHUNK_BYTES = CHUNK_SAMPLES * 2
RMS_THRESHOLD = 450.0
SILENCE_CHUNKS_TO_FLUSH = 7  # ~700 ms natural pause
MIN_SPEECH_CHUNKS = 4  # >= 400 ms voiced audio
MAX_CLAUSE_CHUNKS = 55  # 5.5 s hard flush for continuous speech
CLAUSE_SPLIT_RE = re.compile(r"[.!?؟،,;؛\n]+")


def _pcm_rms(chunk: bytes) -> float:
    count = len(chunk) // 2
    if count == 0:
        return 0.0
    samples = struct.unpack(f"<{count}h", chunk[: count * 2])
    mean_sq = sum(s * s for s in samples) / count
    return math.sqrt(mean_sq)


def _pcm_to_wav(pcm: bytes, sample_rate: int = SAMPLE_RATE) -> bytes:
    buf = io.BytesIO()
    with wave.open(buf, "wb") as wf:
        wf.setnchannels(1)
        wf.setsampwidth(2)
        wf.setframerate(sample_rate)
        wf.writeframes(pcm)
    return buf.getvalue()


def split_clauses(text: str) -> list[str]:
    out = []
    for part in CLAUSE_SPLIT_RE.split(text or ""):
        cleaned = part.strip()
        if sum(1 for c in cleaned if not c.isspace()) >= 2:
            out.append(cleaned)
    return out


class VoiceEngine:
    """Standalone continuous VAD voice I/O using LinuxLive's own configured API keys."""

    def __init__(self, env_provider: Callable[[], dict[str, str]] | None = None) -> None:
        self._env_provider = env_provider or (lambda: {})
        self._rec_proc: subprocess.Popen[bytes] | None = None
        self._play_proc: subprocess.Popen[bytes] | None = None
        self._lock = threading.Lock()
        self._streaming = False
        self._reader_thread: threading.Thread | None = None

    @property
    def recording(self) -> bool:
        with self._lock:
            return self._streaming

    def start_live_stream(
        self,
        on_clause: Callable[[str], None],
        on_status: Callable[[str], None] | None = None,
        language: str = "",
    ) -> bool:
        with self._lock:
            if self._streaming:
                return False
            self._stop_playback_locked()
            if shutil.which("pw-record"):
                argv = ["pw-record", "--rate", str(SAMPLE_RATE), "--channels", "1", "--format", "s16", "-"]
            elif shutil.which("arecord"):
                argv = ["arecord", "-q", "-t", "raw", "-f", "S16_LE", "-r", str(SAMPLE_RATE), "-c", "1"]
            else:
                return False
            try:
                proc = subprocess.Popen(
                    argv,
                    stdin=subprocess.DEVNULL,
                    stdout=subprocess.PIPE,
                    stderr=subprocess.DEVNULL,
                )
            except OSError:
                return False
            self._rec_proc = proc
            self._streaming = True

        def reader() -> None:
            voiced_chunks: list[bytes] = []
            silence_run = 0
            in_speech = False

            def flush_segment(segment_chunks: list[bytes]) -> None:
                if len(segment_chunks) < MIN_SPEECH_CHUNKS:
                    return
                pcm = b"".join(segment_chunks)
                wav_bytes = _pcm_to_wav(pcm)

                def transcribe_worker() -> None:
                    text = self._transcribe_wav(wav_bytes, language=language)
                    if not text:
                        return
                    for clause in split_clauses(text) or [text]:
                        on_clause(clause)

                threading.Thread(target=transcribe_worker, daemon=True).start()

            try:
                stdout = proc.stdout
                while stdout is not None:
                    with self._lock:
                        if not self._streaming:
                            break
                    chunk = stdout.read(CHUNK_BYTES)
                    if not chunk:
                        break
                    rms = _pcm_rms(chunk)
                    if rms >= RMS_THRESHOLD:
                        if not in_speech and on_status is not None:
                            on_status("Hearing speech…")
                        in_speech = True
                        silence_run = 0
                        voiced_chunks.append(chunk)
                        if len(voiced_chunks) >= MAX_CLAUSE_CHUNKS:
                            seg = voiced_chunks
                            voiced_chunks = []
                            in_speech = False
                            flush_segment(seg)
                    elif in_speech:
                        voiced_chunks.append(chunk)
                        silence_run += 1
                        if silence_run >= SILENCE_CHUNKS_TO_FLUSH:
                            seg = voiced_chunks
                            voiced_chunks = []
                            silence_run = 0
                            in_speech = False
                            flush_segment(seg)
                if voiced_chunks:
                    flush_segment(voiced_chunks)
            finally:
                with self._lock:
                    if self._rec_proc is proc:
                        self._rec_proc = None
                    self._streaming = False

        t = threading.Thread(target=reader, daemon=True)
        self._reader_thread = t
        t.start()
        return True

    def stop_live_stream(self) -> None:
        with self._lock:
            self._streaming = False
            proc = self._rec_proc
            self._rec_proc = None
        if proc is not None and proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=1.5)
            except subprocess.TimeoutExpired:
                proc.kill()

    def _transcribe_wav(self, wav_bytes: bytes, language: str = "") -> str:
        env = self._env_provider()
        gemini_key = (env.get("GEMINI_API_KEY") or env.get("GOOGLE_API_KEY") or "").strip()
        if gemini_key:
            return self._transcribe_gemini(wav_bytes, gemini_key, language=language)
        openai_key = (env.get("OPENAI_API_KEY") or "").strip()
        if openai_key:
            return self._transcribe_openai(
                "https://api.openai.com/v1/audio/transcriptions",
                wav_bytes,
                openai_key,
                model="gpt-4o-mini-transcribe",
                language=language,
            )
        compat_base = (env.get("OPENAI_COMPATIBLE_BASE_URL") or "").strip().rstrip("/")
        if compat_base:
            compat_key = (env.get("OPENAI_COMPATIBLE_API_KEY") or "").strip()
            url = (
                compat_base if compat_base.endswith("/audio/transcriptions") else f"{compat_base}/audio/transcriptions"
            )
            return self._transcribe_openai(url, wav_bytes, compat_key, model="whisper-1", language=language)
        return ""

    def _transcribe_gemini(self, wav_bytes: bytes, api_key: str, language: str = "") -> str:
        hint = f" Expected language: {language}." if language else ""
        prompt = (
            "Transcribe the speech verbatim in its original language (Arabic or English). "
            f"Output ONLY the spoken transcript text, nothing else.{hint}"
        )
        body = json.dumps(
            {
                "contents": [
                    {
                        "parts": [
                            {"text": prompt},
                            {
                                "inlineData": {
                                    "mimeType": "audio/wav",
                                    "data": base64.b64encode(wav_bytes).decode("ascii"),
                                }
                            },
                        ]
                    }
                ],
                "generationConfig": {"temperature": 0.0, "maxOutputTokens": 256},
            }
        ).encode("utf-8")
        url = (
            "https://generativelanguage.googleapis.com/v1beta/models/"
            f"gemini-3.5-flash-lite:generateContent?key={api_key}"
        )
        req = urllib.request.Request(url, data=body, headers={"Content-Type": "application/json"}, method="POST")
        try:
            with urllib.request.urlopen(req, timeout=20) as resp:
                data = json.loads(resp.read().decode("utf-8", errors="ignore"))
                parts = data.get("candidates", [{}])[0].get("content", {}).get("parts", [])
                return " ".join(str(p.get("text") or "").strip() for p in parts).strip()
        except (urllib.error.URLError, ValueError, OSError, IndexError):
            return ""

    def _transcribe_openai(
        self,
        url: str,
        wav_bytes: bytes,
        api_key: str,
        model: str,
        language: str = "",
    ) -> str:
        boundary = "----LinuxLiveBoundary7MA4YWxk"
        parts: list[bytes] = []

        def add_field(name: str, val: str) -> None:
            parts.append(
                f'--{boundary}\r\nContent-Disposition: form-data; name="{name}"\r\n\r\n{val}\r\n'.encode("utf-8")
            )

        add_field("model", model)
        add_field("response_format", "json")
        if language:
            add_field("language", language)
        parts.append(
            f'--{boundary}\r\nContent-Disposition: form-data; name="file"; filename="audio.wav"\r\n'
            f"Content-Type: audio/wav\r\n\r\n".encode("utf-8")
            + wav_bytes
            + b"\r\n"
        )
        parts.append(f"--{boundary}--\r\n".encode("utf-8"))
        headers = {"Content-Type": f"multipart/form-data; boundary={boundary}"}
        if api_key:
            headers["Authorization"] = f"Bearer {api_key}"
        req = urllib.request.Request(url, data=b"".join(parts), headers=headers, method="POST")
        try:
            with urllib.request.urlopen(req, timeout=20) as resp:
                data = json.loads(resp.read().decode("utf-8", errors="ignore"))
                return str(data.get("text") or "").strip()
        except (urllib.error.URLError, ValueError, OSError):
            return ""

    def speak_async(self, text: str) -> None:
        cleaned = (text or "").strip()
        if not cleaned:
            return
        threading.Thread(target=self._speak_worker, args=(cleaned,), daemon=True).start()

    def _speak_worker(self, text: str) -> None:
        has_arabic = any("\u0600" <= ch <= "\u06ff" for ch in text)
        voice_lang = "ar" if has_arabic else "en"
        if shutil.which("espeak-ng"):
            cmd = ["espeak-ng", "-v", voice_lang, "-s", "165", text[:450]]
        elif shutil.which("spd-say"):
            cmd = ["spd-say", "-l", voice_lang, text[:450]]
        else:
            return
        with self._lock:
            self._stop_playback_locked()
            try:
                proc = subprocess.Popen(
                    cmd,
                    stdin=subprocess.DEVNULL,
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                )
                self._play_proc = proc
            except OSError:
                return
        try:
            proc.wait(timeout=25)
        except subprocess.TimeoutExpired:
            proc.kill()
        finally:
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
        self.stop_live_stream()
        with self._lock:
            self._stop_playback_locked()
