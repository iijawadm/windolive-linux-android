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
import android.provider.Settings
import android.view.Display
import android.view.KeyEvent
import android.view.WindowManager
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import io.linuxlive.android.protocol.AppAliases
import io.linuxlive.android.protocol.AxElement
import io.linuxlive.android.protocol.AxNodeRaw
import io.linuxlive.android.protocol.AxTreeFilter
import io.linuxlive.android.protocol.FrameScaler
import io.linuxlive.android.protocol.OpenTarget
import java.io.ByteArrayOutputStream
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicLong
import kotlin.coroutines.resume
import kotlinx.coroutines.delay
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
    private val lastScreenshotMs = AtomicLong(0L)
    private var lastVolDownMs: Long = 0L

    @Volatile
    private var lastNodeMap: Map<Int, AccessibilityNodeInfo> = emptyMap()

    @Volatile
    var lastFrameWidth: Int = 1080
        private set

    @Volatile
    var lastFrameHeight: Int = 1920
        private set

    override fun onServiceConnected() {
        super.onServiceConnected()
        instance = this
        val (sw, sh) = realScreenSize()
        lastFrameWidth = sw
        lastFrameHeight = sh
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

    /** Full physical display pixels (matches `takeScreenshot()` coordinate space). */
    fun realScreenSize(): Pair<Int, Int> {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val wm = getSystemService(WindowManager::class.java)
            val bounds = runCatching { wm?.currentWindowMetrics?.bounds }.getOrNull()
            if (bounds != null && bounds.width() > 0 && bounds.height() > 0) {
                return bounds.width() to bounds.height()
            }
        }
        val dm = resources.displayMetrics
        return dm.widthPixels.coerceAtLeast(1) to dm.heightPixels.coerceAtLeast(1)
    }

    fun activePackageName(): String? = runCatching {
        rootInActiveWindow?.packageName?.toString()
    }.getOrNull()

    fun activeAppName(): String? = runCatching {
        val pkg = activePackageName() ?: return null
        val appInfo = packageManager.getApplicationInfo(pkg, 0)
        packageManager.getApplicationLabel(appInfo).toString().ifBlank { pkg }
    }.getOrNull()

    suspend fun captureJpeg(maxEdge: Int = 1280, quality: Int = 78): CapturedFrame? {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return null
        // Android 11+ enforces ~1s minimum between Accessibility takeScreenshot() calls.
        val elapsed = System.currentTimeMillis() - lastScreenshotMs.get()
        if (elapsed in 0..1080L) {
            delay(1100L - elapsed)
        }
        return suspendCancellableCoroutine { cont ->
            try {
                takeScreenshot(
                    Display.DEFAULT_DISPLAY,
                    screenshotExecutor,
                    object : TakeScreenshotCallback {
                        override fun onSuccess(result: ScreenshotResult) {
                            lastScreenshotMs.set(System.currentTimeMillis())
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
                                lastFrameWidth = scaled.width.coerceAtLeast(1)
                                lastFrameHeight = scaled.height.coerceAtLeast(1)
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
    }

    fun readElementTable(frameWidth: Int, frameHeight: Int): List<AxElement> {
        val root = runCatching { rootInActiveWindow }.getOrNull() ?: return emptyList()
        val (sw, sh) = realScreenSize()
        val fw = frameWidth.coerceAtLeast(1)
        val fh = frameHeight.coerceAtLeast(1)
        lastFrameWidth = fw
        lastFrameHeight = fh
        val sx = fw.toFloat() / sw.toFloat()
        val sy = fh.toFloat() / sh.toFloat()

        val rawNodes = mutableListOf<AxNodeRaw>()
        val backing = mutableListOf<AccessibilityNodeInfo>()
        fun walk(node: AccessibilityNodeInfo?, parentIdx: Int?) {
            if (node == null || rawNodes.size >= 700) return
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
                    clickable = node.isClickable,
                    editable = node.isEditable,
                    scrollable = node.isScrollable,
                    focused = node.isFocused,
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
            backing.getOrNull(el.rawIndex)?.let { map[el.n] = it }
        }
        lastNodeMap = map
        return filtered
    }

    private fun toScreenPoint(x: Float, y: Float, frameW: Int, frameH: Int): Pair<Float, Float> {
        val (sw, sh) = realScreenSize()
        return FrameScaler.toScreen(x, y, frameW, frameH, sw, sh)
    }

    suspend fun performTap(
        x: Float,
        y: Float,
        doubleTap: Boolean = false,
        frameW: Int = lastFrameWidth,
        frameH: Int = lastFrameHeight,
    ): Boolean {
        val (sx, sy) = toScreenPoint(x, y, frameW, frameH)
        val ok1 = dispatchStroke(Path().apply { moveTo(sx, sy) }, durationMs = 55L)
        if (!ok1 || !doubleTap) return ok1
        delay(90L)
        return dispatchStroke(Path().apply { moveTo(sx, sy) }, durationMs = 55L)
    }

    suspend fun performLongPress(
        x: Float,
        y: Float,
        frameW: Int = lastFrameWidth,
        frameH: Int = lastFrameHeight,
    ): Boolean {
        val (sx, sy) = toScreenPoint(x, y, frameW, frameH)
        return dispatchStroke(Path().apply { moveTo(sx, sy) }, durationMs = 680L)
    }

    suspend fun performSwipe(
        x1: Float,
        y1: Float,
        x2: Float,
        y2: Float,
        durationMs: Long = 280L,
        frameW: Int = lastFrameWidth,
        frameH: Int = lastFrameHeight,
    ): Boolean {
        val (sx1, sy1) = toScreenPoint(x1, y1, frameW, frameH)
        val (sx2, sy2) = toScreenPoint(x2, y2, frameW, frameH)
        val path = Path().apply {
            moveTo(sx1, sy1)
            lineTo(sx2, sy2)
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

    suspend fun performElementPress(elementId: Int): Pair<Boolean, String?> {
        val node = lastNodeMap[elementId] ?: return false to "Element #$elementId not found; re-observe screen"
        // Try ACTION_CLICK on node, then walk up to 4 ancestors (Compose / RecyclerView / YouTube).
        var cur: AccessibilityNodeInfo? = node
        repeat(5) {
            val candidate = cur ?: return@repeat
            val clicked = runCatching { candidate.performAction(AccessibilityNodeInfo.ACTION_CLICK) }.getOrDefault(false)
            if (clicked) return true to null
            cur = runCatching { candidate.parent }.getOrNull()
        }
        // Fallback: physical gesture tap at the node's screen center (ARTEMIS multimodal fallback).
        val r = Rect()
        runCatching { node.getBoundsInScreen(r) }
        if (!r.isEmpty) {
            val ok = dispatchStroke(Path().apply { moveTo(r.exactCenterX(), r.exactCenterY()) }, durationMs = 55L)
            return ok to if (ok) null else "Tap gesture cancelled on #$elementId"
        }
        return false to "Element #$elementId is not clickable"
    }

    suspend fun performElementLongPress(elementId: Int): Pair<Boolean, String?> {
        val node = lastNodeMap[elementId] ?: return false to "Element #$elementId not found"
        val longClicked = runCatching { node.performAction(AccessibilityNodeInfo.ACTION_LONG_CLICK) }.getOrDefault(false)
        if (longClicked) return true to null
        val r = Rect()
        runCatching { node.getBoundsInScreen(r) }
        if (!r.isEmpty) {
            val ok = dispatchStroke(Path().apply { moveTo(r.exactCenterX(), r.exactCenterY()) }, durationMs = 680L)
            return ok to if (ok) null else "Long-press cancelled on #$elementId"
        }
        return false to "Could not long-press #$elementId"
    }

    suspend fun performElementType(elementId: Int, text: String): Pair<Boolean, String?> {
        val node = lastNodeMap[elementId] ?: return false to "Element #$elementId not found; re-observe screen"
        if (node.isPassword) return false to "Blocked password field"
        val args = Bundle().apply {
            putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, text)
        }
        // Expand/focus search bars (YouTube, Chrome, Play Store) before setting text.
        runCatching { node.performAction(AccessibilityNodeInfo.ACTION_CLICK) }
        runCatching { node.performAction(AccessibilityNodeInfo.ACTION_FOCUS) }
        val direct = runCatching { node.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, args) }.getOrDefault(false)
        if (direct) return true to null

        delay(220L)
        val focused = runCatching { rootInActiveWindow?.findFocus(AccessibilityNodeInfo.FOCUS_INPUT) }.getOrNull()
        if (focused != null && !focused.isPassword) {
            val ok = runCatching { focused.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, args) }.getOrDefault(false)
            if (ok) return true to null
        }
        return false to "Element #$elementId expanded/focused; re-observe and type into the active input field"
    }

    fun performFocusedType(text: String): Pair<Boolean, String?> {
        val focused = runCatching { rootInActiveWindow?.findFocus(AccessibilityNodeInfo.FOCUS_INPUT) }.getOrNull()
            ?: return false to "No focused text input field"
        if (focused.isPassword) return false to "Blocked password field"
        val args = Bundle().apply {
            putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, text)
        }
        val ok = runCatching { focused.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, args) }.getOrDefault(false)
        return ok to if (ok) null else "Could not set text on focused field"
    }

    fun performGlobalKey(key: String): Pair<Boolean, String?> = when (val k = key.trim().lowercase()) {
        "back", "escape", "esc" -> performGlobalAction(GLOBAL_ACTION_BACK) to null
        "home" -> performGlobalAction(GLOBAL_ACTION_HOME) to null
        "recents", "overview", "alt+tab" -> performGlobalAction(GLOBAL_ACTION_RECENTS) to null
        "notifications" -> performGlobalAction(GLOBAL_ACTION_NOTIFICATIONS) to null
        "enter", "return", "search", "go", "submit", "done" -> performImeSubmit()
        else -> false to "Unsupported key '$k' (use enter, search, back, home, recents, notifications)"
    }

    private fun performImeSubmit(): Pair<Boolean, String?> {
        val focused = runCatching { rootInActiveWindow?.findFocus(AccessibilityNodeInfo.FOCUS_INPUT) }.getOrNull()
        if (focused != null && Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val imeOk = runCatching {
                focused.performAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_IME_ENTER.id)
            }.getOrDefault(false)
            if (imeOk) return true to null
        }
        // Fallback: click a visible Search/Go/Submit/بحث button in the active window.
        val root = runCatching { rootInActiveWindow }.getOrNull() ?: return false to "No active window for Enter/Search"
        val labels = setOf("search", "go", "submit", "enter", "بحث", "إرسال", "انتقال", "ابحث")
        fun findSubmit(node: AccessibilityNodeInfo?, depth: Int): AccessibilityNodeInfo? {
            if (node == null || depth > 12) return null
            val txt = node.text?.toString()?.trim()?.lowercase().orEmpty()
            val desc = node.contentDescription?.toString()?.trim()?.lowercase().orEmpty()
            if ((txt in labels || desc in labels) && node.isEnabled && node.isClickable) {
                return node
            }
            for (i in 0 until node.childCount) {
                findSubmit(runCatching { node.getChild(i) }.getOrNull(), depth + 1)?.let { return it }
            }
            return null
        }
        val btn = findSubmit(root, 0)
        if (btn != null && runCatching { btn.performAction(AccessibilityNodeInfo.ACTION_CLICK) }.getOrDefault(false)) {
            return true to null
        }
        return false to "IME Enter/Search action unavailable; try clicking the Search button or using open \"youtube:QUERY\""
    }

    fun openTarget(target: String): Pair<Boolean, String?> {
        return when (val resolved = AppAliases.resolve(target)) {
            is OpenTarget.YoutubeSearch -> {
                val url = AppAliases.youtubeSearchUrl(resolved.query)
                val ytIntent = Intent(Intent.ACTION_VIEW, Uri.parse(url)).apply {
                    setPackage("com.google.android.youtube")
                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                }
                if (runCatching { startActivity(ytIntent); true }.getOrDefault(false)) {
                    return true to null
                }
                val webIntent = Intent(Intent.ACTION_VIEW, Uri.parse(url)).apply {
                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                }
                if (runCatching { startActivity(webIntent); true }.getOrDefault(false)) {
                    return true to null
                }
                false to "Could not open YouTube search for '${resolved.query}'"
            }

            is OpenTarget.Url -> {
                val intent = Intent(Intent.ACTION_VIEW, Uri.parse(resolved.url)).apply {
                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                }
                val ok = runCatching { startActivity(intent); true }.getOrDefault(false)
                ok to if (ok) null else "No app can open URL ${resolved.url}"
            }

            is OpenTarget.App -> openApp(resolved.query, resolved.preferredPackage)
        }
    }

    private fun openApp(query: String, preferredPackage: String?): Pair<Boolean, String?> {
        if (preferredPackage == "android.settings.SETTINGS") {
            val intent = Intent(Settings.ACTION_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            val ok = runCatching { startActivity(intent); true }.getOrDefault(false)
            return ok to if (ok) null else "Could not open Settings"
        }
        val pm = packageManager
        if (!preferredPackage.isNullOrBlank()) {
            val direct = runCatching {
                pm.getLaunchIntentForPackage(preferredPackage)?.apply { addFlags(Intent.FLAG_ACTIVITY_NEW_TASK) }
            }.getOrNull()
            if (direct != null && runCatching { startActivity(direct); true }.getOrDefault(false)) {
                return true to null
            }
        }
        return runCatching {
            val lower = query.trim().lowercase()
            val launchable = pm.getInstalledApplications(PackageManager.GET_META_DATA)
                .filter { pm.getLaunchIntentForPackage(it.packageName) != null }
            val match = launchable.firstOrNull { pm.getApplicationLabel(it).toString().equals(query.trim(), ignoreCase = true) }
                ?: launchable.firstOrNull { it.packageName.equals(query.trim(), ignoreCase = true) }
                ?: launchable.firstOrNull { pm.getApplicationLabel(it).toString().lowercase().startsWith(lower) }
                ?: launchable.firstOrNull { pm.getApplicationLabel(it).toString().lowercase().contains(lower) }
                ?: launchable.firstOrNull { it.packageName.lowercase().contains(lower) }
                ?: return false to "App '$query' is not installed on this device"
            val launch = pm.getLaunchIntentForPackage(match.packageName)?.apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            } ?: return false to "App '$query' has no launch activity"
            startActivity(launch)
            true to null
        }.getOrElse { exc ->
            false to "Could not open '$query': ${exc.message ?: exc.javaClass.simpleName}"
        }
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
