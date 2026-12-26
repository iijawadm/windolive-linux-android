package io.linuxlive.android.protocol

import java.net.URI
import java.nio.ByteBuffer
import java.nio.ByteOrder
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
            val hasInfo = !node.text.isNullOrBlank() || !node.contentDesc.isNullOrBlank() || role != "group"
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
}

object CommandParser {
    private fun unquote(s: String): String {
        val trimmed = s.trim()
        val body = if (trimmed.length >= 2 && trimmed.first() == '"' && trimmed.last() == '"') {
            trimmed.substring(1, trimmed.length - 1)
        } else {
            trimmed
        }
        return body.replace("\\\"", "\"").replace("\\n", "\n").replace("\\t", "\t").replace("\\\\", "\\")
    }

    fun parse(rawLine: String): ParsedCommand {
        val line = rawLine.trim()
        if (line.isEmpty()) return ParsedCommand.Unknown(line)

        Regex("""^click\s+(\d+(?:\.\d+)?)\s+(\d+(?:\.\d+)?)""", RegexOption.IGNORE_CASE).find(line)?.let { m ->
            return ParsedCommand.Click(m.groupValues[1].toFloat(), m.groupValues[2].toFloat())
        }
        Regex("""^double\s+(\d+(?:\.\d+)?)\s+(\d+(?:\.\d+)?)""", RegexOption.IGNORE_CASE).find(line)?.let { m ->
            return ParsedCommand.DoubleClick(m.groupValues[1].toFloat(), m.groupValues[2].toFloat())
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
        Regex("""^type\s+#(\d+)\s+(".*")$""", RegexOption.IGNORE_CASE).find(line)?.let { m ->
            return ParsedCommand.TypeElement(m.groupValues[1].toInt(), unquote(m.groupValues[2]))
        }
        Regex("""^type\s+(".*")$""", RegexOption.IGNORE_CASE).find(line)?.let { m ->
            return ParsedCommand.TypeText(unquote(m.groupValues[1]))
        }
        Regex("""^press\s+#(\d+)""", RegexOption.IGNORE_CASE).find(line)?.let { m ->
            return ParsedCommand.PressElement(m.groupValues[1].toInt())
        }
        Regex("""^press\s+(\S+)""", RegexOption.IGNORE_CASE).find(line)?.let { m ->
            return ParsedCommand.PressKey(m.groupValues[1])
        }
        Regex("""^open\s+(".*")$""", RegexOption.IGNORE_CASE).find(line)?.let { m ->
            return ParsedCommand.Open(unquote(m.groupValues[1]))
        }
        Regex("""^wait\s+(\d+)""", RegexOption.IGNORE_CASE).find(line)?.let { m ->
            return ParsedCommand.Wait(m.groupValues[1].toLong().coerceIn(0L, 10_000L))
        }
        Regex("""^say\s+(".*")$""", RegexOption.IGNORE_CASE).find(line)?.let { m ->
            return ParsedCommand.Say(unquote(m.groupValues[1]))
        }
        Regex("""^done\s+(".*")$""", RegexOption.IGNORE_CASE).find(line)?.let { m ->
            return ParsedCommand.Done(unquote(m.groupValues[1]))
        }
        return ParsedCommand.Unknown(line)
    }
}
