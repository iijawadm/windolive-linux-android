package io.linuxlive.android.accessibility

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.GestureDescription
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Path
import android.graphics.Rect
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.Display
import android.view.KeyEvent
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import io.linuxlive.android.protocol.AxElement
import io.linuxlive.android.protocol.AxNodeRaw
import io.linuxlive.android.protocol.AxTreeFilter
import java.io.ByteArrayOutputStream
import java.util.concurrent.Executors
import kotlin.coroutines.resume
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.suspendCancellableCoroutine

data class CapturedFrame(
    val jpeg: ByteArray,
    val width: Int,
    val height: Int,
)

class LinuxLiveAccessibilityService : AccessibilityService() {

    private val screenshotExecutor = Executors.newSingleThreadExecutor()
    private val mainHandler = Handler(Looper.getMainLooper())
    private var lastVolDownMs: Long = 0L

    @Volatile
    private var lastNodeMap: Map<Int, AccessibilityNodeInfo> = emptyMap()

    override fun onServiceConnected() {
        super.onServiceConnected()
        instance = this
        _connectedFlow.value = true
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {
        // Screen frames and element tables are captured on demand for privacy and battery life.
    }

    override fun onInterrupt() {
        _emergencyStopFlow.tryEmit("Accessibility service interrupted")
    }

    override fun onKeyEvent(event: KeyEvent): Boolean {
        if (event.keyCode == KeyEvent.KEYCODE_VOLUME_DOWN && event.action == KeyEvent.ACTION_DOWN) {
            val now = System.currentTimeMillis()
            if (now - lastVolDownMs in 1..1000L) {
                lastVolDownMs = 0L
                _emergencyStopFlow.tryEmit("Volume-Down×2 emergency stop")
                return true
            }
            lastVolDownMs = now
        }
        return super.onKeyEvent(event)
    }

    override fun onDestroy() {
        if (instance === this) {
            instance = null
        }
        _connectedFlow.value = false
        screenshotExecutor.shutdownNow()
        super.onDestroy()
    }

    fun activeAppName(): String? = runCatching {
        val pkg = rootInActiveWindow?.packageName?.toString() ?: return null
        val appInfo = packageManager.getApplicationInfo(pkg, 0)
        packageManager.getApplicationLabel(appInfo).toString().ifBlank { pkg }
    }.getOrNull()

    suspend fun captureJpeg(maxEdge: Int = 1280, quality: Int = 78): CapturedFrame? =
        suspendCancellableCoroutine { cont ->
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) {
                cont.resume(null)
                return@suspendCancellableCoroutine
            }
            try {
                takeScreenshot(
                    Display.DEFAULT_DISPLAY,
                    screenshotExecutor,
                    object : TakeScreenshotCallback {
                        override fun onSuccess(result: ScreenshotResult) {
                            val buffer = result.hardwareBuffer
                            var hw: Bitmap? = null
                            var soft: Bitmap? = null
                            var scaled: Bitmap? = null
                            try {
                                hw = Bitmap.wrapHardwareBuffer(buffer, result.colorSpace)
                                if (hw == null) {
                                    if (cont.isActive) cont.resume(null)
                                    return
                                }
                                soft = hw.copy(Bitmap.Config.ARGB_8888, false)
                                scaled = scaleDown(soft, maxEdge)
                                val out = ByteArrayOutputStream()
                                scaled.compress(Bitmap.CompressFormat.JPEG, quality, out)
                                val frame = CapturedFrame(
                                    jpeg = out.toByteArray(),
                                    width = scaled.width,
                                    height = scaled.height,
                                )
                                if (cont.isActive) cont.resume(frame)
                            } catch (_: Throwable) {
                                if (cont.isActive) cont.resume(null)
                            } finally {
                                runCatching { if (scaled !== soft) scaled?.recycle() }
                                runCatching { soft?.recycle() }
                                runCatching { hw?.recycle() }
                                runCatching { buffer.close() }
                            }
                        }

                        override fun onFailure(errorCode: Int) {
                            if (cont.isActive) cont.resume(null)
                        }
                    },
                )
            } catch (_: Throwable) {
                if (cont.isActive) cont.resume(null)
            }
        }

    fun readElementTable(frameWidth: Int, frameHeight: Int): List<AxElement> {
        val root = runCatching { rootInActiveWindow }.getOrNull() ?: return emptyList()
        val display = resources.displayMetrics
        val sx = frameWidth.toFloat() / display.widthPixels.coerceAtLeast(1)
        val sy = frameHeight.toFloat() / display.heightPixels.coerceAtLeast(1)

        val rawNodes = mutableListOf<AxNodeRaw>()
        val backing = mutableListOf<AccessibilityNodeInfo>()
        fun walk(node: AccessibilityNodeInfo?, parentIdx: Int?) {
            if (node == null || rawNodes.size >= 600) return
            val idx = rawNodes.size
            val r = Rect()
            node.getBoundsInScreen(r)
            val txt = node.text?.toString()?.trim()?.takeIf { it.isNotEmpty() }
            val desc = node.contentDescription?.toString()?.trim()?.takeIf { it.isNotEmpty() }
            val isSecure = node.isPassword ||
                node.className?.toString()?.contains("Password", ignoreCase = true) == true
            rawNodes.add(
                AxNodeRaw(
                    index = idx,
                    parentIndex = parentIdx,
                    className = node.className?.toString().orEmpty(),
                    text = txt,
                    contentDesc = desc,
                    viewId = node.viewIdResourceName,
                    enabled = node.isEnabled,
                    isPassword = isSecure,
                    x = (r.left * sx).toInt(),
                    y = (r.top * sy).toInt(),
                    w = (r.width() * sx).toInt(),
                    h = (r.height() * sy).toInt(),
                ),
            )
            backing.add(node)
            val count = node.childCount
            for (i in 0 until count) {
                runCatching { walk(node.getChild(i), idx) }
            }
        }
        runCatching { walk(root, null) }

        val filtered = AxTreeFilter.filterNodes(rawNodes, maxElements = 250)
        val map = mutableMapOf<Int, AccessibilityNodeInfo>()
        filtered.forEach { el ->
            rawNodes.firstOrNull {
                it.viewId == el.viewId && it.x == el.x && it.y == el.y && it.w == el.w && it.h == el.h
            }?.let { raw ->
                backing.getOrNull(raw.index)?.let { map[el.n] = it }
            }
        }
        lastNodeMap = map
        return filtered
    }

    suspend fun performTap(x: Float, y: Float, doubleTap: Boolean = false): Boolean {
        val ok1 = dispatchStroke(Path().apply { moveTo(x, y) }, durationMs = 55L)
        if (!ok1 || !doubleTap) return ok1
        kotlinx.coroutines.delay(90L)
        return dispatchStroke(Path().apply { moveTo(x, y) }, durationMs = 55L)
    }

    suspend fun performSwipe(x1: Float, y1: Float, x2: Float, y2: Float, durationMs: Long = 280L): Boolean {
        val path = Path().apply {
            moveTo(x1, y1)
            lineTo(x2, y2)
        }
        return dispatchStroke(path, durationMs = durationMs.coerceIn(80L, 1200L))
    }

    private suspend fun dispatchStroke(path: Path, durationMs: Long): Boolean =
        suspendCancellableCoroutine { cont ->
            val stroke = GestureDescription.StrokeDescription(path, 0L, durationMs)
            val gesture = GestureDescription.Builder().addStroke(stroke).build()
            mainHandler.post {
                val accepted = runCatching {
                    dispatchGesture(
                        gesture,
                        object : GestureResultCallback() {
                            override fun onCompleted(gestureDescription: GestureDescription?) {
                                if (cont.isActive) cont.resume(true)
                            }

                            override fun onCancelled(gestureDescription: GestureDescription?) {
                                if (cont.isActive) cont.resume(false)
                            }
                        },
                        mainHandler,
                    )
                }.getOrDefault(false)
                if (!accepted && cont.isActive) cont.resume(false)
            }
        }

    fun performElementPress(elementId: Int): Boolean {
        val node = lastNodeMap[elementId] ?: return false
        return runCatching {
            node.performAction(AccessibilityNodeInfo.ACTION_CLICK) ||
                node.performAction(AccessibilityNodeInfo.ACTION_FOCUS)
        }.getOrDefault(false)
    }

    fun performElementType(elementId: Int, text: String): Boolean {
        val node = lastNodeMap[elementId] ?: return false
        if (node.isPassword) return false
        val args = Bundle().apply {
            putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, text)
        }
        return runCatching { node.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, args) }.getOrDefault(false)
    }

    fun performFocusedType(text: String): Boolean {
        val focused = runCatching { rootInActiveWindow?.findFocus(AccessibilityNodeInfo.FOCUS_INPUT) }.getOrNull()
            ?: return false
        if (focused.isPassword) return false
        val args = Bundle().apply {
            putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, text)
        }
        return runCatching { focused.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, args) }.getOrDefault(false)
    }

    fun performGlobalKey(key: String): Boolean = when (key.trim().lowercase()) {
        "back", "escape", "esc" -> performGlobalAction(GLOBAL_ACTION_BACK)
        "home" -> performGlobalAction(GLOBAL_ACTION_HOME)
        "recents", "overview", "alt+tab" -> performGlobalAction(GLOBAL_ACTION_RECENTS)
        "notifications" -> performGlobalAction(GLOBAL_ACTION_NOTIFICATIONS)
        else -> false
    }

    fun openTarget(target: String): Boolean {
        val trimmed = target.trim()
        if (trimmed.isEmpty()) return false
        if (trimmed.startsWith("http://") || trimmed.startsWith("https://")) {
            val intent = Intent(Intent.ACTION_VIEW, Uri.parse(trimmed)).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            return runCatching { startActivity(intent); true }.getOrDefault(false)
        }
        return runCatching {
            val pm = packageManager
            val lower = trimmed.lowercase()
            val apps = pm.getInstalledApplications(PackageManager.GET_META_DATA)
            val match = apps.firstOrNull { app ->
                pm.getLaunchIntentForPackage(app.packageName) != null &&
                    (pm.getApplicationLabel(app).toString().equals(trimmed, ignoreCase = true) ||
                        pm.getApplicationLabel(app).toString().lowercase().contains(lower) ||
                        app.packageName.lowercase().contains(lower))
            } ?: return false
            val launch = pm.getLaunchIntentForPackage(match.packageName)?.apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            } ?: return false
            startActivity(launch)
            true
        }.getOrDefault(false)
    }

    private fun scaleDown(src: Bitmap, maxEdge: Int): Bitmap {
        val maxDim = maxOf(src.width, src.height)
        if (maxDim <= maxEdge) return src
        val ratio = maxEdge.toFloat() / maxDim.toFloat()
        val w = (src.width * ratio).toInt().coerceAtLeast(1)
        val h = (src.height * ratio).toInt().coerceAtLeast(1)
        return Bitmap.createScaledBitmap(src, w, h, true)
    }

    companion object {
        @Volatile
        var instance: LinuxLiveAccessibilityService? = null
            private set

        private val _connectedFlow = MutableStateFlow(false)
        val connectedFlow: StateFlow<Boolean> = _connectedFlow.asStateFlow()

        private val _emergencyStopFlow = MutableSharedFlow<String>(extraBufferCapacity = 4)
        val emergencyStopFlow: SharedFlow<String> = _emergencyStopFlow.asSharedFlow()
    }
}
