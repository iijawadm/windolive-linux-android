package io.linuxlive.android.voice

import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.speech.RecognitionListener
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import android.speech.tts.TextToSpeech
import io.linuxlive.android.protocol.ClauseStreamTracker
import java.util.Locale

/**
 * Fault-tolerant Android SpeechRecognizer (AR + EN) with OpenAI-Skydive-style
 * continuous live clause streaming + TextToSpeech controller.
 */
class VoiceController(private val context: Context) {

    private val mainHandler = Handler(Looper.getMainLooper())
    private val tracker = ClauseStreamTracker()

    private var recognizer: SpeechRecognizer? = null
    private var tts: TextToSpeech? = null
    private var ttsReady = false

    @Volatile
    private var liveContinuous = false
    private var lastPartialText = ""
    private var activeLanguageTag = ""
    private var activeOnPartial: ((String) -> Unit)? = null
    private var activeOnClause: ((String) -> Unit)? = null
    private var activeOnState: ((Boolean) -> Unit)? = null
    private var activeOnError: ((String) -> Unit)? = null

    private var restartRunnable: Runnable? = null
    private var pauseFlushRunnable: Runnable? = null

    init {
        runCatching {
            tts = TextToSpeech(context) { status ->
                ttsReady = status == TextToSpeech.SUCCESS
                if (ttsReady) {
                    runCatching { tts?.language = Locale.getDefault() }
                }
            }
        }
    }

    val isListening: Boolean get() = liveContinuous

    fun startLiveListening(
        languageTag: String = "",
        onPartialPreview: (String) -> Unit,
        onClause: (String) -> Unit,
        onStateChange: (Boolean) -> Unit,
        onError: (String) -> Unit,
    ) {
        val available = runCatching { SpeechRecognizer.isRecognitionAvailable(context) }.getOrDefault(false)
        if (!available) {
            onError("Speech recognition service unavailable on this device")
            return
        }
        stopSpeaking()
        stopListening()
        liveContinuous = true
        activeLanguageTag = languageTag
        activeOnPartial = onPartialPreview
        activeOnClause = onClause
        activeOnState = onStateChange
        activeOnError = onError
        onStateChange(true)
        beginRecognitionSession()
    }

    private fun beginRecognitionSession() {
        if (!liveContinuous) return
        destroyRecognizerOnly()
        cancelPauseFlush()
        tracker.reset()
        lastPartialText = ""

        val rec = runCatching { SpeechRecognizer.createSpeechRecognizer(context) }.getOrNull()
        if (rec == null) {
            liveContinuous = false
            activeOnState?.invoke(false)
            activeOnError?.invoke("Could not initialize speech recognizer")
            return
        }
        recognizer = rec
        rec.setRecognitionListener(
            object : RecognitionListener {
                override fun onReadyForSpeech(params: Bundle?) {}
                override fun onBeginningOfSpeech() {}
                override fun onRmsChanged(rmsdB: Float) {}
                override fun onBufferReceived(buffer: ByteArray?) {}
                override fun onEndOfSpeech() {}
                override fun onEvent(eventType: Int, params: Bundle?) {}

                override fun onPartialResults(partialResults: Bundle?) {
                    if (!liveContinuous) return
                    val text = partialResults
                        ?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)
                        ?.firstOrNull()
                        ?.trim()
                        .orEmpty()
                    if (text.isEmpty()) return
                    lastPartialText = text
                    activeOnPartial?.invoke(text)

                    val clauses = tracker.onPartial(text)
                    clauses.forEach { clause -> activeOnClause?.invoke(clause) }

                    // Flush uncommitted partial clause after a natural ~750ms pause (2+ words).
                    schedulePauseFlush()
                }

                override fun onError(error: Int) {
                    if (!liveContinuous) return
                    cancelPauseFlush()
                    if (error == SpeechRecognizer.ERROR_NO_MATCH || error == SpeechRecognizer.ERROR_SPEECH_TIMEOUT) {
                        val rem = tracker.onFinal(lastPartialText)
                        rem.forEach { clause -> activeOnClause?.invoke(clause) }
                        scheduleRestart()
                    } else if (error == SpeechRecognizer.ERROR_RECOGNIZER_BUSY) {
                        scheduleRestart(350L)
                    } else {
                        activeOnError?.invoke("Voice input error ($error)")
                        stopListening()
                    }
                }

                override fun onResults(results: Bundle?) {
                    if (!liveContinuous) return
                    cancelPauseFlush()
                    val text = results
                        ?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)
                        ?.firstOrNull()
                        ?.trim()
                        .orEmpty()
                    val effective = text.ifEmpty { lastPartialText }
                    if (effective.isNotEmpty()) {
                        tracker.onFinal(effective).forEach { clause ->
                            activeOnClause?.invoke(clause)
                        }
                    }
                    lastPartialText = ""
                    activeOnPartial?.invoke("")
                    scheduleRestart()
                }
            },
        )
        val intent = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH).apply {
            putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
            putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, true)
            putExtra(RecognizerIntent.EXTRA_SPEECH_INPUT_COMPLETE_SILENCE_LENGTH_MILLIS, 700L)
            putExtra(RecognizerIntent.EXTRA_SPEECH_INPUT_POSSIBLY_COMPLETE_SILENCE_LENGTH_MILLIS, 550L)
            if (activeLanguageTag.isNotBlank()) {
                putExtra(RecognizerIntent.EXTRA_LANGUAGE, activeLanguageTag)
            }
        }
        runCatching { rec.startListening(intent) }.onFailure {
            activeOnError?.invoke(it.message ?: "Failed to start voice input")
            stopListening()
        }
    }

    private fun schedulePauseFlush() {
        cancelPauseFlush()
        val runnable = Runnable {
            if (!liveContinuous) return@Runnable
            val pending = tracker.uncommitted(lastPartialText)
            val wordCount = pending.split(Regex("""\s+""")).count { it.isNotBlank() }
            if (wordCount >= 2) {
                tracker.onFinal(lastPartialText).forEach { clause ->
                    activeOnClause?.invoke(clause)
                }
                // Restart fresh so committed text is never re-emitted.
                lastPartialText = ""
                activeOnPartial?.invoke("")
                scheduleRestart(120L)
            }
        }
        pauseFlushRunnable = runnable
        mainHandler.postDelayed(runnable, 750L)
    }

    private fun cancelPauseFlush() {
        pauseFlushRunnable?.let { mainHandler.removeCallbacks(it) }
        pauseFlushRunnable = null
    }

    private fun scheduleRestart(delayMs: Long = 180L) {
        restartRunnable?.let { mainHandler.removeCallbacks(it) }
        val runnable = Runnable {
            if (liveContinuous) beginRecognitionSession()
        }
        restartRunnable = runnable
        mainHandler.postDelayed(runnable, delayMs)
    }

    private fun destroyRecognizerOnly() {
        runCatching { recognizer?.stopListening() }
        runCatching { recognizer?.destroy() }
        recognizer = null
    }

    fun stopListening() {
        val wasListening = liveContinuous
        liveContinuous = false
        cancelPauseFlush()
        restartRunnable?.let { mainHandler.removeCallbacks(it) }
        restartRunnable = null
        destroyRecognizerOnly()
        tracker.reset()
        lastPartialText = ""
        if (wasListening) {
            activeOnState?.invoke(false)
            activeOnPartial?.invoke("")
        }
    }

    fun speak(text: String) {
        if (!ttsReady || text.isBlank()) return
        val hasArabic = text.any { it in '\u0600'..'\u06FF' }
        val locale = if (hasArabic) Locale.forLanguageTag("ar") else Locale.US
        runCatching {
            tts?.language = locale
            tts?.speak(text.take(500), TextToSpeech.QUEUE_FLUSH, null, "linuxlive-say")
        }
    }

    fun stopSpeaking() {
        runCatching { tts?.stop() }
    }

    fun release() {
        stopListening()
        stopSpeaking()
        runCatching { tts?.shutdown() }
        tts = null
    }
}
