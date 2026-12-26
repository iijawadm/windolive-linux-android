package io.linuxlive.android.client

import android.util.Base64
import io.linuxlive.android.accessibility.LinuxLiveAccessibilityService
import io.linuxlive.android.protocol.CommandParser
import io.linuxlive.android.protocol.ParsedCommand
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.json.JSONArray
import org.json.JSONObject

data class DirectAiResult(
    val reply: String,
    val commands: List<String>,
)

/**
 * Lightweight standalone AI client (Gemini REST or OpenAI-compatible Chat Completions)
 * so LinuxLive can operate directly on Android without requiring a tethered PC brain.
 */
class DirectAiClient {
    private val http = OkHttpClient.Builder()
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(45, TimeUnit.SECONDS)
        .build()

    private val jsonType = "application/json; charset=utf-8".toMediaType()

    private fun buildSystemPrompt(elementsSummary: String, mode: String): String = buildString {
        appendLine("You are LinuxLive, a safe Android screen & voice agent. Reply concisely in the user's language (Arabic or English).")
        appendLine("Current mode: $mode. When mode is dry-run or guide, plan actions without claiming you executed them.")
        appendLine("You may emit optional action lines using ONLY:")
        appendLine("click X Y | double X Y | drag X1 Y1 X2 Y2 | scroll X Y DX DY | press #N | type #N \"text\" | press back|home|recents|notifications | open \"App or URL\" | wait MS | say \"text\" | done \"summary\"")
        appendLine("Never interact with password fields.")
        if (elementsSummary.isNotBlank()) {
            appendLine("Visible screen elements:")
            appendLine(elementsSummary.take(4000))
        }
    }

    suspend fun ask(
        provider: DirectProvider,
        baseUrl: String,
        model: String,
        apiKey: String,
        prompt: String,
        mode: String,
        frameWidth: Int,
        frameHeight: Int,
    ): Result<DirectAiResult> = withContext(Dispatchers.IO) {
        runCatching {
            val svc = LinuxLiveAccessibilityService.instance
            val frame = svc?.captureJpeg(maxEdge = 1024, quality = 72)
            val elements = svc?.readElementTable(frame?.width ?: frameWidth, frame?.height ?: frameHeight).orEmpty()
            val summary = elements.take(80).joinToString("\n") { el ->
                val lbl = listOfNotNull(el.title, el.label).firstOrNull().orEmpty()
                "#${el.n} ${el.role} \"$lbl\" @${el.x + el.w / 2},${el.y + el.h / 2}"
            }
            val sysPrompt = buildSystemPrompt(summary, mode)
            val rawText = when (provider) {
                DirectProvider.GEMINI -> callGemini(baseUrl, model, apiKey, sysPrompt, prompt, frame?.jpeg)
                DirectProvider.OPENAI_COMPAT -> callOpenAiCompat(baseUrl, model, apiKey, sysPrompt, prompt, frame?.jpeg)
            }
            val cmds = rawText.lines()
                .map { it.trim() }
                .filter { line -> CommandParser.parse(line) !is ParsedCommand.Unknown }
            val say = if (cmds.isNotEmpty()) {
                cmds.map { CommandParser.parse(it) }
                    .filterIsInstance<ParsedCommand.Say>()
                    .lastOrNull()?.text
                    ?: rawText.lines().firstOrNull { it.isNotBlank() }?.take(300).orEmpty()
            } else {
                rawText.trim().take(600)
            }
            DirectAiResult(reply = say.ifBlank { "Done." }, commands = cmds)
        }
    }

    private fun callGemini(
        baseUrl: String,
        model: String,
        apiKey: String,
        systemPrompt: String,
        userPrompt: String,
        jpeg: ByteArray?,
    ): String {
        val cleanBase = baseUrl.trim().trimEnd('/')
        val cleanModel = model.trim().ifBlank { DirectProvider.GEMINI.defaultModel }
        val url = "$cleanBase/v1beta/models/$cleanModel:generateContent?key=${apiKey.trim()}"
        val parts = JSONArray().apply {
            put(JSONObject().put("text", userPrompt))
            if (jpeg != null && jpeg.isNotEmpty()) {
                put(
                    JSONObject().put(
                        "inlineData",
                        JSONObject()
                            .put("mimeType", "image/jpeg")
                            .put("data", Base64.encodeToString(jpeg, Base64.NO_WRAP)),
                    ),
                )
            }
        }
        val body = JSONObject()
            .put("systemInstruction", JSONObject().put("parts", JSONArray().put(JSONObject().put("text", systemPrompt))))
            .put("contents", JSONArray().put(JSONObject().put("parts", parts)))
            .put("generationConfig", JSONObject().put("temperature", 0.2).put("maxOutputTokens", 512))
        val req = Request.Builder().url(url).post(body.toString().toRequestBody(jsonType)).build()
        http.newCall(req).execute().use { resp ->
            val raw = resp.body?.string().orEmpty()
            if (!resp.isSuccessful) error("HTTP ${resp.code}: ${raw.take(200)}")
            val root = JSONObject(raw)
            val candParts = root.optJSONArray("candidates")
                ?.optJSONObject(0)
                ?.optJSONObject("content")
                ?.optJSONArray("parts")
            return buildString {
                if (candParts != null) {
                    for (i in 0 until candParts.length()) {
                        val t = candParts.optJSONObject(i)?.optString("text").orEmpty()
                        if (t.isNotBlank()) appendLine(t)
                    }
                }
            }.trim()
        }
    }

    private fun callOpenAiCompat(
        baseUrl: String,
        model: String,
        apiKey: String,
        systemPrompt: String,
        userPrompt: String,
        jpeg: ByteArray?,
    ): String {
        val cleanBase = baseUrl.trim().trimEnd('/')
        val url = if (cleanBase.endsWith("/chat/completions")) cleanBase else "$cleanBase/chat/completions"
        val userContent = if (jpeg != null && jpeg.isNotEmpty()) {
            val b64 = Base64.encodeToString(jpeg, Base64.NO_WRAP)
            JSONArray()
                .put(JSONObject().put("type", "text").put("text", userPrompt))
                .put(JSONObject().put("type", "image_url").put("image_url", JSONObject().put("url", "data:image/jpeg;base64,$b64")))
        } else {
            userPrompt
        }
        val messages = JSONArray()
            .put(JSONObject().put("role", "system").put("content", systemPrompt))
            .put(JSONObject().put("role", "user").put("content", userContent))
        val body = JSONObject()
            .put("model", model.trim().ifBlank { DirectProvider.OPENAI_COMPAT.defaultModel })
            .put("messages", messages)
            .put("max_tokens", 512)
        val reqBuilder = Request.Builder().url(url).post(body.toString().toRequestBody(jsonType))
        if (apiKey.isNotBlank()) {
            reqBuilder.header("Authorization", "Bearer ${apiKey.trim()}")
        }
        http.newCall(reqBuilder.build()).execute().use { resp ->
            val raw = resp.body?.string().orEmpty()
            if (!resp.isSuccessful) error("HTTP ${resp.code}: ${raw.take(200)}")
            val root = JSONObject(raw)
            return root.optJSONArray("choices")
                ?.optJSONObject(0)
                ?.optJSONObject("message")
                ?.optString("content")
                .orEmpty()
                .trim()
        }
    }
}
