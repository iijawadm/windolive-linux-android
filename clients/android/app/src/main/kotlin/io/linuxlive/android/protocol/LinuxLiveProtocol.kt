package io.linuxlive.android.protocol

import java.net.URI
import java.net.URLEncoder
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.charset.StandardCharsets
import org.json.JSONArray
import org.json.JSONObject

const val MEDIA_HEADER_BYTES = 13

enum class MediaKind(val byte: Byte) {
    SCREEN_FRAME(1),
    AUDIO_IN(2),
    VOICE_OUT(3),
}

enum class SessionMode(val wireName: String) {
    DRY_RUN("dry-run"),
    GUIDE("guide"),
    DRIVE("drive");

    fun postsNothing(): Boolean = this == DRY_RUN || this == GUIDE

    companion object {
        fun fromWire(value: String?): SessionMode = when (value?.trim()?.lowercase()) {
            "guide" -> GUIDE
            "drive" -> DRIVE
            else -> DRY_RUN
        }
    }
}

object BrainUrlValidator {
    /**
     * Normalizes user-entered brain URLs cleanly so OkHttp never throws on missing
     * scheme or path (e.g., "192.168.1.10:8765" -> "ws://192.168.1.10:8765/v1/session").
     */
    fun normalize(raw: String): Result<String> {
        val trimmed = raw.trim()
        if (trimmed.isEmpty()) {
            return Result.failure(IllegalArgumentException("Enter a brain WebSocket URL."))
        }
        val withScheme = when {
            trimmed.startsWith("ws://", ignoreCase = true) ||
                trimmed.startsWith("wss://", ignoreCase = true) -> trimmed
            trimmed.startsWith("http://", ignoreCase = true) -> "ws://" + trimmed.substring(7)
            trimmed.startsWith("https://", ignoreCase = true) -> "wss://" + trimmed.substring(8)
            else -> "ws://$trimmed"
        }
        return runCatching {
            val uri = URI(withScheme)
            val scheme = uri.scheme?.lowercase()
            require(scheme == "ws" || scheme == "wss") { "URL scheme must be ws:// or wss://." }
            require(!uri.host.isNullOrBlank()) { "URL is missing a host or IP address." }
            val path = if (uri.path.isNullOrBlank() || uri.path == "/") "/v1/session" else uri.path
            val portPart = if (uri.port != -1) ":${uri.port}" else ""
            val queryPart = if (!uri.rawQuery.isNullOrBlank()) "?${uri.rawQuery}" else ""
            "$scheme://${uri.host}$portPart$path$queryPart"
        }
    }
}

/** Converts coordinates between captured frame space and physical screen pixels. */
object FrameScaler {
    fun toScreen(
        x: Float,
        y: Float,
        frameWidth: Int,
        frameHeight: Int,
        screenWidth: Int,
        screenHeight: Int,
    ): Pair<Float, Float> {
        val fw = frameWidth.coerceAtLeast(1).toFloat()
        val fh = frameHeight.coerceAtLeast(1).toFloat()
        val sw = screenWidth.coerceAtLeast(1).toFloat()
        val sh = screenHeight.coerceAtLeast(1).toFloat()
        val sx = (x * (sw / fw)).coerceIn(0f, (sw - 1f).coerceAtLeast(0f))
        val sy = (y * (sh / fh)).coerceIn(0f, (sh - 1f).coerceAtLeast(0f))
        return sx to sy
    }
}

sealed class OpenTarget {
    data class Url(val url: String) : OpenTarget()
    data class YoutubeSearch(val query: String) : OpenTarget()
    data class App(val query: String, val preferredPackage: String? = null) : OpenTarget()
}

/** Resolves URLs, YouTube search shorthands, and Arabic/English app aliases. */
object AppAliases {
    private val aliasToPackage = mapOf(
        "youtube" to "com.google.android.youtube",
        "yt" to "com.google.android.youtube",
        "يوتيوب" to "com.google.android.youtube",
        "youtube music" to "com.google.android.apps.youtube.music",
        "يوتيوب ميوزيك" to "com.google.android.apps.youtube.music",
        "chrome" to "com.android.chrome",
        "browser" to "com.android.chrome",
        "كروم" to "com.android.chrome",
        "متصفح" to "com.android.chrome",
        "المتصفح" to "com.android.chrome",
        "whatsapp" to "com.whatsapp",
        "واتساب" to "com.whatsapp",
        "واتس" to "com.whatsapp",
        "telegram" to "org.telegram.messenger",
        "تليجرام" to "org.telegram.messenger",
        "تلجرام" to "org.telegram.messenger",
        "تيليجرام" to "org.telegram.messenger",
        "instagram" to "com.instagram.android",
        "انستقرام" to "com.instagram.android",
        "إنستغرام" to "com.instagram.android",
        "انستغرام" to "com.instagram.android",
        "maps" to "com.google.android.apps.maps",
        "google maps" to "com.google.android.apps.maps",
        "خرائط" to "com.google.android.apps.maps",
        "الخرائط" to "com.google.android.apps.maps",
        "ماب" to "com.google.android.apps.maps",
        "settings" to "android.settings.SETTINGS",
        "اعدادات" to "android.settings.SETTINGS",
        "إعدادات" to "android.settings.SETTINGS",
        "الاعدادات" to "android.settings.SETTINGS",
        "الإعدادات" to "android.settings.SETTINGS",
        "google" to "com.google.android.googlequicksearchbox",
        "جوجل" to "com.google.android.googlequicksearchbox",
        "قوقل" to "com.google.android.googlequicksearchbox",
        "gmail" to "com.google.android.gm",
        "جيميل" to "com.google.android.gm",
        "بريد" to "com.google.android.gm",
        "play store" to "com.android.vending",
        "متجر" to "com.android.vending",
        "بلاي ستور" to "com.android.vending",
        "clock" to "com.google.android.deskclock",
        "ساعة" to "com.google.android.deskclock",
        "الساعة" to "com.google.android.deskclock",
        "calculator" to "com.google.android.calculator",
        "حاسبة" to "com.google.android.calculator",
        "الحاسبة" to "com.google.android.calculator",
        "camera" to "com.android.camera",
        "كاميرا" to "com.android.camera",
        "الكاميرا" to "com.android.camera",
        "files" to "com.google.android.apps.nbu.files",
        "ملفات" to "com.google.android.apps.nbu.files",
        "الملفات" to "com.google.android.apps.nbu.files",
    )

    fun youtubeSearchUrl(query: String): String {
        val encoded = URLEncoder.encode(query.trim(), StandardCharsets.UTF_8.name())
        return "https://www.youtube.com/results?search_query=$encoded"
    }

    fun resolve(rawTarget: String): OpenTarget {
        val trimmed = rawTarget.trim()
        val lower = trimmed.lowercase()

        // Explicit YouTube search shorthands (`youtube:cats`, `yt:cats`, `youtube search cats`, `يوتيوب بحث ...`)
        Regex("""^(?:youtube|yt)\s*:\s*(.+)$""", RegexOption.IGNORE_CASE).find(trimmed)?.let { m ->
            val q = m.groupValues[1].trim()
            if (q.isNotEmpty()) return OpenTarget.YoutubeSearch(q)
        }
        Regex("""^(?:youtube|yt)\s+search\s+(?:for\s+)?(.+)$""", RegexOption.IGNORE_CASE).find(trimmed)?.let { m ->
            val q = m.groupValues[1].trim()
            if (q.isNotEmpty()) return OpenTarget.YoutubeSearch(q)
        }
        Regex("""^search\s+(?:on\s+)?(?:youtube|yt)\s+(?:for\s+)?(.+)$""", RegexOption.IGNORE_CASE).find(trimmed)?.let { m ->
            val q = m.groupValues[1].trim()
            if (q.isNotEmpty()) return OpenTarget.YoutubeSearch(q)
        }
        Regex("""^(?:يوتيوب)\s+(?:بحث|ابحث عن|سيرش)\s+(.+)$""").find(trimmed)?.let { m ->
            val q = m.groupValues[1].trim()
            if (q.isNotEmpty()) return OpenTarget.YoutubeSearch(q)
        }

        if (lower.startsWith("http://") || lower.startsWith("https://") || lower.startsWith("vnd.youtube:")) {
            return OpenTarget.Url(trimmed)
        }
        if (lower.startsWith("www.")) {
            return OpenTarget.Url("https://$trimmed")
        }

        val normalized = lower.replace(Regex("""\s+"""), " ")
        return OpenTarget.App(query = trimmed, preferredPackage = aliasToPackage[normalized])
    }
}

object MediaCodec {
    /** Encode binary frame `[1B kind][8B BE f64 ts][4B BE u32 seq][payload]` (matches media.rs). */
    fun encode(kind: MediaKind, tsSeconds: Double, seq: Int, payload: ByteArray): ByteArray {
        val buf = ByteBuffer.allocate(MEDIA_HEADER_BYTES + payload.size).order(ByteOrder.BIG_ENDIAN)
        buf.put(kind.byte)
        buf.putDouble(tsSeconds)
        buf.putInt(seq)
        buf.put(payload)
        return buf.array()
    }
}

object ProtocolEnvelope {
    fun build(type: String, data: JSONObject, session: String? = null, id: String? = null, ts: Double? = null): String {
        val obj = JSONObject()
        obj.put("type", type)
        if (id != null) obj.put("id", id)
        if (session != null) obj.put("session", session)
        if (ts != null) obj.put("ts", ts)
        obj.put("data", data)
        return obj.toString()
    }

    fun parse(raw: String): JSONObject = JSONObject(raw)
}

data class AxNodeRaw(
    val index: Int,
    val parentIndex: Int?,
    val className: String,
    val text: String?,
    val contentDesc: String?,
    val viewId: String?,
    val enabled: Boolean,
    val isPassword: Boolean,
    val x: Int,
    val y: Int,
    val w: Int,
    val h: Int,
    val clickable: Boolean = false,
    val editable: Boolean = false,
    val scrollable: Boolean = false,
    val focused: Boolean = false,
)

data class AxElement(
    val n: Int,
    val role: String,
    val title: String?,
    val label: String?,
    val viewId: String?,
    val enabled: Boolean,
    val x: Int,
    val y: Int,
    val w: Int,
    val h: Int,
    val clickable: Boolean = false,
    val editable: Boolean = false,
    val scrollable: Boolean = false,
    val focused: Boolean = false,
    val rawIndex: Int = -1,
) {
    /** Matches `src/windolive/elements.py:parse_table` (`n` Int + `id` String?). */
    fun toJson(): JSONObject = JSONObject().apply {
        put("n", n)
        put("role", role)
        if (!title.isNullOrBlank()) put("title", title)
        if (!label.isNullOrBlank()) put("label", label)
        if (!viewId.isNullOrBlank()) put("id", viewId)
        if (!enabled) put("enabled", false)
        put("x", x)
        put("y", y)
        put("w", w)
        put("h", h)
    }

    fun toPromptLine(): String {
        val lbl = listOfNotNull(title, label).firstOrNull()?.replace("\n", " ")?.take(80).orEmpty()
        val flags = buildList {
            if (editable) add("edit")
            if (clickable) add("tap")
            if (scrollable) add("scroll")
            if (focused) add("focus")
            if (!enabled) add("disabled")
        }
        val flagText = if (flags.isNotEmpty()) " [${flags.joinToString(",")}]" else ""
        return "#$n $role \"$lbl\"$flagText @${x + w / 2},${y + h / 2}"
    }
}

object AxTreeFilter {
    fun normalizeRole(className: String): String {
        val lower = className.lowercase()
        return when {
            lower.contains("edittext") || lower.contains("autocomplete") -> "field"
            lower.contains("checkbox") -> "checkbox"
            lower.contains("radiobutton") -> "radio"
            lower.contains("switch") || lower.contains("togglebutton") -> "checkbox"
            lower.contains("seekbar") || lower.contains("slider") -> "slider"
            lower.contains("button") || lower.contains("floatingactionbutton") -> "button"
            lower.contains("webview") -> "document"
            lower.contains("tab") -> "tab"
            lower.contains("spinner") -> "combobox"
            lower.contains("imageview") || lower.contains("imagebutton") -> "image"
            lower.contains("textview") -> "text"
            else -> "group"
        }
    }

    /**
     * Strictly omit password fields and ALL of their descendants before anything leaves the device.
     */
    fun filterNodes(rawNodes: List<AxNodeRaw>, maxElements: Int = 250): List<AxElement> {
        val blocked = mutableSetOf<Int>()
        val result = mutableListOf<AxElement>()
        var nextId = 1
        for (node in rawNodes) {
            if (node.parentIndex != null && node.parentIndex in blocked) {
                blocked.add(node.index)
                continue
            }
            if (node.isPassword || node.className.contains("password", ignoreCase = true)) {
                blocked.add(node.index)
                continue
            }
            if (node.w <= 1 || node.h <= 1) continue
            val role = normalizeRole(node.className)
            val hasInfo = !node.text.isNullOrBlank() ||
                !node.contentDesc.isNullOrBlank() ||
                node.clickable ||
                node.editable ||
                node.scrollable ||
                role != "group"
            if (!hasInfo) continue
            result.add(
                AxElement(
                    n = nextId++,
                    role = role,
                    title = node.text,
                    label = node.contentDesc,
                    viewId = node.viewId,
                    enabled = node.enabled,
                    x = node.x,
                    y = node.y,
                    w = node.w,
                    h = node.h,
                    clickable = node.clickable,
                    editable = node.editable,
                    scrollable = node.scrollable,
                    focused = node.focused,
                    rawIndex = node.index,
                ),
            )
            if (result.size >= maxElements) break
        }
        return result
    }

    fun toJsonArray(elements: List<AxElement>): JSONArray = JSONArray().apply {
        elements.forEach { put(it.toJson()) }
    }
}

sealed class ParsedCommand {
    data class Click(val x: Float, val y: Float) : ParsedCommand()
    data class DoubleClick(val x: Float, val y: Float) : ParsedCommand()
    data class LongPress(val x: Float, val y: Float) : ParsedCommand()
    data class LongPressElement(val id: Int) : ParsedCommand()
    data class Drag(val x1: Float, val y1: Float, val x2: Float, val y2: Float) : ParsedCommand()
    data class Scroll(val x: Float, val y: Float, val dx: Float, val dy: Float) : ParsedCommand()
    data class TypeText(val text: String) : ParsedCommand()
    data class TypeElement(val id: Int, val text: String) : ParsedCommand()
    data class PressElement(val id: Int) : ParsedCommand()
    data class PressKey(val key: String) : ParsedCommand()
    data class Open(val target: String) : ParsedCommand()
    data class Wait(val ms: Long) : ParsedCommand()
    data class Say(val text: String) : ParsedCommand()
    data class Done(val summary: String) : ParsedCommand()
    data class Unknown(val raw: String) : ParsedCommand()

    /** True if executing this command actually touches/opens UI on the device. */
    fun isDeviceAction(): Boolean = when (this) {
        is Click, is DoubleClick, is LongPress, is LongPressElement,
        is Drag, is Scroll, is TypeText, is TypeElement,
        is PressElement, is PressKey, is Open,
        -> true
        is Wait, is Say, is Done, is Unknown -> false
    }
}

object CommandParser {
    private fun unquote(s: String): String {
        val trimmed = s.trim()
        val body = if (trimmed.length >= 2 &&
            ((trimmed.first() == '"' && trimmed.last() == '"') || (trimmed.first() == '\'' && trimmed.last() == '\''))
        ) {
            trimmed.substring(1, trimmed.length - 1)
        } else {
            trimmed
        }
        return body.replace("\\\"", "\"").replace("\\n", "\n").replace("\\t", "\t").replace("\\\\", "\\")
    }

    /** Strips markdown bullets, numbered prefixes, inline backticks, and code fences emitted by LLMs. */
    fun cleanLine(rawLine: String): String {
        var line = rawLine.trim()
        if (line.isEmpty() || line.startsWith("```")) return ""
        line = line.replace(Regex("""^(?:[-*•]|\d+[.)])\s+"""), "").trim()
        if (line.startsWith('`') && line.endsWith('`') && line.length >= 2) {
            line = line.substring(1, line.length - 1).trim()
        }
        return line
    }

    fun parse(rawLine: String): ParsedCommand {
        val line = cleanLine(rawLine)
        if (line.isEmpty()) return ParsedCommand.Unknown(rawLine.trim())

        Regex("""^(?:click|tap)\s+(\d+(?:\.\d+)?)\s+(\d+(?:\.\d+)?)""", RegexOption.IGNORE_CASE).find(line)?.let { m ->
            return ParsedCommand.Click(m.groupValues[1].toFloat(), m.groupValues[2].toFloat())
        }
        Regex("""^double(?:_click)?\s+(\d+(?:\.\d+)?)\s+(\d+(?:\.\d+)?)""", RegexOption.IGNORE_CASE).find(line)?.let { m ->
            return ParsedCommand.DoubleClick(m.groupValues[1].toFloat(), m.groupValues[2].toFloat())
        }
        Regex("""^long_?press\s+#(\d+)""", RegexOption.IGNORE_CASE).find(line)?.let { m ->
            return ParsedCommand.LongPressElement(m.groupValues[1].toInt())
        }
        Regex("""^long_?press\s+(\d+(?:\.\d+)?)\s+(\d+(?:\.\d+)?)""", RegexOption.IGNORE_CASE).find(line)?.let { m ->
            return ParsedCommand.LongPress(m.groupValues[1].toFloat(), m.groupValues[2].toFloat())
        }
        Regex(
            """^drag\s+(\d+(?:\.\d+)?)\s+(\d+(?:\.\d+)?)\s+(\d+(?:\.\d+)?)\s+(\d+(?:\.\d+)?)""",
            RegexOption.IGNORE_CASE,
        ).find(line)?.let { m ->
            return ParsedCommand.Drag(
                m.groupValues[1].toFloat(),
                m.groupValues[2].toFloat(),
                m.groupValues[3].toFloat(),
                m.groupValues[4].toFloat(),
            )
        }
        Regex(
            """^scroll\s+(\d+(?:\.\d+)?)\s+(\d+(?:\.\d+)?)\s+(-?\d+(?:\.\d+)?)\s+(-?\d+(?:\.\d+)?)""",
            RegexOption.IGNORE_CASE,
        ).find(line)?.let { m ->
            return ParsedCommand.Scroll(
                m.groupValues[1].toFloat(),
                m.groupValues[2].toFloat(),
                m.groupValues[3].toFloat(),
                m.groupValues[4].toFloat(),
            )
        }
        Regex("""^type\s+#(\d+)\s+(".*"|'.*')$""", RegexOption.IGNORE_CASE).find(line)?.let { m ->
            return ParsedCommand.TypeElement(m.groupValues[1].toInt(), unquote(m.groupValues[2]))
        }
        Regex("""^type\s+(".*"|'.*')$""", RegexOption.IGNORE_CASE).find(line)?.let { m ->
            return ParsedCommand.TypeText(unquote(m.groupValues[1]))
        }
        Regex("""^(?:press|click|tap)\s+#(\d+)""", RegexOption.IGNORE_CASE).find(line)?.let { m ->
            return ParsedCommand.PressElement(m.groupValues[1].toInt())
        }
        Regex("""^press\s+(\S+)""", RegexOption.IGNORE_CASE).find(line)?.let { m ->
            return ParsedCommand.PressKey(m.groupValues[1].lowercase())
        }
        Regex("""^open\s+(".*"|'.*')$""", RegexOption.IGNORE_CASE).find(line)?.let { m ->
            return ParsedCommand.Open(unquote(m.groupValues[1]))
        }
        Regex("""^open\s+(\S.*)$""", RegexOption.IGNORE_CASE).find(line)?.let { m ->
            return ParsedCommand.Open(unquote(m.groupValues[1]))
        }
        Regex("""^wait\s+(\d+)""", RegexOption.IGNORE_CASE).find(line)?.let { m ->
            return ParsedCommand.Wait(m.groupValues[1].toLong().coerceIn(0L, 10_000L))
        }
        Regex("""^say\s+(".*"|'.*')$""", RegexOption.IGNORE_CASE).find(line)?.let { m ->
            return ParsedCommand.Say(unquote(m.groupValues[1]))
        }
        Regex("""^done\s+(".*"|'.*')$""", RegexOption.IGNORE_CASE).find(line)?.let { m ->
            return ParsedCommand.Done(unquote(m.groupValues[1]))
        }
        return ParsedCommand.Unknown(line)
    }

    fun parseBatch(rawText: String): List<ParsedCommand> =
        rawText.lines()
            .map { parse(it) }
            .filter { it !is ParsedCommand.Unknown }
}

/**
 * Tracks a live streaming speech transcript and emits completed clauses immediately
 * as sentence/clause delimiters arrive (Arabic + English).
 */
class ClauseStreamTracker {
    private var committedLength: Int = 0
    private val delimiters = setOf('.', '!', '?', '؟', '،', ',', ';', '؛', '\n')

    fun onPartial(fullTranscript: String): List<String> {
        if (fullTranscript.length <= committedLength) {
            if (fullTranscript.length < committedLength) committedLength = 0
            return emptyList()
        }
        val suffix = fullTranscript.substring(committedLength)
        val emitted = mutableListOf<String>()
        var lastCut = 0
        for (i in suffix.indices) {
            if (suffix[i] in delimiters) {
                val candidate = suffix.substring(lastCut, i).trim()
                if (candidate.count { !it.isWhitespace() } >= 2) {
                    emitted.add(candidate)
                }
                lastCut = i + 1
            }
        }
        if (lastCut > 0) {
            committedLength += lastCut
        }
        return emitted
    }

    fun onFinal(fullTranscript: String): List<String> {
        val partialEmitted = onPartial(fullTranscript)
        val tail = if (fullTranscript.length > committedLength) {
            fullTranscript.substring(committedLength).trim()
        } else {
            ""
        }
        committedLength = 0
        return if (tail.count { !it.isWhitespace() } >= 2) {
            partialEmitted + tail
        } else {
            partialEmitted
        }
    }

    fun uncommitted(fullTranscript: String): String {
        if (fullTranscript.length <= committedLength) return ""
        return fullTranscript.substring(committedLength).trim()
    }

    fun reset() {
        committedLength = 0
    }
}

/** Accumulates streamed SSE text deltas and emits complete newline-terminated lines immediately. */
class SseLineAccumulator {
    private val buffer = StringBuilder()

    fun pushChunk(delta: String): List<String> {
        if (delta.isEmpty()) return emptyList()
        buffer.append(delta)
        val lines = mutableListOf<String>()
        while (true) {
            val nl = buffer.indexOf("\n")
            if (nl < 0) break
            val line = buffer.substring(0, nl).trimEnd('\r')
            buffer.delete(0, nl + 1)
            lines.add(line)
        }
        return lines
    }

    fun flush(): List<String> {
        if (buffer.isEmpty()) return emptyList()
        val tail = buffer.toString().trimEnd('\r')
        buffer.setLength(0)
        return if (tail.isNotBlank()) listOf(tail) else emptyList()
    }
}
