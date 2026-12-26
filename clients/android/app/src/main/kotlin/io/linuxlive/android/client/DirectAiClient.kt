package io.linuxlive.android.client

import android.util.Base64
import io.linuxlive.android.accessibility.LinuxLiveAccessibilityService
import io.linuxlive.android.protocol.CommandParser
import io.linuxlive.android.protocol.ParsedCommand
import io.linuxlive.android.protocol.SseLineAccumulator
import java.io.BufferedReader
import java.io.InputStreamReader
import java.nio.charset.StandardCharsets
import java.util.concurrent.TimeUnit
import kotlin.coroutines.coroutineContext
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.json.JSONArray
import org.json.JSONObject

data class StepExecutionOutcome(
    val command: ParsedCommand,
    val line: String,
    val ok: Boolean,
    val error: String? = null,
)

data class DirectAiLoopResult(
    val finalReply: String,
    val stepsRun: Int,
    val blockedByDryRun: Boolean,
)

/**
 * Standalone on-device ARTEMIS Flash-style observe -> plan -> act -> verify loop
 * (architecture inspired by google/artemis, Apache-2.0) with SSE streaming so each
 * completed command line executes immediately as it arrives — no PC required.
 */
class DirectAiClient {
    private val http = OkHttpClient.Builder()
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(60, TimeUnit.SECONDS)
        .build()

    private val jsonType = "application/json; charset=utf-8".toMediaType()

    private fun buildSystemPrompt(
        mode: String,
        activeApp: String,
        frameW: Int,
        frameH: Int,
        elementsSummary: String,
        history: List<String>,
        step: Int,
        maxSteps: Int,
    ): String = buildString {
        appendLine("You are LinuxLive powered by an ARTEMIS Flash mobile agent loop on Android.")
        appendLine("Reply concisely in the user's language (Arabic or English). Current step: $step/$maxSteps.")
        appendLine("Current mode: $mode. When mode is dry-run or guide, emit the planned action lines in ONE turn and DO NOT claim you already executed them.")
        appendLine("Active app: ${activeApp.ifBlank { "unknown" }}. Screenshot coordinate space: ${frameW}x${frameH}.")
        appendLine()
        appendLine("Emit plain action lines immediately, one per line (no markdown bullets, no code fences):")
        appendLine("open \"App or URL or youtube:QUERY\"")
        appendLine("press #N | long_press #N | type #N \"text\" | type \"text\"")
        appendLine("click X Y | double X Y | long_press X Y | drag X1 Y1 X2 Y2 | scroll X Y DX DY")
        appendLine("press enter | press search | press back | press home | press recents | press notifications")
        appendLine("wait MS | say \"message\" | done \"short completion summary\"")
        appendLine()
        appendLine("Rules:")
        appendLine("- For YouTube searches (e.g. 'open YouTube and search X'), prefer: open \"youtube:X\" directly — it jumps straight to results in YouTube!")
        appendLine("- Emit each ready action on its own line first so execution starts immediately while streaming.")
        appendLine("- Use #N element indices from the table below whenever available; use click X Y in ${frameW}x${frameH} space only if no element matches.")
        appendLine("- Never interact with password fields.")
        appendLine("- Once the screenshot/app confirms the goal is complete, emit: done \"summary\" (and optionally say \"reply\").")
        if (history.isNotEmpty()) {
            appendLine()
            appendLine("Previous steps taken:")
            history.takeLast(8).forEach { appendLine("- $it") }
        }
        if (elementsSummary.isNotBlank()) {
            appendLine()
            appendLine("Visible UI elements:")
            appendLine(elementsSummary.take(4500))
        }
    }

    suspend fun runFlashLoop(
        provider: DirectProvider,
        baseUrl: String,
        model: String,
        apiKey: String,
        goal: String,
        mode: String,
        frameWidth: Int,
        frameHeight: Int,
        maxSteps: Int = 12,
        onStepStatus: (step: Int, maxSteps: Int, status: String) -> Unit,
        onLog: (tag: String, message: String) -> Unit,
        onExecuteCommands: suspend (rawLines: List<String>, frameW: Int, frameH: Int) -> List<StepExecutionOutcome>,
    ): Result<DirectAiLoopResult> = withContext(Dispatchers.IO) {
        runCatching {
            val isPreviewMode = mode == "dry-run" || mode == "guide"
            val history = mutableListOf<String>()
            var lastReply = ""
            var blockedByDryRun = false
            var executedAnyStep = 0

            val limit = if (isPreviewMode) 1 else maxSteps.coerceIn(1, 20)
            for (step in 1..limit) {
                coroutineContext.ensureActive()
                onStepStatus(step, limit, if (isPreviewMode) "Planning…" else "ARTEMIS Step $step/$limit · Observing…")

                val svc = LinuxLiveAccessibilityService.instance
                val frame = svc?.captureJpeg(maxEdge = 1024, quality = 72)
                val fw = frame?.width ?: svc?.lastFrameWidth ?: frameWidth.coerceAtLeast(1)
                val fh = frame?.height ?: svc?.lastFrameHeight ?: frameHeight.coerceAtLeast(1)
                val appBefore = svc?.activeAppName().orEmpty()
                val elementsBefore = svc?.readElementTable(fw, fh).orEmpty()
                val summary = elementsBefore.take(90).joinToString("\n") { it.toPromptLine() }

                onStepStatus(step, limit, if (isPreviewMode) "Thinking ($model)…" else "ARTEMIS Step $step/$limit · Streaming…")
                val sysPrompt = buildSystemPrompt(mode, appBefore, fw, fh, summary, history, step, limit)
                val userPrompt = if (step == 1) {
                    goal
                } else {
                    "Goal: $goal\nCheck the new screenshot & UI elements after the previous step. Emit the next action line, or done \"...\" if the goal is already complete."
                }

                val streamedOutcomes = mutableListOf<StepExecutionOutcome>()
                var sayFromStream: String? = null
                var doneFromStream: String? = null
                var openedApp = false
                var sawAnyCommand = false
                val fullText = StringBuilder()

                val handleLine: suspend (String) -> Unit = { rawLine ->
                    val clean = CommandParser.cleanLine(rawLine)
                    if (clean.isNotEmpty()) {
                        when (val parsed = CommandParser.parse(clean)) {
                            is ParsedCommand.Say -> {
                                sawAnyCommand = true
                                sayFromStream = parsed.text
                                lastReply = parsed.text
                            }
                            is ParsedCommand.Done -> {
                                sawAnyCommand = true
                                doneFromStream = parsed.summary
                            }
                            is ParsedCommand.Unknown -> Unit
                            else -> {
                                sawAnyCommand = true
                                executedAnyStep = step
                                if (parsed is ParsedCommand.Open) openedApp = true
                                if (isPreviewMode) {
                                    if (parsed.isDeviceAction()) blockedByDryRun = true
                                    val outs = onExecuteCommands(listOf(clean), fw, fh)
                                    streamedOutcomes.addAll(outs)
                                } else {
                                    onStepStatus(step, limit, "ARTEMIS Step $step/$limit · Acting: ${clean.take(40)}")
                                    val outs = onExecuteCommands(listOf(clean), fw, fh)
                                    streamedOutcomes.addAll(outs)
                                }
                            }
                        }
                    }
                }

                val accumulator = SseLineAccumulator()
                val onDelta: (String) -> Unit = { delta ->
                    fullText.append(delta)
                    val completedLines = accumulator.pushChunk(delta)
                    if (completedLines.isNotEmpty()) {
                        runBlocking {
                            for (ln in completedLines) handleLine(ln)
                        }
                    }
                }

                when (provider) {
                    DirectProvider.GEMINI -> streamGemini(baseUrl, model, apiKey, sysPrompt, userPrompt, frame?.jpeg, onDelta)
                    DirectProvider.ANTHROPIC -> streamAnthropic(baseUrl, model, apiKey, sysPrompt, userPrompt, frame?.jpeg, onDelta)
                    DirectProvider.OPENAI,
                    DirectProvider.OPENROUTER,
                    DirectProvider.DEEPSEEK,
                    DirectProvider.OPENAI_COMPAT,
                    -> streamOpenAiCompat(provider, baseUrl, model, apiKey, sysPrompt, userPrompt, frame?.jpeg, onDelta)
                }

                for (tail in accumulator.flush()) {
                    handleLine(tail)
                }

                if (!sawAnyCommand) {
                    val plain = fullText.toString().trim().take(600).ifBlank { "Done." }
                    lastReply = plain
                    onLog("LINUXLIVE", plain)
                    return@runCatching DirectAiLoopResult(plain, executedAnyStep, blockedByDryRun)
                }

                if (streamedOutcomes.isNotEmpty()) {
                    if (isPreviewMode) {
                        val reply = sayFromStream
                            ?: doneFromStream
                            ?: "Planned ${streamedOutcomes.size} step(s) in $mode mode."
                        lastReply = reply
                        onLog("LINUXLIVE", reply)
                        return@runCatching DirectAiLoopResult(reply, executedAnyStep, blockedByDryRun)
                    }

                    delay(if (openedApp) 1150L else 550L)
                    val appAfter = svc?.activeAppName().orEmpty()
                    val changed = appAfter != appBefore
                    streamedOutcomes.forEach { out ->
                        val status = if (out.ok) {
                            "OK" + if (changed) " (app now: $appAfter)" else ""
                        } else {
                            "FAILED: ${out.error ?: "unknown"}"
                        }
                        history.add("Step $step: `${out.line}` -> $status")
                    }
                    if (doneFromStream != null && streamedOutcomes.all { it.ok }) {
                        val finalMsg = doneFromStream.ifBlank { lastReply.ifBlank { "Done." } }
                        lastReply = finalMsg
                        onLog("LINUXLIVE", finalMsg)
                        return@runCatching DirectAiLoopResult(finalMsg, executedAnyStep, blockedByDryRun)
                    }
                } else if (doneFromStream != null) {
                    val finalMsg = doneFromStream.ifBlank { lastReply.ifBlank { "Done." } }
                    lastReply = finalMsg
                    onLog("LINUXLIVE", finalMsg)
                    return@runCatching DirectAiLoopResult(finalMsg, executedAnyStep, blockedByDryRun)
                } else if (sayFromStream != null) {
                    onLog("LINUXLIVE", sayFromStream)
                    return@runCatching DirectAiLoopResult(sayFromStream, executedAnyStep, blockedByDryRun)
                }
            }

            val fallback = lastReply.ifBlank { "Completed $executedAnyStep ARTEMIS step(s)." }
            onLog("LINUXLIVE", fallback)
            DirectAiLoopResult(fallback, executedAnyStep, blockedByDryRun)
        }
    }

    private fun streamGemini(
        baseUrl: String,
        model: String,
        apiKey: String,
        systemPrompt: String,
        userPrompt: String,
        jpeg: ByteArray?,
        onDelta: (String) -> Unit,
    ) {
        val cleanBase = baseUrl.trim().trimEnd('/')
        val cleanModel = model.trim().ifBlank { DirectProvider.GEMINI.defaultModel }.removePrefix("models/")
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
        val payload = body.toString().toRequestBody(jsonType)

        val sseUrl = "$cleanBase/v1beta/models/$cleanModel:streamGenerateContent?alt=sse&key=${apiKey.trim()}"
        val sseReq = Request.Builder().url(sseUrl).post(payload).build()
        http.newCall(sseReq).execute().use { resp ->
            if (resp.isSuccessful) {
                val reader = BufferedReader(InputStreamReader(resp.body?.byteStream() ?: return, StandardCharsets.UTF_8))
                while (true) {
                    val line = reader.readLine() ?: break
                    if (!line.startsWith("data:")) continue
                    val data = line.removePrefix("data:").trim()
                    if (data.isEmpty() || data == "[DONE]") continue
                    val chunk = runCatching { JSONObject(data) }.getOrNull() ?: continue
                    val candParts = chunk.optJSONArray("candidates")
                        ?.optJSONObject(0)
                        ?.optJSONObject("content")
                        ?.optJSONArray("parts")
                        ?: continue
                    for (i in 0 until candParts.length()) {
                        val t = candParts.optJSONObject(i)?.optString("text").orEmpty()
                        if (t.isNotEmpty()) onDelta(t)
                    }
                }
                return
            }
            if (resp.code != 400 && resp.code != 404) {
                val raw = resp.body?.string().orEmpty()
                error("HTTP ${resp.code}: ${raw.take(240)}")
            }
        }

        // Fallback to non-streaming generateContent if SSE endpoint returned 400/404.
        val url = "$cleanBase/v1beta/models/$cleanModel:generateContent?key=${apiKey.trim()}"
        val req = Request.Builder().url(url).post(payload).build()
        http.newCall(req).execute().use { resp ->
            val raw = resp.body?.string().orEmpty()
            if (!resp.isSuccessful) error("HTTP ${resp.code}: ${raw.take(240)}")
            val root = JSONObject(raw)
            val candParts = root.optJSONArray("candidates")
                ?.optJSONObject(0)
                ?.optJSONObject("content")
                ?.optJSONArray("parts")
            if (candParts != null) {
                for (i in 0 until candParts.length()) {
                    val t = candParts.optJSONObject(i)?.optString("text").orEmpty()
                    if (t.isNotEmpty()) onDelta(t)
                }
            }
        }
    }

    private fun streamAnthropic(
        baseUrl: String,
        model: String,
        apiKey: String,
        systemPrompt: String,
        userPrompt: String,
        jpeg: ByteArray?,
        onDelta: (String) -> Unit,
    ) {
        val cleanBase = baseUrl.trim().trimEnd('/')
        val url = if (cleanBase.endsWith("/messages")) cleanBase else "$cleanBase/messages"
        val content = JSONArray().apply {
            if (jpeg != null && jpeg.isNotEmpty()) {
                put(
                    JSONObject()
                        .put("type", "image")
                        .put(
                            "source",
                            JSONObject()
                                .put("type", "base64")
                                .put("media_type", "image/jpeg")
                                .put("data", Base64.encodeToString(jpeg, Base64.NO_WRAP)),
                        ),
                )
            }
            put(JSONObject().put("type", "text").put("text", userPrompt))
        }
        val body = JSONObject()
            .put("model", model.trim().ifBlank { DirectProvider.ANTHROPIC.defaultModel })
            .put("max_tokens", 512)
            .put("stream", true)
            .put("system", systemPrompt)
            .put("messages", JSONArray().put(JSONObject().put("role", "user").put("content", content)))
        val req = Request.Builder()
            .url(url)
            .header("x-api-key", apiKey.trim())
            .header("anthropic-version", "2023-06-01")
            .post(body.toString().toRequestBody(jsonType))
            .build()
        http.newCall(req).execute().use { resp ->
            if (!resp.isSuccessful) {
                val raw = resp.body?.string().orEmpty()
                error("HTTP ${resp.code}: ${raw.take(240)}")
            }
            val reader = BufferedReader(InputStreamReader(resp.body?.byteStream() ?: return, StandardCharsets.UTF_8))
            while (true) {
                val line = reader.readLine() ?: break
                if (!line.startsWith("data:")) continue
                val data = line.removePrefix("data:").trim()
                if (data.isEmpty() || data == "[DONE]") continue
                val evt = runCatching { JSONObject(data) }.getOrNull() ?: continue
                if (evt.optString("type") == "content_block_delta") {
                    val t = evt.optJSONObject("delta")?.optString("text").orEmpty()
                    if (t.isNotEmpty()) onDelta(t)
                }
            }
        }
    }

    private fun streamOpenAiCompat(
        provider: DirectProvider,
        baseUrl: String,
        model: String,
        apiKey: String,
        systemPrompt: String,
        userPrompt: String,
        jpeg: ByteArray?,
        onDelta: (String) -> Unit,
    ) {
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
            .put("model", model.trim().ifBlank { provider.defaultModel })
            .put("messages", messages)
            .put("max_tokens", 512)
            .put("stream", true)
        val reqBuilder = Request.Builder().url(url).post(body.toString().toRequestBody(jsonType))
        if (apiKey.isNotBlank()) {
            reqBuilder.header("Authorization", "Bearer ${apiKey.trim()}")
        }
        if (provider == DirectProvider.OPENROUTER) {
            reqBuilder.header("HTTP-Referer", "https://github.com/iijawadm/linuxlive")
            reqBuilder.header("X-Title", "LinuxLive")
        }
        http.newCall(reqBuilder.build()).execute().use { resp ->
            if (!resp.isSuccessful) {
                val raw = resp.body?.string().orEmpty()
                error("HTTP ${resp.code}: ${raw.take(240)}")
            }
            val ct = resp.header("Content-Type").orEmpty()
            if (ct.contains("text/event-stream", ignoreCase = true)) {
                val reader = BufferedReader(InputStreamReader(resp.body?.byteStream() ?: return, StandardCharsets.UTF_8))
                while (true) {
                    val line = reader.readLine() ?: break
                    if (!line.startsWith("data:")) continue
                    val data = line.removePrefix("data:").trim()
                    if (data.isEmpty() || data == "[DONE]") break
                    val chunk = runCatching { JSONObject(data) }.getOrNull() ?: continue
                    val delta = chunk.optJSONArray("choices")
                        ?.optJSONObject(0)
                        ?.optJSONObject("delta")
                        ?.optString("content")
                        .orEmpty()
                    if (delta.isNotEmpty()) onDelta(delta)
                }
            } else {
                val raw = resp.body?.string().orEmpty()
                val root = runCatching { JSONObject(raw) }.getOrNull() ?: return
                val text = root.optJSONArray("choices")
                    ?.optJSONObject(0)
                    ?.optJSONObject("message")
                    ?.optString("content")
                    .orEmpty()
                if (text.isNotEmpty()) onDelta(text)
            }
        }
    }
}
