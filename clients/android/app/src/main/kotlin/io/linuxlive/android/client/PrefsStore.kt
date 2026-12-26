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

enum class DirectProvider(val wireName: String, val label: String, val defaultUrl: String, val defaultModel: String) {
    GEMINI("gemini", "Google Gemini", "https://generativelanguage.googleapis.com", "gemini-2.5-flash"),
    OPENAI_COMPAT("openai_compat", "OpenAI-Compatible", "https://api.openai.com/v1", "gpt-4o-mini");

    companion object {
        fun fromWire(value: String?): DirectProvider =
            entries.firstOrNull { it.wireName == value } ?: GEMINI
    }
}

data class SavedPrefs(
    val brainUrl: String = "ws://127.0.0.1:8765/v1/session",
    val mode: SessionMode = SessionMode.DRY_RUN,
    val speakReplies: Boolean = true,
    val allowAllRisks: Boolean = false,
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

    fun load(): SavedPrefs = SavedPrefs(
        brainUrl = prefs.getString("brain_url", "ws://127.0.0.1:8765/v1/session") ?: "ws://127.0.0.1:8765/v1/session",
        mode = SessionMode.fromWire(prefs.getString("mode", "dry-run")),
        speakReplies = prefs.getBoolean("speak_replies", true),
        allowAllRisks = prefs.getBoolean("allow_all_risks", false),
        themeMode = ThemeMode.fromWire(prefs.getString("theme_mode", "dark")),
        dynamicColor = prefs.getBoolean("dynamic_color", true),
        backendType = BackendType.fromWire(prefs.getString("backend_type", "brain_ws")),
        directProvider = DirectProvider.fromWire(prefs.getString("direct_provider", "gemini")),
        directBaseUrl = prefs.getString("direct_base_url", DirectProvider.GEMINI.defaultUrl) ?: DirectProvider.GEMINI.defaultUrl,
        directModel = prefs.getString("direct_model", DirectProvider.GEMINI.defaultModel) ?: DirectProvider.GEMINI.defaultModel,
        directApiKey = prefs.getString("direct_api_key", "").orEmpty(),
    )

    fun save(p: SavedPrefs) {
        prefs.edit()
            .putString("brain_url", p.brainUrl)
            .putString("mode", p.mode.wireName)
            .putBoolean("speak_replies", p.speakReplies)
            .putBoolean("allow_all_risks", p.allowAllRisks)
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
