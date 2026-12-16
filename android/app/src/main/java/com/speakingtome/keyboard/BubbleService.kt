package com.speakingtome.keyboard

import android.Manifest
import android.accessibilityservice.AccessibilityService
import android.annotation.SuppressLint
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.PixelFormat
import android.os.Bundle
import android.os.SystemClock
import android.provider.Settings
import android.util.Log
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.WindowManager
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.TextView
import android.widget.Toast
import com.speakingtome.core.DictationException
import com.speakingtome.core.Engine
import com.speakingtome.core.FieldText
import com.speakingtome.core.fieldTextAllowed
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlin.math.abs

/**
 * The floating microphone: a bubble over the other apps, shown while a text
 * field has the focus, that keeps the user's own keyboard. It never takes the
 * focus, so the field stays active while the user speaks; the text is then
 * written at the cursor through accessibility, or pasted when the app refuses.
 *
 * Accessibility is used for that only: the service reads the focused field
 * (its text only when the user allows it, never a password) and nothing else.
 */
class BubbleService : AccessibilityService() {
    private enum class Phase { IDLE, RECORDING, PROCESSING }

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private val engine by lazy { Engine() }
    private val recorder = Recorder()
    private lateinit var prefs: Prefs
    private val audioFocus by lazy { AudioFocus(this) }

    private var phase = Phase.IDLE
    private var handsFree = false
    private var job: Job? = null
    private var meter: Job? = null
    private var visibilityCheck: Job? = null

    private lateinit var wm: WindowManager
    private lateinit var bubble: FrameLayout
    private lateinit var mic: ImageView
    private lateinit var level: View
    private lateinit var redo: TextView
    private var panel: View? = null
    private lateinit var params: WindowManager.LayoutParams
    private var shown = false

    override fun onServiceConnected() {
        super.onServiceConnected()
        prefs = Prefs(this)
        wm = getSystemService(WindowManager::class.java)
        createBubble()
        updateVisibility()
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {
        // Focus moves come in bursts: look once they settle.
        visibilityCheck?.cancel()
        visibilityCheck = scope.launch {
            delay(150)
            updateVisibility()
        }
    }

    override fun onInterrupt() {}

    override fun onDestroy() {
        recorder.cancel()
        audioFocus.abandon()
        closePanel()
        if (shown) runCatching { wm.removeView(bubble) }
        scope.cancel()
        engine.close()
        super.onDestroy()
    }

    // --- Bubble ---------------------------------------------------------------

    @SuppressLint("ClickableViewAccessibility")
    private fun createBubble() {
        val size = dp(64)
        val micSize = dp(52)
        // As on Windows: dark glass, teal microphone drawn with lines, a red ring while listening.
        level = View(this).apply {
            setBackgroundResource(R.drawable.bubble_ring)
            visibility = View.INVISIBLE
        }
        mic = ImageView(this).apply {
            setBackgroundResource(R.drawable.bubble_bg)
            setImageResource(R.drawable.ic_mic_line)
            imageTintList = android.content.res.ColorStateList(
                arrayOf(intArrayOf(android.R.attr.state_activated), intArrayOf()),
                intArrayOf(getColor(R.color.bubble_rec_icon), getColor(R.color.bubble_icon)),
            )
            scaleType = ImageView.ScaleType.CENTER
            elevation = dp(6).toFloat()
            contentDescription = getString(R.string.bubble_label)
        }
        // "Write again": the last dictations, to put back at the cursor.
        redo = TextView(this).apply {
            text = "↺"
            textSize = 13f
            gravity = Gravity.CENTER
            setTextColor(0xFFFFFFFF.toInt())
            setBackgroundResource(R.drawable.bubble_chip)
            elevation = dp(7).toFloat()
            contentDescription = getString(R.string.recent_title)
            setOnClickListener { togglePanel() }
        }
        bubble = FrameLayout(this).apply {
            addView(level, FrameLayout.LayoutParams(size, size, Gravity.CENTER))
            addView(mic, FrameLayout.LayoutParams(micSize, micSize, Gravity.CENTER))
            addView(redo, FrameLayout.LayoutParams(dp(26), dp(26), Gravity.BOTTOM or Gravity.START))
            setOnTouchListener { _, e -> onTouch(e); true }
        }
        params = WindowManager.LayoutParams(
            dp(76), dp(76),
            WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
            // Never focusable: the field of the app below keeps the focus and its keyboard.
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL,
            PixelFormat.TRANSLUCENT,
        ).apply {
            gravity = Gravity.TOP or Gravity.START
            val screen = resources.displayMetrics
            y = prefs.bubbleY.takeIf { it >= 0 } ?: (screen.heightPixels * 0.35).toInt()
            x = if (prefs.bubbleSide == 0) 0 else screen.widthPixels - dp(76)
        }
        placeRedo()
    }

    /** The ↺ chip sits on the side of the bubble facing the screen. */
    private fun placeRedo() {
        val right = prefs.bubbleSide != 0
        (redo.layoutParams as FrameLayout.LayoutParams).gravity = Gravity.BOTTOM or (if (right) Gravity.START else Gravity.END)
        redo.requestLayout()
        redo.visibility = if (phase == Phase.IDLE && hasHistory()) View.VISIBLE else View.GONE
    }

    private fun hasHistory() = prefs.historyOn && runCatching { History.get(this).list(limit = 1).isNotEmpty() }.getOrDefault(false)

    /** Shown while an editable field has the focus, and always during a dictation. */
    private fun updateVisibility() {
        if (!::bubble.isInitialized) return
        val want = phase != Phase.IDLE || focusedField()?.isEditable == true
        if (want && !shown) {
            runCatching { wm.addView(bubble, params) }.onSuccess { shown = true }
        } else if (!want && shown) {
            closePanel()
            runCatching { wm.removeView(bubble) }
            shown = false
        }
    }

    private var downX = 0f
    private var downY = 0f
    private var startX = 0
    private var startY = 0
    private var pressedAt = 0L
    private var dragging = false

    private fun onTouch(e: MotionEvent) {
        val slop = ViewConfiguration.get(this).scaledTouchSlop
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                downX = e.rawX; downY = e.rawY
                startX = params.x; startY = params.y
                pressedAt = SystemClock.uptimeMillis()
                dragging = false
                // Listen at once, so push-to-talk loses no word; a drag cancels it.
                if (phase == Phase.IDLE) {
                    bubble.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
                    handsFree = false
                    start()
                }
            }
            MotionEvent.ACTION_MOVE -> {
                val dx = e.rawX - downX
                val dy = e.rawY - downY
                if (!dragging && (abs(dx) > slop * 2 || abs(dy) > slop * 2)) {
                    dragging = true
                    closePanel()
                    if (phase == Phase.RECORDING && !handsFree) cancelDictation()
                }
                if (dragging) {
                    params.x = startX + dx.toInt()
                    params.y = startY + dy.toInt()
                    if (shown) wm.updateViewLayout(bubble, params)
                }
            }
            MotionEvent.ACTION_UP -> {
                if (dragging) {
                    snapToEdge()
                    return
                }
                if (phase != Phase.RECORDING) return
                val held = SystemClock.uptimeMillis() - pressedAt
                when {
                    handsFree -> finish()
                    held >= HOLD_MS -> finish()
                    else -> handsFree = true // A short tap: hands-free, until the next tap.
                }
            }
            MotionEvent.ACTION_CANCEL -> if (phase == Phase.RECORDING && !handsFree) cancelDictation()
        }
    }

    private fun snapToEdge() {
        val width = resources.displayMetrics.widthPixels
        val right = params.x + params.width / 2 > width / 2
        params.x = if (right) width - params.width else 0
        params.y = params.y.coerceIn(0, resources.displayMetrics.heightPixels - params.height)
        if (shown) wm.updateViewLayout(bubble, params)
        prefs.bubbleSide = if (right) 1 else 0
        prefs.bubbleY = params.y
        placeRedo()
    }

    // --- Dictation ------------------------------------------------------------

    private fun start() {
        if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            toast(getString(R.string.need_mic_app))
            return
        }
        audioFocus.request()
        if (!recorder.start()) {
            audioFocus.abandon()
            toast(getString(R.string.e_other))
            return
        }
        phase = Phase.RECORDING
        closePanel()
        redo.visibility = View.GONE
        mic.isActivated = true
        level.visibility = View.VISIBLE
        val keys = prefs.keys
        scope.launch { runCatching { engine.warm(keys) } }
        val started = SystemClock.uptimeMillis()
        meter = scope.launch {
            while (isActive && phase == Phase.RECORDING) {
                val s = 0.85f + minOf(0.35f, kotlin.math.sqrt(recorder.level.coerceIn(0f, 1f)) * 0.6f)
                level.animate().scaleX(s).scaleY(s).setDuration(60).start()
                if (SystemClock.uptimeMillis() - started > MAX_RECORDING_MS) {
                    finish()
                    break
                }
                delay(50)
            }
        }
    }

    private fun finish() {
        if (phase != Phase.RECORDING) return
        val releasedAt = SystemClock.uptimeMillis()
        val pcm = recorder.stop()
        audioFocus.abandon()
        meter?.cancel()
        phase = Phase.PROCESSING
        mic.isActivated = false
        level.visibility = View.INVISIBLE
        // Busy, as on Windows: the microphone turns.
        mic.animate().rotationBy(360f * 60).setDuration(60_000).setInterpolator(android.view.animation.LinearInterpolator()).start()

        val node = focusedField()
        val pkg = node?.packageName?.toString().orEmpty()
        val field = node?.let { readField(it, pkg) }
        val config = prefs.config(pkg)
        val keys = prefs.keys
        job = scope.launch {
            try {
                val r = engine.dictate(pcm, Recorder.RATE.toUInt(), keys, config, field)
                insert(node, r.text)
                prefs.saveTiming(r, releasedAt)
                remember(prefs, r, pkg, config.category)
            } catch (e: DictationException.Failed) {
                Log.w(TAG, "bubble dictation failed: ${e.code}: ${e.detail}") // Never the text.
                toast(dictationError(e.code))
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.e(TAG, "bubble dictation failed", e)
                toast(getString(R.string.e_other) + " (${e.javaClass.simpleName})")
            } finally {
                showIdle()
            }
        }
    }

    private fun cancelDictation() {
        job?.cancel()
        meter?.cancel()
        recorder.cancel()
        audioFocus.abandon()
        showIdle()
    }

    private fun showIdle() {
        phase = Phase.IDLE
        mic.isActivated = false
        mic.animate().cancel()
        mic.rotation = 0f
        level.visibility = View.INVISIBLE
        placeRedo()
        updateVisibility()
    }

    // --- Write again ----------------------------------------------------------

    private fun togglePanel() {
        if (panel != null) closePanel() else openPanel()
    }

    /** The last dictations, beside the bubble; one tap writes it again at the cursor. */
    @SuppressLint("ClickableViewAccessibility")
    private fun openPanel() {
        val items = runCatching { History.get(this).list(limit = 5) }.getOrDefault(emptyList())
        if (items.isEmpty()) return
        val font = resources.getFont(R.font.jakarta)
        val box = android.widget.LinearLayout(this).apply {
            orientation = android.widget.LinearLayout.VERTICAL
            setBackgroundResource(R.drawable.panel_bg)
            setPadding(dp(6), dp(8), dp(6), dp(6))
            elevation = dp(8).toFloat()
        }
        box.addView(TextView(this).apply {
            setText(R.string.recent_title)
            typeface = android.graphics.Typeface.create(font, android.graphics.Typeface.BOLD)
            textSize = 12f
            setTextColor(0xFF94A3B8.toInt())
            setPadding(dp(10), dp(2), dp(10), dp(6))
        })
        for (item in items) {
            box.addView(TextView(this).apply {
                text = item.text
                typeface = font
                textSize = 14f
                maxLines = 2
                ellipsize = android.text.TextUtils.TruncateAt.END
                setTextColor(0xFFF1F5F9.toInt())
                setBackgroundResource(R.drawable.btn_ghost)
                setPadding(dp(10), dp(8), dp(10), dp(8))
                setOnClickListener {
                    closePanel()
                    writeAgain(item.text)
                }
            })
        }
        box.addView(TextView(this).apply {
            setText(R.string.recent_all)
            typeface = android.graphics.Typeface.create(font, android.graphics.Typeface.BOLD)
            textSize = 13f
            setTextColor(getColor(R.color.bubble_icon))
            setBackgroundResource(R.drawable.btn_ghost)
            setPadding(dp(10), dp(8), dp(10), dp(6))
            setOnClickListener {
                closePanel()
                startActivity(android.content.Intent(this@BubbleService, SettingsActivity::class.java).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK))
            }
        })
        // A tap anywhere else closes it.
        box.setOnTouchListener { _, e ->
            if (e.actionMasked == MotionEvent.ACTION_OUTSIDE) closePanel()
            false
        }
        val screen = resources.displayMetrics
        val width = minOf(dp(300), screen.widthPixels - dp(90))
        val p = WindowManager.LayoutParams(
            width, WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_WATCH_OUTSIDE_TOUCH,
            PixelFormat.TRANSLUCENT,
        ).apply {
            gravity = Gravity.TOP or Gravity.START
            x = if (prefs.bubbleSide == 0) params.x + params.width else params.x - width
            y = (params.y - dp(40)).coerceIn(dp(24), maxOf(dp(24), screen.heightPixels - dp(420)))
        }
        runCatching { wm.addView(box, p) }.onSuccess { panel = box }
    }

    private fun closePanel() {
        panel?.let { runCatching { wm.removeView(it) } }
        panel = null
    }

    /** A past dictation, at the cursor of the focused field, with a space before it if needed. */
    private fun writeAgain(text: String) {
        val node = focusedField()
        val before = node?.takeIf { !it.isPassword }?.let { n ->
            val t = textOf(n)
            val (s, _) = selection(n, t)
            t.substring(0, s)
        }.orEmpty()
        val spaced = if (before.isNotEmpty() && !before.last().isWhitespace() && text.firstOrNull()?.isLetterOrDigit() == true) " $text" else text
        insert(node, spaced)
    }

    // --- The field --------------------------------------------------------------

    private fun focusedField(): AccessibilityNodeInfo? =
        runCatching { findFocus(AccessibilityNodeInfo.FOCUS_INPUT) }.getOrNull()

    /** The field's own text, without its hint. */
    private fun textOf(node: AccessibilityNodeInfo): String =
        if (node.isShowingHintText) "" else node.text?.toString().orEmpty()

    /** The text around the cursor, when the user allows it: never in a password field or a password manager. */
    private fun readField(node: AccessibilityNodeInfo, pkg: String): FieldText? {
        if (!prefs.useFieldText || node.isPassword || !fieldTextAllowed(pkg)) return null
        val text = textOf(node)
        val (s, e) = selection(node, text)
        return FieldText(text.substring(maxOf(0, s - 1500), s), text.substring(e, minOf(text.length, e + 300)))
    }

    private fun selection(node: AccessibilityNodeInfo, text: String): Pair<Int, Int> {
        var s = node.textSelectionStart
        var e = node.textSelectionEnd
        if (s < 0 || e < 0 || s > text.length || e > text.length) { s = text.length; e = text.length }
        return minOf(s, e) to maxOf(s, e)
    }

    /**
     * At the cursor of the field that had the focus when the dictation ended:
     * set as the field's text (the app is told, as when the user types), or
     * pasted if the app ignores that; in the clipboard if the field is gone.
     */
    private fun insert(target: AccessibilityNodeInfo?, dictated: String) {
        val node = target?.takeIf { it.refresh() && it.isEditable }
        if (node == null || node.isPassword) {
            copy(dictated)
            toast(getString(R.string.copied))
            return
        }
        val text = textOf(node)
        val (s, e) = selection(node, text)
        val wanted = text.substring(0, s) + dictated + text.substring(e)
        val set = node.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, Bundle().apply {
            putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, wanted)
        })
        if (set && node.refresh() && textOf(node) == wanted) {
            val cursor = s + dictated.length
            node.performAction(AccessibilityNodeInfo.ACTION_SET_SELECTION, Bundle().apply {
                putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, cursor)
                putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, cursor)
            })
            return
        }
        // Rich editors and web pages: paste, which they all take.
        copy(dictated)
        if (!node.performAction(AccessibilityNodeInfo.ACTION_PASTE)) toast(getString(R.string.copied))
    }

    private fun copy(text: String) {
        getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("Speaking To Me", text))
    }

    // --- Little things ----------------------------------------------------------

    private fun toast(message: String) = Toast.makeText(this, message, Toast.LENGTH_LONG).show()

    private fun dp(v: Int) = (v * resources.displayMetrics.density).toInt()

    companion object {
        private const val TAG = "SpeakingToMe"
        private const val HOLD_MS = 300L
        private const val MAX_RECORDING_MS = 120_000L

        /** Whether the user turned the bubble on in the accessibility settings. */
        fun isEnabled(context: Context): Boolean {
            val list = Settings.Secure.getString(context.contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES).orEmpty()
            return list.split(':').any { it.startsWith(context.packageName + "/") }
        }
    }
}
