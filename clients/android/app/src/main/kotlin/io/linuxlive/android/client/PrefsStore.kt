package io.linuxlive.android.client

import android.content.Context
import io.linuxlive.android.protocol.SessionMode

enum class ThemeMode(val wireName: String, val label: String) {
    SYSTEM("system", "System"),
    DARK("dark", "Dark"),
    LIGHT("light", "Light");

    companion object {
        fun fromWire(value: String?): ThemeMode =
            entries.firstOrNull { it.wireName == value } ?: SYSTEM
    }
}

enum class BackendType(val wireName: String, val label: String) {
    BRAIN_WS("brain_ws", "Linux Brain"),
    DIRECT_AI("direct_ai", "Direct AI");

    companion object {
        fun fromWire(value: String?): BackendType =
            entries.firstOrNull { it.wireName == value } ?: BRAIN_WS
    }
}

enum class DirectProvider(
    val wireName: String,
    val label: String,
    val defaultUrl: String,
    val defaultModel: String,
    val presetModels: List<String>,
    val requiresKey: Boolean = true,
) {
    GEMINI(
        "gemini",
        "Google Gemini",
        "https://generativelanguage.googleapis.com",
        "gemini-3.8-flash",
        listOf(
            "gemini-4-carbon",
            "gemini-4-neon",
            "gemini-4-hydrogen",
            "gemini-3.8-flash",
            "gemini-3.6-flash",
            "gemini-3.5-flash-lite",
            "gemini-3.1-flash-lite",
        ),
    ),
    OPENAI(
        "openai",
        "OpenAI",
        "https://api.openai.com/v1",
        "gpt-6-luna",
        listOf(
            "gpt-6-luna",
            "gpt-6.2-sol",
            "gpt-6.1-sol",
            "gpt-6.1-terra",
            "gpt-6.2-astra",
            "gpt-5.6-sol",
        ),
    ),
    ANTHROPIC(
        "anthropic",
        "Anthropic Claude",
        "https://api.anthropic.com/v1",
        "claude-sonnet-5-6",
        listOf(
            "claude-sonnet-5-6",
            "claude-haiku-5-5",
            "claude-opus-5-6",
            "claude-sonnet-5-5",
            "claude-fable-5-2",
        ),
    ),
    OPENROUTER(
        "openrouter",
        "OpenRouter",
        "https://openrouter.ai/api/v1",
        "anthropic/claude-haiku-5.5",
        listOf(
            "anthropic/claude-sonnet-5.6",
            "anthropic/claude-haiku-5.5",
            "anthropic/claude-opus-5.6",
            "google/gemini-4-carbon",
            "google/gemini-3.8-flash",
            "google/gemini-3.5-flash-lite",
            "openai/gpt-6-luna",
            "openai/gpt-6.2-sol",
        ),
    ),
    DEEPSEEK(
        "deepseek",
        "DeepSeek",
        "https://api.deepseek.com/v1",
        "deepseek-flash",
        listOf("deepseek-flash", "deepseek-chat", "deepseek-reasoner"),
    ),
    OPENAI_COMPAT(
        "openai_compat",
        "OpenAI-Compatible (Custom / Ollama)",
        "http://127.0.0.1:11434/v1",
        "qwen3-vl:2b",
        listOf("qwen3-vl:2b", "qwen3:4b", "gpt-6-luna", "gemini-3.1-flash-lite"),
        requiresKey = false,
    );

    companion object {
        fun fromWire(value: String?): DirectProvider =
            entries.firstOrNull { it.wireName == value } ?: GEMINI

        private val retiredGemini = setOf("gemini-2.5-flash", "gemini-2.5-pro", "gemini-4-argon")
        private val retiredOpenAi = setOf("gpt-4o", "gpt-4o-mini")
        private val retiredAnthropic = setOf("claude-sonnet-4-5", "claude-haiku-4-5")

        /** Upgrades retired built-in model IDs while preserving arbitrary custom model names. */
        fun migrateModel(provider: DirectProvider, savedModel: String): String {
            val trimmed = savedModel.trim()
            if (trimmed.isEmpty()) return provider.defaultModel
            return when (provider) {
                GEMINI -> if (trimmed in retiredGemini) provider.defaultModel else trimmed
                OPENAI -> if (trimmed in retiredOpenAi) provider.defaultModel else trimmed
                ANTHROPIC -> if (trimmed in retiredAnthropic) provider.defaultModel else trimmed
                else -> trimmed
            }
        }
    }
}

data class SavedPrefs(
    val brainUrl: String = "ws://127.0.0.1:8765/v1/session",
    val mode: SessionMode = SessionMode.DRY_RUN,
    val speakReplies: Boolean = true,
    val allowAllRisks: Boolean = false,
    val liveVoiceMode: Boolean = true,
    val themeMode: ThemeMode = ThemeMode.DARK,
    val dynamicColor: Boolean = true,
    val backendType: BackendType = BackendType.BRAIN_WS,
    val directProvider: DirectProvider = DirectProvider.GEMINI,
    val directBaseUrl: String = DirectProvider.GEMINI.defaultUrl,
    val directModel: String = DirectProvider.GEMINI.defaultModel,
    val directApiKey: String = "",
)

class PrefsStore(context: Context) {
    private val prefs = context.getSharedPreferences("linuxlive_prefs", Context.MODE_PRIVATE)

    fun load(): SavedPrefs {
        val provider = DirectProvider.fromWire(prefs.getString("direct_provider", "gemini"))
        val rawModel = prefs.getString("direct_model", provider.defaultModel) ?: provider.defaultModel
        return SavedPrefs(
            brainUrl = prefs.getString("brain_url", "ws://127.0.0.1:8765/v1/session") ?: "ws://127.0.0.1:8765/v1/session",
            mode = SessionMode.fromWire(prefs.getString("mode", "dry-run")),
            speakReplies = prefs.getBoolean("speak_replies", true),
            allowAllRisks = prefs.getBoolean("allow_all_risks", false),
            liveVoiceMode = prefs.getBoolean("live_voice_mode", true),
            themeMode = ThemeMode.fromWire(prefs.getString("theme_mode", "dark")),
            dynamicColor = prefs.getBoolean("dynamic_color", true),
            backendType = BackendType.fromWire(prefs.getString("backend_type", "brain_ws")),
            directProvider = provider,
            directBaseUrl = prefs.getString("direct_base_url", provider.defaultUrl) ?: provider.defaultUrl,
            directModel = DirectProvider.migrateModel(provider, rawModel),
            directApiKey = prefs.getString("direct_api_key", "").orEmpty(),
        )
    }

    fun save(p: SavedPrefs) {
        prefs.edit()
            .putString("brain_url", p.brainUrl)
            .putString("mode", p.mode.wireName)
            .putBoolean("speak_replies", p.speakReplies)
            .putBoolean("allow_all_risks", p.allowAllRisks)
            .putBoolean("live_voice_mode", p.liveVoiceMode)
            .putString("theme_mode", p.themeMode.wireName)
            .putBoolean("dynamic_color", p.dynamicColor)
            .putString("backend_type", p.backendType.wireName)
            .putString("direct_provider", p.directProvider.wireName)
            .putString("direct_base_url", p.directBaseUrl)
            .putString("direct_model", p.directModel)
            .putString("direct_api_key", p.directApiKey)
            .apply()
    }
}
