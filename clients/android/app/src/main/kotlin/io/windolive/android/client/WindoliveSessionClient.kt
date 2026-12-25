package io.windolive.android.client

import io.windolive.android.accessibility.WindoliveAccessibilityService
import io.windolive.android.protocol.CommandParser
import io.windolive.android.protocol.MediaCodec
import io.windolive.android.protocol.MediaKind
import io.windolive.android.protocol.ParsedCommand
import io.windolive.android.protocol.ProtocolEnvelope
import io.windolive.android.protocol.SessionMode
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import org.json.JSONArray
import org.json.JSONObject

data class LogEntry(
    val time: String,
    val tag: String,
    val message: String,
)

data class PendingConfirm(
    val confirmId: String,
    val summary: String,
    val question: String,
)

data class WindoliveUiState(
    val connected: Boolean = false,
    val connecting: Boolean = false,
    val statusText: String = "Disconnected",
    val brainUrl: String = "ws://127.0.0.1:8765/v1/session",
    val mode: SessionMode = SessionMode.DRY_RUN,
    val speakReplies: Boolean = true,
    val sessionId: String? = null,
    val pendingConfirm: PendingConfirm? = null,
    val timeline: List<LogEntry> = emptyList(),
)

class WindoliveSessionClient(
    private val displayWidth: Int,
    private val displayHeight: Int,
    private val onSpeak: (String) -> Unit,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val http = OkHttpClient.Builder()
        .readTimeout(0, TimeUnit.MILLISECONDS)
        .pingInterval(20, TimeUnit.SECONDS)
        .build()

    private val _state = MutableStateFlow(WindoliveUiState())
    val state: StateFlow<WindoliveUiState> = _state.asStateFlow()

    private var socket: WebSocket? = null
    private var startTimeMs = System.currentTimeMillis()
    private val seq = AtomicInteger(0)
    private var activeTaskJob: Job? = null
    private val timeFmt = SimpleDateFormat("HH:mm:ss", Locale.US)

    private fun elapsedSec(): Double = (System.currentTimeMillis() - startTimeMs).coerceAtLeast(0L) / 1000.0

    private fun appendLog(tag: String, message: String) {
        val entry = LogEntry(timeFmt.format(Date()), tag, message)
        _state.update { it.copy(timeline = (it.timeline + entry).takeLast(100)) }
    }

    fun setBrainUrl(url: String) {
        _state.update { it.copy(brainUrl = url.trim()) }
    }

    fun setSpeakReplies(enabled: Boolean) {
        _state.update { it.copy(speakReplies = enabled) }
    }

    fun setMode(mode: SessionMode) {
        _state.update { it.copy(mode = mode) }
        appendLog("MODE", "Switched to ${mode.wireName}")
        if (_state.value.connected) {
            val url = _state.value.brainUrl
            disconnect()
            connect(url)
        }
    }

    fun connect(url: String = _state.value.brainUrl) {
        disconnect()
        startTimeMs = System.currentTimeMillis()
        seq.set(0)
        _state.update { it.copy(brainUrl = url.trim(), connecting = true, statusText = "Connecting…") }

        val req = Request.Builder().url(url.trim()).build()
        socket = http.newWebSocket(
            req,
            object : WebSocketListener() {
                override fun onOpen(webSocket: WebSocket, response: Response) {
                    sendSessionCreate(webSocket)
                    appendLog("NET", "Connected to $url")
                }

                override fun onMessage(webSocket: WebSocket, text: String) {
                    handleMessage(text)
                }

                override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                    _state.update {
                        it.copy(
                            connected = false,
                            connecting = false,
                            sessionId = null,
                            statusText = "Error: ${t.message ?: "connection failed"}",
                        )
                    }
                    appendLog("ERROR", t.message ?: "WebSocket failure")
                }

                override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                    _state.update {
                        it.copy(
                            connected = false,
                            connecting = false,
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
        socket?.close(1000, "client disconnect")
        socket = null
        _state.update {
            it.copy(connected = false, connecting = false, sessionId = null, pendingConfirm = null, statusText = "Disconnected")
        }
    }

    private fun sendSessionCreate(ws: WebSocket) {
        val mode = _state.value.mode
        val data = JSONObject().apply {
            put("client", "windolive-android/0.9")
            put("platform", "android")
            put("mode", mode.wireName)
            put("modes", JSONArray(listOf("dry-run", "guide", "drive")))
            put("input_backend", "android-accessibility")
            put("drive_consent", mode == SessionMode.DRIVE)
            put("capabilities", JSONArray(listOf("ax.query", "ax.elements", "stop")))
            put(
                "displays",
                JSONArray().put(
                    JSONObject().apply {
                        put("id", 1)
                        put("width_pt", displayWidth.toDouble())
                        put("height_pt", displayHeight.toDouble())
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
            appendLog("ERROR", "Connect to a WINDOLIVE brain first.")
            return
        }
        appendLog("YOU", trimmed)
        _state.update { it.copy(statusText = "Capturing screen & thinking…") }
        scope.launch {
            sendFrameAndTree(ws)
            val data = JSONObject().put("text", trimmed)
            ws.send(ProtocolEnvelope.build("input.text.append", data, session = _state.value.sessionId, ts = elapsedSec()))
        }
    }

    fun emergencyStop(reason: String = "Stopped by user") {
        activeTaskJob?.cancel()
        activeTaskJob = null
        val pending = _state.value.pendingConfirm
        if (pending != null) {
            replyConfirm(pending.confirmId, allow = false)
        }
        _state.update { it.copy(statusText = reason, pendingConfirm = null) }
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

    private suspend fun sendFrameAndTree(ws: WebSocket) {
        val svc = WindoliveAccessibilityService.instance
        val frame = svc?.captureJpeg(maxEdge = 1280, quality = 78) ?: return
        val frameSeq = seq.incrementAndGet()
        val ts = elapsedSec()
        val bin = MediaCodec.encode(MediaKind.SCREEN_FRAME, ts, frameSeq, frame.jpeg)
        ws.send(okio.ByteString.of(*bin))
        val meta = JSONObject().apply {
            put("seq", frameSeq)
            put("display", 1)
            put("width", frame.width)
            put("height", frame.height)
            put("captured", ts)
        }
        ws.send(ProtocolEnvelope.build("media.frame.meta", meta, session = _state.value.sessionId, ts = ts))

        val elements = svc.readElementTable(frame.width, frame.height)
        val axData = JSONObject().apply {
            put("table", "android-$frameSeq")
            put("frame_seq", frameSeq)
            put("frame", JSONArray(listOf(frame.width, frame.height)))
            put("elements", io.windolive.android.protocol.AxTreeFilter.toJsonArray(elements))
        }
        ws.send(ProtocolEnvelope.build("ax.elements", axData, session = _state.value.sessionId, ts = elapsedSec()))
    }

    private fun handleMessage(raw: String) {
        val env = runCatching { ProtocolEnvelope.parse(raw) }.getOrNull() ?: return
        val type = env.optString("type")
        val data = env.optJSONObject("data") ?: JSONObject()
        when (type) {
            "session.created" -> {
                val sid = data.optString("session")
                _state.update {
                    it.copy(
                        connected = true,
                        connecting = false,
                        sessionId = sid,
                        statusText = "Ready (${it.mode.wireName})",
                    )
                }
                appendLog("READY", "Session $sid (${_state.value.mode.wireName})")
            }

            "computer.label.updated" -> {
                val label = data.optString("label", "Working")
                _state.update { it.copy(statusText = label) }
            }

            "say" -> {
                val msg = data.optString("text")
                if (msg.isNotBlank()) {
                    appendLog("WINDOLIVE", msg)
                    _state.update { it.copy(statusText = msg) }
                    if (_state.value.speakReplies) {
                        onSpeak(msg)
                    }
                }
            }

            "confirm.request" -> {
                val cid = data.optString("confirm_id")
                val summary = data.optString("summary")
                val question = data.optString("question", summary).ifBlank { summary }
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
                activeTaskJob = scope.launch { executeBatch(cmds) }
            }

            "computer.stop" -> {
                val stopId = data.optLong("stop_id")
                emergencyStop("Stopped by brain")
                socket?.send(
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
                _state.update { it.copy(statusText = msg) }
            }
        }
    }

    private suspend fun executeBatch(cmds: JSONArray) {
        val ws = socket ?: return
        val mode = _state.value.mode
        val svc = WindoliveAccessibilityService.instance
        val results = JSONArray()

        for (i in 0 until cmds.length()) {
            val item = cmds.optJSONObject(i) ?: continue
            val cmdId = item.optString("cmd_id")
            val line = item.optString("line")
            val parsed = CommandParser.parse(line)

            val ok: Boolean
            val error: String?
            if (mode.postsNothing()) {
                appendLog("STEP", "Would run (${mode.wireName}): $line")
                ok = true
                error = null
            } else if (svc == null) {
                ok = false
                error = "Enable WINDOLIVE Accessibility Service first"
                appendLog("ERROR", error)
            } else {
                appendLog("STEP", "Run: $line")
                val outcome = runLiveCommand(svc, parsed)
                ok = outcome.first
                error = outcome.second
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

        ws.send(
            ProtocolEnvelope.build(
                "computer.command.results",
                JSONObject().put("results", results),
                session = _state.value.sessionId,
                ts = elapsedSec(),
            ),
        )
        if (!mode.postsNothing()) {
            delay(250L)
            sendFrameAndTree(ws)
        }
    }

    private suspend fun runLiveCommand(
        svc: WindoliveAccessibilityService,
        cmd: ParsedCommand,
    ): Pair<Boolean, String?> = when (cmd) {
        is ParsedCommand.Click -> svc.performTap(cmd.x, cmd.y, doubleTap = false) to null
        is ParsedCommand.DoubleClick -> svc.performTap(cmd.x, cmd.y, doubleTap = true) to null
        is ParsedCommand.Drag -> svc.performSwipe(cmd.x1, cmd.y1, cmd.x2, cmd.y2, 320L) to null
        is ParsedCommand.Scroll -> svc.performSwipe(
            cmd.x,
            cmd.y,
            cmd.x - cmd.dx,
            cmd.y - cmd.dy,
            260L,
        ) to null

        is ParsedCommand.PressElement -> svc.performElementPress(cmd.id) to null
        is ParsedCommand.TypeElement -> svc.performElementType(cmd.id, cmd.text) to null
        is ParsedCommand.TypeText -> svc.performFocusedType(cmd.text) to null
        is ParsedCommand.PressKey -> svc.performGlobalKey(cmd.key) to null
        is ParsedCommand.Open -> {
            val ok = svc.openTarget(cmd.target)
            ok to if (ok) null else "Could not open ${cmd.target}"
        }

        is ParsedCommand.Wait -> {
            delay(cmd.ms)
            true to null
        }

        is ParsedCommand.Say -> {
            appendLog("WINDOLIVE", cmd.text)
            if (_state.value.speakReplies) onSpeak(cmd.text)
            true to null
        }

        is ParsedCommand.Done -> {
            _state.update { it.copy(statusText = "Done: ${cmd.summary}") }
            true to null
        }

        is ParsedCommand.Unknown -> true to null
    }
}
