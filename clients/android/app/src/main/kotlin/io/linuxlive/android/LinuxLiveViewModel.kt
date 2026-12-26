package io.linuxlive.android

import android.app.Application
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import io.linuxlive.android.accessibility.LinuxLiveAccessibilityService
import io.linuxlive.android.client.BackendType
import io.linuxlive.android.client.DirectAiClient
import io.linuxlive.android.client.DirectProvider
import io.linuxlive.android.client.LinuxLiveSessionClient
import io.linuxlive.android.client.LinuxLiveUiState
import io.linuxlive.android.client.PrefsStore
import io.linuxlive.android.client.ThemeMode
import io.linuxlive.android.protocol.SessionMode
import io.linuxlive.android.voice.VoiceController
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch

class LinuxLiveViewModel(app: Application) : AndroidViewModel(app) {

    private val prefs = PrefsStore(app.applicationContext)
    private val voice = VoiceController(app.applicationContext)
    private val directAi = DirectAiClient()

    private val client: LinuxLiveSessionClient = run {
        val dm = app.resources.displayMetrics
        LinuxLiveSessionClient(
            displayWidth = dm.widthPixels,
            displayHeight = dm.heightPixels,
            onSpeak = { voice.speak(it) },
        ).also { c ->
            c.applyPrefs(prefs.load())
        }
    }

    val state: StateFlow<LinuxLiveUiState> = client.state
    val axReady: StateFlow<Boolean> = LinuxLiveAccessibilityService.connectedFlow

    init {
        viewModelScope.launch {
            LinuxLiveAccessibilityService.emergencyStopFlow.collect { reason ->
                voice.stopSpeaking()
                client.emergencyStop(reason)
            }
        }
    }

    private fun persist() = prefs.save(client.snapshotPrefs())

    fun setBrainUrl(url: String) {
        client.setBrainUrl(url)
        persist()
    }

    fun setMode(mode: SessionMode) {
        client.setMode(mode)
        persist()
    }

    fun setSpeakReplies(enabled: Boolean) {
        client.setSpeakReplies(enabled)
        persist()
    }

    fun setAllowAllRisks(enabled: Boolean) {
        client.setAllowAllRisks(enabled)
        persist()
    }

    fun allowAllFromPrompt(confirmId: String) {
        client.allowAllFromPrompt(confirmId)
        persist()
    }

    fun setThemeMode(mode: ThemeMode) {
        client.setThemeMode(mode)
        persist()
    }

    fun setDynamicColor(enabled: Boolean) {
        client.setDynamicColor(enabled)
        persist()
    }

    fun setBackendType(type: BackendType) {
        client.setBackendType(type)
        persist()
    }

    fun setDirectProvider(provider: DirectProvider) {
        client.setDirectProvider(provider)
        persist()
    }

    fun setDirectConfig(baseUrl: String, model: String, apiKey: String) {
        client.setDirectConfig(baseUrl, model, apiKey)
        persist()
    }

    fun toggleConnect() {
        val cur = state.value
        if (cur.connected || cur.connecting) {
            client.disconnect()
        } else {
            client.connect(cur.brainUrl)
        }
    }

    fun connectWith(url: String) {
        client.setBrainUrl(url)
        persist()
        client.connect(url)
    }

    fun testConnection() {
        viewModelScope.launch {
            val (ok, msg) = client.testConnection(state.value.brainUrl)
            client.appendLog(if (ok) "NET" else "ERROR", msg)
        }
    }

    fun send(text: String) {
        val cur = state.value
        if (cur.backendType == BackendType.DIRECT_AI) {
            client.runDirectAi(directAi, text)
        } else {
            client.sendTask(text)
        }
    }

    fun startVoice() {
        if (voice.isListening) {
            voice.stopListening()
            client.setListening(false)
            return
        }
        voice.startLiveListening(
            onPartialPreview = { partial -> client.setLiveTranscript(partial) },
            onClause = { clause -> send(clause) },
            onStateChange = { listening ->
                client.setListening(listening)
                if (listening) {
                    client.setStatus("Live voice — speak naturally (acts per sentence)")
                } else {
                    client.setStatus("Ready (${state.value.mode.wireName})")
                }
            },
            onError = { err ->
                client.appendLog("ERROR", err)
                client.setStatus(err)
            },
        )
    }

    fun stop() {
        voice.stopListening()
        voice.stopSpeaking()
        client.emergencyStop()
    }

    fun replyConfirm(confirmId: String, allow: Boolean) {
        client.replyConfirm(confirmId, allow)
    }

    fun clearTimeline() {
        client.clearTimeline()
    }

    override fun onCleared() {
        client.disconnect()
        voice.release()
        super.onCleared()
    }
}
