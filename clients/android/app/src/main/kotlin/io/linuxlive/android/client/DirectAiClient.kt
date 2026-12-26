package io.linuxlive.android.client

import android.util.Base64
import io.linuxlive.android.accessibility.LinuxLiveAccessibilityService
import io.linuxlive.android.protocol.CommandParser
import io.linuxlive.android.protocol.ParsedCommand
import java.util.concurrent.TimeUnit
import kotlin.coroutines.coroutineContext
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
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
 * (architecture inspired by google/artemis, Apache-2.0) running directly over
 * Gemini REST or OpenAI-compatible vision APIs with no PC required.
 */
class DirectAiClient {
    private val http = OkHttpClient.Builder()
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(45, TimeUnit.SECONDS)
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
        appendLine("Emit plain action lines using ONLY this grammar (no markdown bullets, no code fences):")
        appendLine("open \"App or URL or youtube:QUERY\"")
        appendLine("press #N | long_press #N | type #N \"text\" | type \"text\"")
        appendLine("click X Y | double X Y | long_press X Y | drag X1 Y1 X2 Y2 | scroll X Y DX DY")
        appendLine("press enter | press search | press back | press home | press recents | press notifications")
        appendLine("wait MS | say \"message\" | done \"short completion summary\"")
        appendLine()
        appendLine("Rules:")
        appendLine("- For YouTube searches (e.g. 'open YouTube and search X'), prefer: open \"youtube:X\" directly — it jumps straight to results in YouTube!")
        appendLine("- Otherwise emit 1 small atomic step (or type + press enter) per turn, because the screen is re-observed after every turn.")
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

                onStepStatus(step, limit, if (isPreviewMode) "Thinking ($model)…" else "ARTEMIS Step $step/$limit · Planning…")
                val sysPrompt = buildSystemPrompt(mode, appBefore, fw, fh, summary, history, step, limit)
                val userPrompt = if (step == 1) {
                    goal
                } else {
                    "Goal: $goal\nCheck the new screenshot & UI elements after the previous step. Emit the next action line, or done \"...\" if the goal is already complete."
                }
                val rawText = when (provider) {
                    DirectProvider.GEMINI -> callGemini(baseUrl, model, apiKey, sysPrompt, userPrompt, frame?.jpeg)
                    DirectProvider.OPENAI_COMPAT -> callOpenAiCompat(baseUrl, model, apiKey, sysPrompt, userPrompt, frame?.jpeg)
                }

                val actionLines = rawText.lines()
                    .map { CommandParser.cleanLine(it) }
                    .filter { it.isNotEmpty() && CommandParser.parse(it) !is ParsedCommand.Unknown }

                if (actionLines.isEmpty()) {
                    val plain = rawText.trim().take(600).ifBlank { "Done." }
                    lastReply = plain
                    onLog("LINUXLIVE", plain)
                    return@runCatching DirectAiLoopResult(plain, executedAnyStep, blockedByDryRun)
                }

                val parsedList = actionLines.map { it to CommandParser.parse(it) }
                val doneCmd = parsedList.map { it.second }.filterIsInstance<ParsedCommand.Done>().lastOrNull()
                val sayCmd = parsedList.map { it.second }.filterIsInstance<ParsedCommand.Say>().lastOrNull()
                if (sayCmd != null) {
                    lastReply = sayCmd.text
                }

                val executableLines = parsedList
                    .filter { (_, cmd) -> cmd !is ParsedCommand.Say && cmd !is ParsedCommand.Done }
                    .map { it.first }

                if (executableLines.isNotEmpty()) {
                    executedAnyStep = step
                    if (isPreviewMode) {
                        blockedByDryRun = executableLines.any { CommandParser.parse(it).isDeviceAction() }
                    }
                    onStepStatus(step, limit, "ARTEMIS Step $step/$limit · Acting…")
                    val outcomes = onExecuteCommands(executableLines, fw, fh)
                    val waitMs = if (executableLines.any { it.startsWith("open ", ignoreCase = true) }) 1200L else 600L

                    if (isPreviewMode) {
                        val reply = sayCmd?.text
                            ?: doneCmd?.summary
                            ?: "Planned ${executableLines.size} step(s) in $mode mode."
                        lastReply = reply
                        onLog("LINUXLIVE", reply)
                        return@runCatching DirectAiLoopResult(reply, executedAnyStep, blockedByDryRun)
                    }

                    delay(waitMs)
                    val appAfter = svc?.activeAppName().orEmpty()
                    val changed = appAfter != appBefore
                    outcomes.forEach { out ->
                        val status = if (out.ok) {
                            "OK" + if (changed) " (app now: $appAfter)" else ""
                        } else {
                            "FAILED: ${out.error ?: "unknown"}"
                        }
                        history.add("Step $step: `${out.line}` -> $status")
                    }
                    // If the model emitted both an executable step AND done "..." in the same turn, honor done after executing!
                    if (doneCmd != null && outcomes.all { it.ok }) {
                        val finalMsg = doneCmd.summary.ifBlank { lastReply.ifBlank { "Done." } }
                        lastReply = finalMsg
                        onLog("LINUXLIVE", finalMsg)
                        return@runCatching DirectAiLoopResult(finalMsg, executedAnyStep, blockedByDryRun)
                    }
                } else if (doneCmd != null) {
                    val finalMsg = doneCmd.summary.ifBlank { lastReply.ifBlank { "Done." } }
                    lastReply = finalMsg
                    onLog("LINUXLIVE", finalMsg)
                    return@runCatching DirectAiLoopResult(finalMsg, executedAnyStep, blockedByDryRun)
                } else if (sayCmd != null) {
                    onLog("LINUXLIVE", sayCmd.text)
                    return@runCatching DirectAiLoopResult(sayCmd.text, executedAnyStep, blockedByDryRun)
                }
            }

            val fallback = lastReply.ifBlank { "Completed $executedAnyStep ARTEMIS step(s)." }
            onLog("LINUXLIVE", fallback)
            DirectAiLoopResult(fallback, executedAnyStep, blockedByDryRun)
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
            if (!resp.isSuccessful) error("HTTP ${resp.code}: ${raw.take(240)}")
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
            if (!resp.isSuccessful) error("HTTP ${resp.code}: ${raw.take(240)}")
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
