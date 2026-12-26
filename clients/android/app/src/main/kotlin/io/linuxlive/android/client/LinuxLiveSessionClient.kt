package io.linuxlive.android.client

import io.linuxlive.android.accessibility.LinuxLiveAccessibilityService
import io.linuxlive.android.protocol.AxTreeFilter
import io.linuxlive.android.protocol.BrainUrlValidator
import io.linuxlive.android.protocol.CommandParser
import io.linuxlive.android.protocol.MediaCodec
import io.linuxlive.android.protocol.MediaKind
import io.linuxlive.android.protocol.ParsedCommand
import io.linuxlive.android.protocol.ProtocolEnvelope
import io.linuxlive.android.protocol.SessionMode
import java.net.InetSocketAddress
import java.net.Socket
import java.net.URI
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import org.json.JSONArray
import org.json.JSONObject

data class LogEntry(
    val id: Long,
    val time: String,
    val tag: String,
    val message: String,
)

data class PendingConfirm(
    val confirmId: String,
    val summary: String,
    val question: String,
)

data class LinuxLiveUiState(
    val connected: Boolean = false,
    val connecting: Boolean = false,
    val busy: Boolean = false,
    val listening: Boolean = false,
    val liveTranscript: String = "",
    val dryRunBlockedAction: Boolean = false,
    val statusText: String = "Disconnected",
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
    val sessionId: String? = null,
    val lastTestResult: String? = null,
    val pendingConfirm: PendingConfirm? = null,
    val timeline: List<LogEntry> = emptyList(),
)

class LinuxLiveSessionClient(
    private val displayWidth: Int,
    private val displayHeight: Int,
    private val onSpeak: (String) -> Unit,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val http = OkHttpClient.Builder()
        .connectTimeout(10, TimeUnit.SECONDS)
        .readTimeout(0, TimeUnit.MILLISECONDS)
        .pingInterval(20, TimeUnit.SECONDS)
        .build()

    private val _state = MutableStateFlow(LinuxLiveUiState())
    val state: StateFlow<LinuxLiveUiState> = _state.asStateFlow()

    @Volatile
    private var socket: WebSocket? = null

    @Volatile
    private var startTimeMs = System.currentTimeMillis()

    @Volatile
    private var lastFrameW = displayWidth.coerceAtLeast(1)

    @Volatile
    private var lastFrameH = displayHeight.coerceAtLeast(1)

    private val seq = AtomicInteger(0)
    private val entryId = AtomicInteger(0)
    private var activeTaskJob: Job? = null
    private val clauseQueue = Channel<Pair<DirectAiClient, String>>(Channel.UNLIMITED)
    private var clauseWorkerStarted = false

    private fun ensureClauseWorker() {
        if (clauseWorkerStarted) return
        clauseWorkerStarted = true
        scope.launch {
            for ((directAi, clause) in clauseQueue) {
                executeDirectAiNow(directAi, clause)
            }
        }
    }

    private fun nowTime(): String = SimpleDateFormat("HH:mm:ss", Locale.US).format(Date())

    private fun elapsedSec(): Double = (System.currentTimeMillis() - startTimeMs).coerceAtLeast(0L) / 1000.0

    fun appendLog(tag: String, message: String) {
        val entry = LogEntry(
            id = entryId.incrementAndGet().toLong(),
            time = nowTime(),
            tag = tag,
            message = message,
        )
        _state.update { it.copy(timeline = (it.timeline + entry).takeLast(140)) }
    }

    fun clearTimeline() {
        _state.update { it.copy(timeline = emptyList(), dryRunBlockedAction = false) }
    }

    fun applyPrefs(p: SavedPrefs) {
        _state.update {
            it.copy(
                brainUrl = p.brainUrl,
                mode = p.mode,
                speakReplies = p.speakReplies,
                allowAllRisks = p.allowAllRisks,
                liveVoiceMode = p.liveVoiceMode,
                themeMode = p.themeMode,
                dynamicColor = p.dynamicColor,
                backendType = p.backendType,
                directProvider = p.directProvider,
                directBaseUrl = p.directBaseUrl,
                directModel = p.directModel,
                directApiKey = p.directApiKey,
            )
        }
    }

    fun snapshotPrefs(): SavedPrefs = _state.value.let {
        SavedPrefs(
            brainUrl = it.brainUrl,
            mode = it.mode,
            speakReplies = it.speakReplies,
            allowAllRisks = it.allowAllRisks,
            liveVoiceMode = it.liveVoiceMode,
            themeMode = it.themeMode,
            dynamicColor = it.dynamicColor,
            backendType = it.backendType,
            directProvider = it.directProvider,
            directBaseUrl = it.directBaseUrl,
            directModel = it.directModel,
            directApiKey = it.directApiKey,
        )
    }

    fun setBrainUrl(url: String) {
        _state.update { it.copy(brainUrl = url.trim(), lastTestResult = null) }
    }

    fun setSpeakReplies(enabled: Boolean) {
        _state.update { it.copy(speakReplies = enabled) }
    }

    fun setAllowAllRisks(enabled: Boolean) {
        _state.update { it.copy(allowAllRisks = enabled) }
        appendLog(
            "SAFETY",
            if (enabled) {
                "Auto-allow all risky actions ON (passwords remain blocked; Volume-Down×2 still stops)"
            } else {
                "Auto-allow all risky actions OFF (Safety Gate active)"
            },
        )
        if (enabled) {
            val pending = _state.value.pendingConfirm
            if (pending != null) {
                replyConfirm(pending.confirmId, allow = true)
            }
        }
    }

    fun allowAllFromPrompt(confirmId: String) {
        _state.update { it.copy(allowAllRisks = true) }
        appendLog("SAFETY", "Auto-allow all risky actions ON (passwords remain blocked; Volume-Down×2 still stops)")
        replyConfirm(confirmId, allow = true)
    }

    fun setThemeMode(themeMode: ThemeMode) {
        _state.update { it.copy(themeMode = themeMode) }
    }

    fun setDynamicColor(enabled: Boolean) {
        _state.update { it.copy(dynamicColor = enabled) }
    }

    fun setBackendType(type: BackendType) {
        _state.update { it.copy(backendType = type) }
    }

    fun setDirectProvider(provider: DirectProvider) {
        _state.update {
            it.copy(
                directProvider = provider,
                directBaseUrl = provider.defaultUrl,
                directModel = provider.defaultModel,
            )
        }
    }

    fun setDirectConfig(baseUrl: String, model: String, apiKey: String) {
        _state.update { it.copy(directBaseUrl = baseUrl.trim(), directModel = model.trim(), directApiKey = apiKey.trim()) }
    }

    fun setStatus(text: String) {
        _state.update { it.copy(statusText = text) }
    }

    fun setListening(listening: Boolean) {
        _state.update { it.copy(listening = listening, liveTranscript = if (!listening) "" else it.liveTranscript) }
    }

    fun setLiveTranscript(text: String) {
        _state.update { it.copy(liveTranscript = text) }
    }

    fun setLiveVoiceMode(enabled: Boolean) {
        _state.update { it.copy(liveVoiceMode = enabled) }
    }

    fun setMode(mode: SessionMode) {
        _state.update {
            it.copy(
                mode = mode,
                dryRunBlockedAction = if (mode == SessionMode.DRIVE) false else it.dryRunBlockedAction,
            )
        }
        appendLog("MODE", "Switched to ${mode.wireName}")
        if (_state.value.connected) {
            val url = _state.value.brainUrl
            disconnect()
            connect(url)
        }
    }

    suspend fun testConnection(rawUrl: String = _state.value.brainUrl): Pair<Boolean, String> =
        withContext(Dispatchers.IO) {
            val normalized = BrainUrlValidator.normalize(rawUrl).getOrElse {
                val msg = it.message ?: "Invalid URL"
                _state.update { s -> s.copy(lastTestResult = "Error: $msg") }
                return@withContext false to msg
            }
            val uri = URI(normalized)
            val host = uri.host ?: return@withContext false to "Missing host"
            val port = if (uri.port != -1) uri.port else if (uri.scheme == "wss") 443 else 80
            val result = runCatching {
                Socket().use { sock ->
                    sock.connect(InetSocketAddress(host, port), 3000)
                }
                true to "Reachable at $host:$port"
            }.getOrElse { exc ->
                false to "Unreachable ($host:$port): ${exc.message ?: exc.javaClass.simpleName}"
            }
            _state.update { s -> s.copy(brainUrl = normalized, lastTestResult = result.second) }
            result
        }

    fun connect(rawUrl: String = _state.value.brainUrl) {
        val normalized = BrainUrlValidator.normalize(rawUrl).getOrElse { exc ->
            val msg = exc.message ?: "Invalid brain WebSocket URL"
            _state.update { it.copy(connecting = false, connected = false, statusText = msg) }
            appendLog("ERROR", msg)
            return
        }
        disconnect()
        startTimeMs = System.currentTimeMillis()
        seq.set(0)
        _state.update {
            it.copy(
                brainUrl = normalized,
                connecting = true,
                statusText = "Connecting…",
                lastTestResult = null,
            )
        }

        val req = runCatching { Request.Builder().url(normalized).build() }.getOrElse { exc ->
            val msg = "Invalid URL: ${exc.message}"
            _state.update { it.copy(connecting = false, connected = false, statusText = msg) }
            appendLog("ERROR", msg)
            return
        }
        socket = http.newWebSocket(
            req,
            object : WebSocketListener() {
                override fun onOpen(webSocket: WebSocket, response: Response) {
                    sendSessionCreate(webSocket)
                    appendLog("NET", "Socket opened → $normalized")
                }

                override fun onMessage(webSocket: WebSocket, text: String) {
                    handleMessage(webSocket, text)
                }

                override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                    val reason = t.message ?: "Connection refused"
                    _state.update {
                        it.copy(
                            connected = false,
                            connecting = false,
                            busy = false,
                            sessionId = null,
                            statusText = "Disconnected: $reason",
                        )
                    }
                    appendLog("ERROR", "$reason (check USB adb reverse or Companion Brain)")
                }

                override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                    _state.update {
                        it.copy(
                            connected = false,
                            connecting = false,
                            busy = false,
                            sessionId = null,
                            statusText = "Disconnected",
                        )
                    }
                    appendLog("NET", "Session closed ($code)")
                }
            },
        )
    }

    fun disconnect() {
        activeTaskJob?.cancel()
        activeTaskJob = null
        val ws = socket
        socket = null
        runCatching { ws?.close(1000, "client disconnect") }
        _state.update {
            it.copy(
                connected = false,
                connecting = false,
                busy = false,
                sessionId = null,
                pendingConfirm = null,
                statusText = "Disconnected",
            )
        }
    }

    private fun sendSessionCreate(ws: WebSocket) {
        val mode = _state.value.mode
        val data = JSONObject().apply {
            put("client", "linuxlive-android/0.9.20")
            put("platform", "android")
            put("mode", mode.wireName)
            put("modes", JSONArray(listOf("dry-run", "guide", "drive")))
            put("input_backend", "android-accessibility-artemis")
            put("drive_consent", mode == SessionMode.DRIVE)
            if (_state.value.allowAllRisks) {
                put("confirmations", false)
            }
            // Full-screen Android client answers `ax.query` -> `ax.result`; never pushes `ax.elements`.
            put("capabilities", JSONArray(listOf("ax.query", "stop")))
            put(
                "displays",
                JSONArray().put(
                    JSONObject().apply {
                        put("id", 1)
                        put("width_pt", displayWidth.coerceAtLeast(1).toDouble())
                        put("height_pt", displayHeight.coerceAtLeast(1).toDouble())
                        put("scale", 1.0)
                        put("origin", JSONArray(listOf(0.0, 0.0)))
                    },
                ),
            )
        }
        ws.send(ProtocolEnvelope.build("session.create", data, ts = elapsedSec()))
    }

    fun sendTask(text: String) {
        val trimmed = text.trim()
        val ws = socket
        if (trimmed.isEmpty()) return
        if (ws == null || !_state.value.connected) {
            appendLog("ERROR", "Connect to a LinuxLive brain first (or switch to Direct AI in Connect).")
            return
        }
        appendLog("YOU", trimmed)
        _state.update { it.copy(busy = true, dryRunBlockedAction = false, statusText = "Sending immediately…") }
        scope.launch {
            sendFrame(ws)
            val data = JSONObject().put("text", trimmed)
            ws.send(ProtocolEnvelope.build("input.text.append", data, session = _state.value.sessionId, ts = elapsedSec()))
        }
    }

    fun runDirectAi(directAi: DirectAiClient, text: String) {
        val trimmed = text.trim()
        if (trimmed.isEmpty()) return
        val cur = _state.value
        if (cur.directProvider.requiresKey && cur.directApiKey.isBlank()) {
            appendLog("ERROR", "Add your ${cur.directProvider.label} API key in Settings → Direct AI first.")
            _state.update { it.copy(statusText = "Missing Direct AI API key") }
            return
        }
        ensureClauseWorker()
        appendLog("YOU", trimmed)
        clauseQueue.trySend(directAi to trimmed)
    }

    private suspend fun executeDirectAiNow(directAi: DirectAiClient, trimmed: String) {
        val cur = _state.value
        _state.update { it.copy(busy = true, dryRunBlockedAction = false, statusText = "ARTEMIS Flash · Streaming…") }
        val job = scope.launch {
            try {
                val outcome = directAi.runFlashLoop(
                    provider = cur.directProvider,
                    baseUrl = cur.directBaseUrl,
                    model = cur.directModel,
                    apiKey = cur.directApiKey,
                    goal = trimmed,
                    mode = cur.mode.wireName,
                    frameWidth = lastFrameW,
                    frameHeight = lastFrameH,
                    maxSteps = 12,
                    onStepStatus = { _, _, status ->
                        _state.update { it.copy(statusText = status) }
                    },
                    onLog = { tag, msg -> appendLog(tag, msg) },
                    onExecuteCommands = { rawLines, fw, fh ->
                        lastFrameW = fw.coerceAtLeast(1)
                        lastFrameH = fh.coerceAtLeast(1)
                        executeDirectLines(rawLines, fw, fh)
                    },
                )
                outcome.onSuccess { res ->
                    if (_state.value.speakReplies && res.finalReply.isNotBlank()) {
                        onSpeak(res.finalReply)
                    }
                    _state.update {
                        it.copy(
                            busy = false,
                            dryRunBlockedAction = it.dryRunBlockedAction || res.blockedByDryRun,
                            statusText = "Ready (${it.mode.wireName})",
                        )
                    }
                }.onFailure { exc ->
                    if (exc is CancellationException) throw exc
                    val msg = exc.message ?: "Direct AI error"
                    appendLog("ERROR", msg)
                    _state.update { it.copy(busy = false, statusText = msg) }
                }
            } catch (_: CancellationException) {
                _state.update { it.copy(busy = false, statusText = "Stopped") }
            }
        }
        activeTaskJob = job
        job.join()
    }

    private suspend fun executeDirectLines(
        rawLines: List<String>,
        frameW: Int,
        frameH: Int,
    ): List<StepExecutionOutcome> {
        val mode = _state.value.mode
        val svc = LinuxLiveAccessibilityService.instance
        val outcomes = mutableListOf<StepExecutionOutcome>()
        var previewBlocked = false

        for (line in rawLines) {
            val parsed = CommandParser.parse(line)
            if (mode.postsNothing()) {
                if (parsed.isDeviceAction()) previewBlocked = true
                appendLog("STEP", "Would run (${mode.wireName}): $line")
                outcomes.add(StepExecutionOutcome(parsed, line, ok = true))
            } else if (svc == null) {
                val err = "Enable LinuxLive Screen Agent (Accessibility) first"
                appendLog("ERROR", err)
                outcomes.add(StepExecutionOutcome(parsed, line, ok = false, error = err))
            } else {
                appendLog("STEP", "Run: $line")
                val (ok, err) = runLiveCommand(svc, parsed, frameW, frameH)
                if (!ok && err != null) appendLog("ERROR", err)
                outcomes.add(StepExecutionOutcome(parsed, line, ok = ok, error = err))
            }
        }

        if (previewBlocked) {
            _state.update { it.copy(dryRunBlockedAction = true) }
            appendLog("SAFETY", "Preview mode (${mode.wireName}) did not touch your apps. Switch to Drive to execute actions.")
        }
        return outcomes
    }

    fun emergencyStop(reason: String = "Stopped by user") {
        while (clauseQueue.tryReceive().isSuccess) {
            // Drain pending queued clauses immediately.
        }
        activeTaskJob?.cancel()
        activeTaskJob = null
        val pending = _state.value.pendingConfirm
        if (pending != null) {
            replyConfirm(pending.confirmId, allow = false)
        }
        _state.update { it.copy(busy = false, listening = false, liveTranscript = "", statusText = reason, pendingConfirm = null) }
        appendLog("STOP", reason)
    }

    fun replyConfirm(confirmId: String, allow: Boolean) {
        val ws = socket ?: return
        val data = JSONObject().apply {
            put("confirm_id", confirmId)
            put("approved", allow)
        }
        ws.send(ProtocolEnvelope.build("confirm.reply", data, session = _state.value.sessionId, ts = elapsedSec()))
        _state.update {
            it.copy(
                pendingConfirm = null,
                statusText = if (allow) "Allowed once" else "Denied",
            )
        }
        appendLog("SAFETY", if (allow) "Allowed confirmation $confirmId" else "Denied confirmation $confirmId")
    }

    private suspend fun sendFrame(ws: WebSocket) {
        val svc = LinuxLiveAccessibilityService.instance ?: return
        val frame = svc.captureJpeg(maxEdge = 1280, quality = 76) ?: return
        lastFrameW = frame.width.coerceAtLeast(1)
        lastFrameH = frame.height.coerceAtLeast(1)
        val frameSeq = seq.incrementAndGet()
        val ts = elapsedSec()
        val bin = MediaCodec.encode(MediaKind.SCREEN_FRAME, ts, frameSeq, frame.jpeg)
        ws.send(okio.ByteString.of(*bin))
        val meta = JSONObject().apply {
            put("seq", frameSeq)
            put("display", 1)
            put("width", frame.width)
            put("height", frame.height)
            put("scale", 1.0)
            put("captured", ts)
        }
        ws.send(ProtocolEnvelope.build("media.frame.meta", meta, session = _state.value.sessionId, ts = ts))
    }

    private fun handleAxQuery(ws: WebSocket, data: JSONObject) {
        val queryId = data.optString("query_id")
        if (queryId.isBlank()) return
        scope.launch {
            val svc = LinuxLiveAccessibilityService.instance
            val frameW = lastFrameW
            val frameH = lastFrameH
            val replyData = if (svc == null) {
                JSONObject().apply {
                    put("query_id", queryId)
                    put("app", JSONObject.NULL)
                    put("elements", JSONArray())
                    put("frame", JSONArray(listOf(frameW, frameH)))
                    put("unread", true)
                }
            } else {
                val elements = svc.readElementTable(frameW, frameH)
                val appName = svc.activeAppName()
                JSONObject().apply {
                    put("query_id", queryId)
                    if (appName != null) put("app", appName) else put("app", JSONObject.NULL)
                    put("elements", AxTreeFilter.toJsonArray(elements))
                    put("frame", JSONArray(listOf(frameW, frameH)))
                    put("table", "android-${seq.get()}")
                }
            }
            ws.send(ProtocolEnvelope.build("ax.result", replyData, session = _state.value.sessionId, ts = elapsedSec()))
        }
    }

    private fun handleMessage(ws: WebSocket, raw: String) {
        val env = runCatching { ProtocolEnvelope.parse(raw) }.getOrNull() ?: return
        val type = env.optString("type")
        val data = env.optJSONObject("data") ?: JSONObject()
        when (type) {
            "session.created" -> {
                val sid = data.optString("session")
                val provider = data.optString("provider")
                _state.update {
                    it.copy(
                        connected = true,
                        connecting = false,
                        busy = false,
                        sessionId = sid,
                        statusText = "Ready (${it.mode.wireName})",
                    )
                }
                appendLog(
                    "READY",
                    "Connected ($sid) · ${_state.value.mode.wireName}" + if (provider.isNotBlank()) " · $provider" else "",
                )
                scope.launch { sendFrame(ws) }
            }

            "ax.query" -> handleAxQuery(ws, data)

            "computer.label.updated" -> {
                val label = data.optString("label", "Working")
                val busy = label.contains("Think", true) || label.contains("Act", true) || label.contains("Work", true)
                _state.update { it.copy(statusText = label, busy = busy) }
            }

            "say" -> {
                val msg = data.optString("text")
                if (msg.isNotBlank()) {
                    appendLog("LINUXLIVE", msg)
                    _state.update { it.copy(busy = false, statusText = msg) }
                    if (_state.value.speakReplies) onSpeak(msg)
                }
            }

            "confirm.request" -> {
                val cid = data.optString("confirm_id")
                val summary = data.optString("summary")
                val question = data.optString("question", summary).ifBlank { summary }
                if (_state.value.allowAllRisks) {
                    ws.send(
                        ProtocolEnvelope.build(
                            "confirm.reply",
                            JSONObject().apply {
                                put("confirm_id", cid)
                                put("approved", true)
                            },
                            session = _state.value.sessionId,
                            ts = elapsedSec(),
                        ),
                    )
                    appendLog("SAFETY", "Auto-allowed risky step: $question")
                    return
                }
                _state.update {
                    it.copy(
                        pendingConfirm = PendingConfirm(cid, summary, question),
                        statusText = "Confirm: $question",
                    )
                }
                appendLog("SAFETY", "Paused for confirmation: $question")
            }

            "computer.commands" -> {
                val cmds = data.optJSONArray("cmds") ?: return
                activeTaskJob = scope.launch { executeBatch(ws, cmds) }
            }

            "computer.stop" -> {
                val stopId = data.optLong("stop_id")
                emergencyStop("Stopped by brain")
                ws.send(
                    ProtocolEnvelope.build(
                        "computer.stopped",
                        JSONObject().apply {
                            put("stop_id", stopId)
                            put("cmd_ids", JSONArray())
                            put("released", JSONArray())
                        },
                        session = _state.value.sessionId,
                        ts = elapsedSec(),
                    ),
                )
            }

            "error" -> {
                val msg = data.optString("message", "Unknown error")
                appendLog("ERROR", msg)
                _state.update { it.copy(busy = false, statusText = msg) }
            }
        }
    }

    private suspend fun executeBatch(ws: WebSocket, cmds: JSONArray) {
        val mode = _state.value.mode
        val svc = LinuxLiveAccessibilityService.instance
        val results = JSONArray()
        var previewBlocked = false
        var openedApp = false

        for (i in 0 until cmds.length()) {
            val item = cmds.optJSONObject(i) ?: continue
            val cmdId = item.optString("cmd_id")
            val line = item.optString("line")
            val parsed = CommandParser.parse(line)

            val ok: Boolean
            val error: String?
            if (mode.postsNothing()) {
                if (parsed.isDeviceAction()) previewBlocked = true
                appendLog("STEP", "Would run (${mode.wireName}): $line")
                ok = true
                error = null
            } else if (svc == null) {
                ok = false
                error = "Enable LinuxLive Accessibility Service first"
                appendLog("ERROR", error)
            } else {
                appendLog("STEP", "Run: $line")
                if (parsed is ParsedCommand.Open) openedApp = true
                val outcome = runLiveCommand(svc, parsed, lastFrameW, lastFrameH)
                ok = outcome.first
                error = outcome.second
                if (!ok && error != null) appendLog("ERROR", error)
            }

            results.put(
                JSONObject().apply {
                    put("cmd_id", cmdId)
                    put("ok", ok)
                    put("at", elapsedSec())
                    if (error != null) put("error", error)
                },
            )
        }

        if (previewBlocked) {
            _state.update { it.copy(dryRunBlockedAction = true) }
            appendLog("SAFETY", "Preview mode (${mode.wireName}) did not touch your apps. Switch to Drive to execute actions.")
        }

        ws.send(
            ProtocolEnvelope.build(
                "computer.command.results",
                JSONObject().put("results", results),
                session = _state.value.sessionId,
                ts = elapsedSec(),
            ),
        )
        if (!mode.postsNothing()) {
            delay(if (openedApp) 1200L else 450L)
            sendFrame(ws)
        }
    }

    private suspend fun runLiveCommand(
        svc: LinuxLiveAccessibilityService,
        cmd: ParsedCommand,
        frameW: Int,
        frameH: Int,
    ): Pair<Boolean, String?> = when (cmd) {
        is ParsedCommand.Click -> {
            val ok = svc.performTap(cmd.x, cmd.y, doubleTap = false, frameW = frameW, frameH = frameH)
            ok to if (ok) null else "Tap at (${cmd.x.toInt()},${cmd.y.toInt()}) failed"
        }

        is ParsedCommand.DoubleClick -> {
            val ok = svc.performTap(cmd.x, cmd.y, doubleTap = true, frameW = frameW, frameH = frameH)
            ok to if (ok) null else "Double-tap at (${cmd.x.toInt()},${cmd.y.toInt()}) failed"
        }

        is ParsedCommand.LongPress -> {
            val ok = svc.performLongPress(cmd.x, cmd.y, frameW = frameW, frameH = frameH)
            ok to if (ok) null else "Long-press at (${cmd.x.toInt()},${cmd.y.toInt()}) failed"
        }

        is ParsedCommand.LongPressElement -> svc.performElementLongPress(cmd.id)

        is ParsedCommand.Drag -> {
            val ok = svc.performSwipe(cmd.x1, cmd.y1, cmd.x2, cmd.y2, 320L, frameW = frameW, frameH = frameH)
            ok to if (ok) null else "Drag failed"
        }

        is ParsedCommand.Scroll -> {
            val ok = svc.performSwipe(
                cmd.x,
                cmd.y,
                cmd.x - cmd.dx,
                cmd.y - cmd.dy,
                260L,
                frameW = frameW,
                frameH = frameH,
            )
            ok to if (ok) null else "Scroll failed"
        }

        is ParsedCommand.PressElement -> svc.performElementPress(cmd.id)
        is ParsedCommand.TypeElement -> svc.performElementType(cmd.id, cmd.text)
        is ParsedCommand.TypeText -> svc.performFocusedType(cmd.text)
        is ParsedCommand.PressKey -> svc.performGlobalKey(cmd.key)
        is ParsedCommand.Open -> svc.openTarget(cmd.target)

        is ParsedCommand.Wait -> {
            delay(cmd.ms)
            true to null
        }

        is ParsedCommand.Say -> {
            appendLog("LINUXLIVE", cmd.text)
            if (_state.value.speakReplies) onSpeak(cmd.text)
            true to null
        }

        is ParsedCommand.Done -> {
            _state.update { it.copy(busy = false, statusText = "Done: ${cmd.summary}") }
            true to null
        }

        is ParsedCommand.Unknown -> true to null
    }
}
