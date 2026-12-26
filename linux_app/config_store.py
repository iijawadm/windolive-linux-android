"""Configuration and 0600 secret storage for standalone LinuxLive."""

from __future__ import annotations

import json
import os
import shutil
import stat
import tomllib
from pathlib import Path
from typing import Any

LEGACY_CONFIG_DIR = Path.home() / ".config" / "windolive"
CONFIG_DIR = Path.home() / ".config" / "linuxlive"
CONFIG_PATH = CONFIG_DIR / "config.toml"
SECRETS_PATH = CONFIG_DIR / "secrets.json"

CUSTOM_MODEL_LABEL = "Custom…"

PROVIDER_PRESETS: list[dict[str, Any]] = [
    {
        "id": "gemini",
        "label": "Google Gemini (API Key)",
        "models": [
            "gemini-4-carbon",
            "gemini-4-neon",
            "gemini-4-hydrogen",
            "gemini-3.8-flash",
            "gemini-3.6-flash",
            "gemini-3.5-flash-lite",
            "gemini-3.1-flash-lite",
        ],
        "key_env": "GEMINI_API_KEY",
        "needs_key": True,
    },
    {
        "id": "openai",
        "label": "OpenAI (API Key)",
        "models": [
            "gpt-6-luna",
            "gpt-6.2-sol",
            "gpt-6.1-sol",
            "gpt-6.1-terra",
            "gpt-6.2-astra",
            "gpt-5.6-sol",
        ],
        "key_env": "OPENAI_API_KEY",
        "needs_key": True,
    },
    {
        "id": "anthropic",
        "label": "Anthropic Claude (API Key)",
        "models": [
            "claude-sonnet-5-6",
            "claude-haiku-5-5",
            "claude-opus-5-6",
            "claude-sonnet-5-5",
            "claude-fable-5-2",
        ],
        "key_env": "ANTHROPIC_API_KEY",
        "needs_key": True,
    },
    {
        "id": "openrouter",
        "label": "OpenRouter (API Key)",
        "models": [
            "anthropic/claude-sonnet-5.6",
            "anthropic/claude-haiku-5.5",
            "anthropic/claude-opus-5.6",
            "google/gemini-4-carbon",
            "google/gemini-3.8-flash",
            "google/gemini-3.5-flash-lite",
            "openai/gpt-6-luna",
            "openai/gpt-6.2-sol",
        ],
        "key_env": "OPENROUTER_API_KEY",
        "needs_key": True,
    },
    {
        "id": "deepseek",
        "label": "DeepSeek (API Key)",
        "models": [
            "deepseek-flash",
            "deepseek-chat",
            "deepseek-reasoner",
        ],
        "key_env": "DEEPSEEK_API_KEY",
        "needs_key": True,
    },
    {
        "id": "ollama",
        "label": "Ollama Local (100% Offline)",
        "models": [
            "qwen3-vl:2b",
            "qwen3:4b",
            "llama3.2-vision:11b",
        ],
        "key_env": "OLLAMA_API_KEY",
        "needs_key": False,
    },
    {
        "id": "openai-compatible",
        "label": "OpenAI-Compatible (Custom URL)",
        "models": [
            "gpt-6-luna",
            "gemini-3.8-flash",
            "qwen3-vl:2b",
        ],
        "key_env": "OPENAI_COMPATIBLE_API_KEY",
        "needs_key": False,
    },
]

RETIRED_PROVIDER_SPECS = {
    "gemini:gemini-2.5-flash": "gemini:gemini-3.8-flash",
    "gemini:gemini-2.5-pro": "gemini:gemini-3.8-flash",
    "gemini:gemini-4-argon": "gemini:gemini-4-carbon",
    "openai:gpt-4o": "openai:gpt-6-luna",
    "openai:gpt-4o-mini": "openai:gpt-6-luna",
    "anthropic:claude-sonnet-4-5": "anthropic:claude-sonnet-5-6",
    "anthropic:claude-haiku-4-5": "anthropic:claude-haiku-5-5",
}

DECIDER_PRESETS: list[tuple[str, str]] = [
    ("laya", "Laya System-1 Fast Gate (0 VRAM, AR + EN)"),
    ("local", "Local Heuristic Gate (Upstream Default)"),
]

STT_LANGUAGES: list[tuple[str, str]] = [
    ("", "Auto Detect (AR + EN)"),
    ("en", "English"),
    ("ar", "Arabic (العربية)"),
]

COLOR_SCHEMES: list[tuple[str, str]] = [
    ("system", "Follow System"),
    ("dark", "Dark"),
    ("light", "Light"),
]

DEFAULT_SETTINGS: dict[str, Any] = {
    "provider": "gemini:gemini-3.8-flash",
    "openai_compatible_base_url": "",
    "decider": "laya",
    "stt": "",
    "stt_language": "",
    "speak_replies": True,
    "live_voice_vad": True,
    "mode": "dry-run",
    "ask_unknown_focus": True,
    "confirmations": True,
    "allow_all_risks": False,
    "private_app": "",
    "max_edge": 1280,
    "fps": 2.0,
    "color_scheme": "dark",
    "android_server_enabled": False,
    "android_server_lan": False,
    "android_allow_drive": False,
}


def migrate_provider_spec(raw: str) -> str:
    """Move off removed bridge/retired models while keeping custom user model IDs intact."""
    val = (raw or "").strip()
    if not val:
        return str(DEFAULT_SETTINGS["provider"])
    if val.startswith("jarvis-bridge:") or val.startswith("ofm:"):
        return str(DEFAULT_SETTINGS["provider"])
    return RETIRED_PROVIDER_SPECS.get(val, val)


def _chmod_0600(path: Path) -> None:
    try:
        os.chmod(path, stat.S_IRUSR | stat.S_IWUSR)
    except OSError:
        pass


def ensure_dir() -> None:
    CONFIG_DIR.mkdir(parents=True, exist_ok=True)
    try:
        os.chmod(CONFIG_DIR, stat.S_IRWXU)
    except OSError:
        pass


def _migrate_legacy_config() -> None:
    if CONFIG_PATH.is_file() or not LEGACY_CONFIG_DIR.is_dir():
        return
    ensure_dir()
    for name in ("config.toml", "secrets.json"):
        src = LEGACY_CONFIG_DIR / name
        dst = CONFIG_DIR / name
        if src.is_file() and not dst.is_file():
            try:
                shutil.copy2(src, dst)
                _chmod_0600(dst)
            except OSError:
                pass


def load_secrets() -> dict[str, str]:
    _migrate_legacy_config()
    path = SECRETS_PATH if SECRETS_PATH.is_file() else (LEGACY_CONFIG_DIR / "secrets.json")
    if not path.is_file():
        return {}
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
        if isinstance(data, dict):
            return {str(k): str(v) for k, v in data.items() if v}
    except (OSError, ValueError):
        pass
    return {}


def save_secret(env_name: str, value: str) -> None:
    if not env_name:
        return
    ensure_dir()
    secrets = load_secrets()
    val = value.strip()
    if val:
        secrets[env_name] = val
    else:
        secrets.pop(env_name, None)
    SECRETS_PATH.write_text(json.dumps(secrets, indent=2), encoding="utf-8")
    _chmod_0600(SECRETS_PATH)


def _toml_val(v: Any) -> str:
    if isinstance(v, bool):
        return "true" if v else "false"
    if isinstance(v, (int, float)):
        return str(v)
    return json.dumps(str(v))


def write_config(settings: dict[str, Any]) -> None:
    ensure_dir()
    merged = {**DEFAULT_SETTINGS, **settings}
    lines = [
        "# LinuxLive configuration (mode 0600)",
        "# Secrets are stored separately in secrets.json (mode 0600).",
        "",
        f"provider = {_toml_val(merged['provider'])}",
        f"openai_compatible_base_url = {_toml_val(merged['openai_compatible_base_url'])}",
        f"decider = {_toml_val(merged['decider'])}",
        f"stt = {_toml_val(merged['stt'])}",
        f"stt_language = {_toml_val(merged['stt_language'])}",
        f"ask_unknown_focus = {_toml_val(bool(merged['ask_unknown_focus']))}",
        f"confirmations = {_toml_val(bool(merged['confirmations']))}",
        f"max_edge = {_toml_val(int(merged['max_edge']))}",
        f"fps = {_toml_val(float(merged['fps']))}",
        "",
        "[linux_ui]",
        f"speak_replies = {_toml_val(bool(merged['speak_replies']))}",
        f"live_voice_vad = {_toml_val(bool(merged['live_voice_vad']))}",
        f"allow_all_risks = {_toml_val(bool(merged['allow_all_risks']))}",
        f"mode = {_toml_val(merged['mode'])}",
        f"private_app = {_toml_val(merged['private_app'])}",
        f"color_scheme = {_toml_val(merged['color_scheme'])}",
        "",
        "[android_companion]",
        f"server_enabled = {_toml_val(bool(merged['android_server_enabled']))}",
        f"server_lan = {_toml_val(bool(merged['android_server_lan']))}",
        f"allow_drive = {_toml_val(bool(merged['android_allow_drive']))}",
        "",
    ]
    CONFIG_PATH.write_text("\n".join(lines), encoding="utf-8")
    _chmod_0600(CONFIG_PATH)


def load_settings() -> dict[str, Any]:
    _migrate_legacy_config()
    settings = dict(DEFAULT_SETTINGS)
    path = CONFIG_PATH if CONFIG_PATH.is_file() else (LEGACY_CONFIG_DIR / "config.toml")
    if not path.is_file():
        return settings
    try:
        data = tomllib.loads(path.read_text(encoding="utf-8"))
        for k in (
            "provider",
            "openai_compatible_base_url",
            "decider",
            "stt",
            "stt_language",
            "ask_unknown_focus",
            "confirmations",
            "max_edge",
            "fps",
        ):
            if k in data:
                settings[k] = data[k]
        ui = data.get("linux_ui")
        if isinstance(ui, dict):
            for k in ("speak_replies", "live_voice_vad", "allow_all_risks", "mode", "private_app", "color_scheme"):
                if k in ui:
                    settings[k] = ui[k]
        android = data.get("android_companion")
        if isinstance(android, dict):
            if "server_enabled" in android:
                settings["android_server_enabled"] = bool(android["server_enabled"])
            if "server_lan" in android:
                settings["android_server_lan"] = bool(android["server_lan"])
            if "allow_drive" in android:
                settings["android_allow_drive"] = bool(android["allow_drive"])
    except (OSError, ValueError):
        pass

    settings["provider"] = migrate_provider_spec(str(settings.get("provider", "")))
    if str(settings.get("stt", "")).strip() == "whisper-local:whisper-1":
        settings["stt"] = ""
    return settings


def ensure_default_config() -> dict[str, Any]:
    _migrate_legacy_config()
    if not CONFIG_PATH.is_file():
        write_config(DEFAULT_SETTINGS)
    return load_settings()


def build_runtime_env(settings: dict[str, Any], *, allow_drive: bool = False) -> dict[str, str]:
    env = dict(os.environ)
    env["WINDOLIVE_PROVIDER"] = migrate_provider_spec(str(settings.get("provider") or DEFAULT_SETTINGS["provider"]))
    env["WINDOLIVE_DECIDER"] = str(settings.get("decider") or DEFAULT_SETTINGS["decider"])
    stt = str(settings.get("stt") or "").strip()
    if stt and stt != "whisper-local:whisper-1":
        env["WINDOLIVE_STT"] = stt
    else:
        env.pop("WINDOLIVE_STT", None)
    env["WINDOLIVE_STT_LANGUAGE"] = str(settings.get("stt_language") or "")
    base_url = str(settings.get("openai_compatible_base_url") or "").strip()
    if base_url:
        env["OPENAI_COMPATIBLE_BASE_URL"] = base_url
    allow_all = bool(settings.get("allow_all_risks", False))
    env["WINDOLIVE_ASK_UNKNOWN_FOCUS"] = "0" if allow_all else ("1" if settings.get("ask_unknown_focus", True) else "0")
    env["WINDOLIVE_CONFIRMATIONS"] = "0" if allow_all else ("1" if settings.get("confirmations", True) else "0")
    env["WINDOLIVE_DRIVE_ALLOWED"] = "1" if allow_drive else "0"
    env["GSK_RENDERER"] = "cairo"
    env["VK_DRIVER_FILES"] = "/dev/null"
    env["VK_ICD_FILENAMES"] = "/dev/null"

    secrets = load_secrets()
    for k, v in secrets.items():
        if v:
            env[k] = v

    return env
