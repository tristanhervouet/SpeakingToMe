package com.speakingtome.keyboard

import android.os.Build
import com.speakingtome.core.spokenAction
import com.speakingtome.core.correctedNames
import com.speakingtome.core.isSpokenInstruction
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
import com.speakingtome.core.spaced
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
    private val recorder by lazy { Recorder(this) }
    private lateinit var prefs: Prefs
    private val audioFocus by lazy { AudioFocus(this) }
    private val sounds by lazy { Sounds(this) }

    private var phase = Phase.IDLE
    private var handsFree = false
    private var job: Job? = null
    private var meter: Job? = null
    private var visibilityCheck: Job? = null

    private lateinit var wm: WindowManager
    private lateinit var bubble: FrameLayout
    private lateinit var mic: ImageView
    private lateinit var level: View
    private lateinit var pill: Pill
    private lateinit var lang: TextView
    private var onLang = false
    private var pillShown = false
    private lateinit var params: WindowManager.LayoutParams
    private var shown = false
    /** Shrinking away: still in the window until its animation ends. */
    private var hiding = false

    override fun onServiceConnected() {
        super.onServiceConnected()
        prefs = Prefs(this)
        wm = getSystemService(WindowManager::class.java)
        createBubble()
        updateVisibility()
        Updates.check(this)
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
        hidePill()
        if (shown) runCatching { wm.removeView(bubble) }
        scope.cancel()
        engine.close()
        sounds.release()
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
        // The dictation language, set into the microphone; a tap changes it.
        lang = TextView(this).apply {
            textSize = 9.5f
            typeface = android.graphics.Typeface.create(resources.getFont(R.font.jakarta), android.graphics.Typeface.BOLD)
            letterSpacing = 0.02f
            setTextColor(0xFFFFFFFF.toInt())
            gravity = Gravity.CENTER
            minWidth = dp(24)
            setPadding(dp(5), 0, dp(5), 0)
            setBackgroundResource(R.drawable.bubble_lang)
            elevation = dp(7).toFloat()
        }
        bubble = FrameLayout(this).apply {
            addView(level, FrameLayout.LayoutParams(size, size, Gravity.CENTER))
            addView(mic, FrameLayout.LayoutParams(micSize, micSize, Gravity.CENTER))
            addView(lang, FrameLayout.LayoutParams(FrameLayout.LayoutParams.WRAP_CONTENT, dp(18), Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL).apply { bottomMargin = dp(5) })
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
        pill = Pill(this) { recorder.level }
        showLanguage()
    }

    /** Shown while an editable field has the focus, and always during a dictation. */
    private fun updateVisibility() {
        if (!::bubble.isInitialized) return
        val want = phase != Phase.IDLE || focusedField()?.isEditable == true
        if (want && (!shown || hiding)) {
            showLanguage()
            if (!shown) {
                bubble.alpha = 0f
                bubble.scaleX = 0.4f
                bubble.scaleY = 0.4f
                runCatching { wm.addView(bubble, params) }.onSuccess { shown = true }
            }
            hiding = false
            // It pops in, a little past its size, and settles.
            bubble.animate().cancel()
            bubble.animate().alpha(1f).scaleX(1f).scaleY(1f).setDuration(260)
                .setInterpolator(android.view.animation.OvershootInterpolator(2.2f)).withEndAction(null).start()
        } else if (!want && shown && !hiding) {
            hiding = true
            bubble.animate().cancel()
            bubble.animate().alpha(0f).scaleX(0.4f).scaleY(0.4f).setDuration(170)
                .setInterpolator(android.view.animation.AccelerateInterpolator())
                .withEndAction {
                    if (hiding) {
                        runCatching { wm.removeView(bubble) }
                        shown = false
                        hiding = false
                    }
                }.start()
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
                // On the badge itself: a short tap changes the language; held, it is push-to-talk
                // like the rest of the bubble (the words of its first moments are lost).
                onLang = phase == Phase.IDLE && lang.visibility == View.VISIBLE &&
                    e.x >= lang.left && e.x <= lang.right && e.y >= lang.top && e.y <= lang.bottom
                if (onLang) {
                    bubble.postDelayed(langHeld, HOLD_MS)
                    return
                }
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
                // Held long enough to be push-to-talk: a finger that moves a little does not drag.
                val talking = phase == Phase.RECORDING && !handsFree && SystemClock.uptimeMillis() - pressedAt >= HOLD_MS
                if (!dragging && !talking && (abs(dx) > slop * 2 || abs(dy) > slop * 2)) {
                    dragging = true
                    bubble.removeCallbacks(langHeld)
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
                if (onLang) {
                    bubble.removeCallbacks(langHeld)
                    bubble.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
                    nextLanguage()
                    return
                }
                if (phase != Phase.RECORDING) return
                val held = SystemClock.uptimeMillis() - pressedAt
                when {
                    handsFree -> finish()
                    held >= HOLD_MS -> finish()
                    else -> {
                        handsFree = true // A short tap: hands-free, until the next tap.
                        showPill(Pill.Mode.HANDS_FREE)
                    }
                }
            }
            MotionEvent.ACTION_CANCEL -> {
                bubble.removeCallbacks(langHeld)
                if (phase == Phase.RECORDING && !handsFree) cancelDictation()
            }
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
    }

    // --- Dictation ------------------------------------------------------------

    private fun start() {
        offer?.dismiss() // A new dictation: the names offered are not added.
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
        if (prefs.dictationSounds) sounds.start()
        mic.isActivated = true
        showPill(Pill.Mode.LISTENING)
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
        if (prefs.dictationSounds) sounds.end()
        meter?.cancel()
        phase = Phase.PROCESSING
        mic.isActivated = false
        level.visibility = View.INVISIBLE
        showPill(Pill.Mode.WRITING)

        val node = focusedField()
        val pkg = node?.packageName?.toString().orEmpty()
        val field = node?.let { readField(it, pkg) }
        val config = prefs.config(pkg)
        val keys = prefs.keys
        // The names fixed by hand in the last dictation, still before the cursor of this field.
        val previous = lastInsert
        val learnt = if (prefs.learnWords && field != null && previous != null && previous.old.isEmpty() && previous.node == node) {
            runCatching { correctedNames(previous.new, field.before, prefs.dictionary) }.getOrDefault(emptyList())
        } else {
            emptyList()
        }
        job = scope.launch {
            try {
                val r = engine.dictate(pcm, Recorder.RATE.toUInt(), keys, config, field)
                when (if (config.voiceCommands) spokenAction(r.raw) else null) {
                    "undo" -> undo()
                    "send" -> send(node)
                    "correct" -> correct(node, pkg, config)
                    else -> if (config.voiceCommands && isSpokenInstruction(r.raw)) {
                        transform(node, pkg, r.raw, config.category)
                    } else {
                        insert(node, r.text)
                        prefs.saveTiming(r, releasedAt, micLine(recorder))
                        remember(prefs, r, pkg, config.category)
                        if (learnt.isNotEmpty() && lastInsert != null) offerWords(learnt)
                    }
                }
            } catch (e: DictationException.Failed) {
                Log.w(TAG, "bubble dictation failed: ${e.code}: ${e.detail}") // Never the text.
                prefs.saveFailure(e, releasedAt, micLine(recorder))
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
        level.visibility = View.INVISIBLE
        hidePill()
        updateVisibility()
    }

    // --- Pill ---------------------------------------------------------------

    /** The pill of the Windows app, beside the bubble, on the side facing the screen. */
    private fun showPill(mode: Pill.Mode) {
        pill.mode = mode
        pill.measure(View.MeasureSpec.UNSPECIFIED, View.MeasureSpec.UNSPECIFIED)
        val w = pill.measuredWidth
        val h = pill.measuredHeight
        val p = WindowManager.LayoutParams(
            w, h,
            WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE,
            PixelFormat.TRANSLUCENT,
        ).apply {
            gravity = Gravity.TOP or Gravity.START
            val width = resources.displayMetrics.widthPixels
            x = if (prefs.bubbleSide == 0) params.x + params.width else params.x - w
            x = x.coerceIn(0, maxOf(0, width - w))
            y = params.y + (params.height - h) / 2
        }
        if (pillShown) runCatching { wm.updateViewLayout(pill, p) }
        else runCatching { wm.addView(pill, p) }.onSuccess { pillShown = true }
    }

    /** Auto → FR → EN → Auto; another language chosen in the app comes back to Auto. */
    /** The badge held: no language change, a push-to-talk dictation instead. */
    private val langHeld = Runnable {
        if (!onLang || dragging || phase != Phase.IDLE) return@Runnable
        onLang = false
        bubble.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
        handsFree = false
        start()
    }

    private fun nextLanguage() {
        val cycle = prefs.favoriteLanguages
        val now = cycle.indexOf(prefs.language)
        prefs.language = cycle[(now + 1) % cycle.size]
        showLanguage()
    }

    private fun showLanguage() {
        val code = prefs.language.takeIf { it != "auto" && it.isNotEmpty() }?.uppercase() ?: getString(R.string.lang_auto)
        lang.visibility = if (prefs.showLanguageBadge) View.VISIBLE else View.GONE
        lang.text = code
        lang.contentDescription = getString(R.string.lang_badge, code)
    }

    private fun hidePill() {
        if (pillShown) runCatching { wm.removeView(pill) }
        pillShown = false
    }

    // --- The field --------------------------------------------------------------

    private fun focusedField(): AccessibilityNodeInfo? =
        runCatching { findFocus(AccessibilityNodeInfo.FOCUS_INPUT) }.getOrNull()

    /** The field's own text, without its hint. */
    /** The field's own text: never its placeholder ("Message"), which some apps give as text. */
    private fun textOf(node: AccessibilityNodeInfo): String {
        val text = node.text?.toString().orEmpty()
        val hint = node.hintText?.toString()?.trim()
        return when {
            node.isShowingHintText -> ""
            !hint.isNullOrEmpty() && text.trim().equals(hint, ignoreCase = true) -> ""
            else -> text
        }
    }

    /** The text around the cursor, when the user allows it: never in a password field or a password manager. */
    private fun readField(node: AccessibilityNodeInfo, pkg: String): FieldText? {
        if (!prefs.useFieldText || node.isPassword || !fieldTextAllowed(pkg)) return null
        if (node.textSelectionStart < 0) return null // Only a placeholder, or a field that hides its text.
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
    /** What the last dictation or correction changed, for "efface ça": `new` put at `from` in place of `old`. */
    private class Undo(val node: AccessibilityNodeInfo, val pkg: String, val after: String, val from: Int, val new: String, val old: String)
    private var lastInsert: Undo? = null

    private fun keepForUndo(node: AccessibilityNodeInfo, pkg: String, from: Int, new: String, old: String) {
        lastInsert = if (node.refresh()) Undo(node, pkg, textOf(node), from, new, old) else null
    }

    /** "Efface ça": the field goes back to what it was, if nothing changed it since. */
    private fun undo() {
        val u = lastInsert
        lastInsert = null
        if (u == null || !u.node.refresh() || textOf(u.node) != u.after ||
            u.from + u.new.length > u.after.length || u.after.substring(u.from, u.from + u.new.length) != u.new
        ) {
            toast(getString(R.string.nothing_to_undo))
            return
        }
        write(u.node, u.pkg, u.after, u.from, u.from + u.new.length, u.old)
    }

    /**
     * Puts `new` in place of characters `from..to` of the field, which holds
     * `text`, and the cursor after it. Most apps take the whole new text
     * (ACTION_SET_TEXT), which leaves the clipboard alone. Some insert it
     * instead of replacing their text (Gmail's message body): those are
     * remembered, the copy they made is taken out, and from then on the
     * part is selected and pasted over. False when nothing could be written.
     */
    private fun write(node: AccessibilityNodeInfo, pkg: String, text: String, from: Int, to: Int, new: String): Boolean {
        if (pkg !in prefs.pasteApps) {
            val wanted = text.substring(0, from) + new + text.substring(to)
            val set = node.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, Bundle().apply {
                putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, wanted)
            })
            val now = if (set && node.refresh()) textOf(node) else text
            if (now == wanted) {
                select(node, from + new.length, from + new.length)
                return true
            }
            if (now != text) {
                // Taken, but not as a replacement: this app gets the paste from now on.
                Log.w(TAG, "set text altered the field in $pkg: pasting there from now on")
                prefs.addPasteApp(pkg)
                val inserted = text.substring(0, from) + wanted + text.substring(from)
                if (now != inserted) return true // Changed in a way we cannot read: touch nothing more.
                // Our text went in at the cursor, before the old part: replace both with the new one.
                select(node, from, from + wanted.length + (to - from))
                return paste(node, new)
            }
        }
        // A plain insertion goes where the cursor really is: placed by number, the cursor of some
        // editors lands at the start of the next line (Gmail), and the text with it.
        if (from != to || node.textSelectionStart != from || node.textSelectionEnd != to) select(node, from, to)
        return paste(node, new)
    }

    private fun select(node: AccessibilityNodeInfo, start: Int, end: Int) {
        node.performAction(AccessibilityNodeInfo.ACTION_SET_SELECTION, Bundle().apply {
            putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, start)
            putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, end)
        })
    }

    /** Pastes `text` over the selection; nothing pasted, it cuts the selection away. */
    private fun paste(node: AccessibilityNodeInfo, text: String): Boolean {
        if (text.isEmpty()) return node.performAction(AccessibilityNodeInfo.ACTION_CUT)
        copy(text)
        return node.performAction(AccessibilityNodeInfo.ACTION_PASTE)
    }

    /**
     * "Corrige": proofreads the selection, or else the sentence at the
     * cursor, as the correction shortcut of the Windows app. "Efface ça"
     * puts the text back.
     */
    private suspend fun correct(target: AccessibilityNodeInfo?, pkg: String, config: com.speakingtome.core.DictationConfig) {
        lastInsert = null
        val node = target?.takeIf { it.refresh() && it.isEditable && !it.isPassword && fieldTextAllowed(pkg) && it.textSelectionStart >= 0 }
            ?: return toast(dictationError("E:no_text"))
        val text = textOf(node)
        val (s, e) = selection(node, text)
        showPill(Pill.Mode.WRITING)
        val c = try {
            engine.correct(
                prefs.keys, prefs.language, prefs.dictionary, config.instructions,
                FieldText(text.substring(maxOf(0, s - 1500), s), text.substring(e, minOf(text.length, e + 300))),
                text.substring(s, e),
            )
        } catch (x: DictationException.Failed) {
            Log.w(TAG, "correction failed: ${x.code}: ${x.detail}") // Never the text.
            return toast(dictationError(x.code))
        } ?: return toast(getString(R.string.no_mistake))
        // The part of the field it replaces, which must not have changed meanwhile.
        val from = if (c.selection) s else s - c.left.toInt()
        val to = if (c.selection) e else s + c.right.toInt()
        if (!node.refresh() || textOf(node) != text || from < 0 || to > text.length || text.substring(from, to) != c.old) {
            return toast(getString(R.string.text_changed))
        }
        if (!write(node, pkg, text, from, to, c.new)) return toast(getString(R.string.copied))
        glow(node, from, from + c.new.length, corrected = true)
        keepForUndo(node, pkg, from, c.new, c.old)
        recordCorrection(prefs, c, pkg, config.category)
        toast(correctionText(c))
    }

    /**
     * "Plus court", "en liste à puces", "traduis en anglais": rewrites the
     * selection, or else the last dictation if the field still holds it, as
     * on Windows. "Efface ça" puts the old text back.
     */
    private suspend fun transform(target: AccessibilityNodeInfo?, pkg: String, raw: String, category: String) {
        val node = target?.takeIf { it.refresh() && it.isEditable && !it.isPassword && fieldTextAllowed(pkg) && it.textSelectionStart >= 0 }
            ?: return toast(getString(R.string.nothing_to_transform))
        val text = textOf(node)
        val (s, e) = selection(node, text)
        val u = lastInsert
        val (from, to) = when {
            e > s && text.substring(s, e).isNotBlank() -> s to e
            u != null && u.node == node && text == u.after && u.from + u.new.length <= text.length &&
                text.substring(u.from, u.from + u.new.length) == u.new -> u.from to u.from + u.new.length
            else -> return toast(getString(R.string.nothing_to_transform))
        }
        val old = text.substring(from, to)
        showPill(Pill.Mode.WRITING)
        val t = engine.transform(prefs.keys, raw, old, prefs.dictionary)
        if (!node.refresh() || textOf(node) != text) return toast(getString(R.string.text_changed))
        if (!write(node, pkg, text, from, to, t.text)) return toast(getString(R.string.copied))
        glow(node, from, from + t.text.length, corrected = true)
        keepForUndo(node, pkg, from, t.text, old)
        recordTransform(t, category)
    }

    // --- Names fixed by hand ------------------------------------------------------

    private var offer: WordsOffer? = null

    /** Offers the names fixed by hand, beside the bubble: added only with ✓, within 10 seconds. */
    private fun offerWords(words: List<String>) {
        offer?.dismiss()
        var shown: WordsOffer? = null
        shown = WordsOffer(this, words) { add ->
            runCatching { wm.removeView(shown) }
            if (offer === shown) offer = null
            if (add) {
                addWords(prefs, words)
                toast(getString(R.string.words_added, words.joinToString(", ")))
            }
        }
        offer = shown
        val screen = resources.displayMetrics
        val w = minOf(screen.widthPixels - dp(24), dp(340))
        val p = WindowManager.LayoutParams(
            w, WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
            // Takes taps on its buttons, never the focus: the field keeps its keyboard.
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL,
            PixelFormat.TRANSLUCENT,
        ).apply {
            gravity = Gravity.TOP or Gravity.START
            x = if (prefs.bubbleSide == 0) params.x + params.width else params.x - w
            x = x.coerceIn(dp(12), maxOf(dp(12), screen.widthPixels - w - dp(12)))
            y = maxOf(0, params.y + params.height / 2 - dp(32))
        }
        runCatching { wm.addView(shown, p) }.onFailure { offer = null }
    }

    /** "Envoie": the app's send button, found by its name; else the keyboard's enter action. */
    private fun send(target: AccessibilityNodeInfo?) {
        lastInsert = null
        val button = rootInActiveWindow?.let { findSendButton(it) }
        if (button != null && button.performAction(AccessibilityNodeInfo.ACTION_CLICK)) return
        val node = target?.takeIf { it.refresh() }
        if (node != null && Build.VERSION.SDK_INT >= Build.VERSION_CODES.R &&
            node.performAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_IME_ENTER.id)
        ) return
        toast(getString(R.string.no_send))
    }

    private fun findSendButton(root: AccessibilityNodeInfo): AccessibilityNodeInfo? {
        val queue = ArrayDeque(listOf(root))
        var seen = 0
        while (queue.isNotEmpty() && seen++ < 600) {
            val n = queue.removeFirst()
            if (n.isVisibleToUser && n.isEnabled && n.isClickable && isSendLabel(n)) return n
            for (i in 0 until n.childCount) n.getChild(i)?.let { queue.addLast(it) }
        }
        return null
    }

    private fun isSendLabel(n: AccessibilityNodeInfo): Boolean {
        val label = (n.contentDescription ?: n.text)?.toString()?.trim()?.lowercase().orEmpty()
        val id = n.viewIdResourceName?.substringAfterLast('/')?.lowercase().orEmpty()
        return label in SEND_LABELS || label.startsWith("send ") || label.startsWith("envoyer ") ||
            id == "send" || id.startsWith("send_") || id.endsWith("_send") || id.contains("send_button")
    }

    private fun insert(target: AccessibilityNodeInfo?, dictated: String) {
        lastInsert = null
        val node = target?.takeIf { it.refresh() && it.isEditable }
        if (node == null || node.isPassword) {
            copy(dictated)
            toast(getString(R.string.copied))
            return
        }
        // No cursor reported: the field may only show its placeholder ("Message"), given by
        // some apps as its text. Paste then, which goes at the real cursor and never keeps it.
        if (node.textSelectionStart < 0 || node.textSelectionEnd < 0) {
            val pkg = node.packageName?.toString().orEmpty()
            // An empty field (a new note in Keep) takes the text as it is: nothing to lose.
            if (textOf(node).isEmpty()) {
                val text = dictated.trim()
                val set = node.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, Bundle().apply {
                    putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, text)
                })
                if (set && node.refresh() && textOf(node) == text) {
                    select(node, text.length, text.length)
                    keepForUndo(node, pkg, 0, text, "")
                    glow(node, 0, text.length, corrected = false)
                    return
                }
            }
            if (!paste(node, dictated.trim())) {
                copy(dictated.trim())
                toast(getString(R.string.copied))
            }
            return
        }
        val text = textOf(node)
        val (s, e) = selection(node, text)
        // The spaces that join it to the text around, as on Windows: "phrase." + " Next".
        val dictated = spaced(text.substring(0, s), text.substring(e), dictated.trim())
        val pkg = node.packageName?.toString().orEmpty()
        if (!write(node, pkg, text, s, e, dictated)) {
            copy(dictated)
            toast(getString(R.string.copied))
            return
        }
        keepForUndo(node, pkg, s, dictated, text.substring(s, e))
        glow(node, s, s + dictated.length, corrected = false)
    }

    /** The glow over what was just written, once the field has drawn it. */
    private fun glow(node: AccessibilityNodeInfo, start: Int, end: Int, corrected: Boolean) {
        if (!prefs.insertEffect) return
        bubble.postDelayed({ if (node.refresh()) Glow.show(this, wm, node, start, end, corrected) }, 60)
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
        private val SEND_LABELS = setOf("send", "envoyer", "envoi", "send message", "envoyer le message", "envoyer un message", "enviar", "senden", "invia")
        private const val MAX_RECORDING_MS = 120_000L

        /** Whether the user turned the bubble on in the accessibility settings. */
        fun isEnabled(context: Context): Boolean {
            val list = Settings.Secure.getString(context.contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES).orEmpty()
            return list.split(':').any { it.startsWith(context.packageName + "/") }
        }
    }
}
