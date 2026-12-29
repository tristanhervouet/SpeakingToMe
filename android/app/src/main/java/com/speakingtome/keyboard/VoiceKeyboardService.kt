package com.speakingtome.keyboard

import android.widget.Toast
import com.speakingtome.core.spokenAction
import com.speakingtome.core.correctedNames
import com.speakingtome.core.isSpokenInstruction
import android.view.Gravity
import android.widget.FrameLayout
import android.Manifest
import android.annotation.SuppressLint
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.content.pm.PackageManager
import android.inputmethodservice.InputMethodService
import android.os.SystemClock
import android.text.InputType
import android.util.Log
import android.view.HapticFeedbackConstants
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.ImageView
import android.widget.TextView
import com.speakingtome.core.DictationException
import com.speakingtome.core.Engine
import com.speakingtome.core.spaced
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

/**
 * The voice keyboard: hold the microphone to talk, or tap it for hands-free
 * dictation and tap again to finish. The text goes straight into the field
 * with `commitText`, so no clipboard is involved.
 */
class VoiceKeyboardService : InputMethodService() {
    private enum class Phase { IDLE, RECORDING, PROCESSING }

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private val engine by lazy { Engine() }
    private val recorder by lazy { Recorder(this) }
    private lateinit var prefs: Prefs
    private val audioFocus by lazy { AudioFocus(this) }
    private val sounds by lazy { Sounds(this) }

    private var phase = Phase.IDLE
    private var handsFree = false
    private var pressedAt = 0L
    private var job: Job? = null
    private var meter: Job? = null
    /** Opened by another keyboard's microphone key: go back to it afterwards. */
    private var openedForVoice = false

    private var root: View? = null
    private lateinit var status: TextView
    private lateinit var lang: TextView
    private lateinit var cancel: TextView
    private lateinit var correctKey: TextView
    private lateinit var mic: ImageView
    private lateinit var level: View
    private lateinit var enter: TextView
    private lateinit var micArea: FrameLayout
    /** The names fixed by hand, offered for the dictionary. */
    private var offer: WordsOffer? = null

    override fun onCreate() {
        super.onCreate()
        prefs = Prefs(this)
    }

    override fun onDestroy() {
        recorder.cancel()
        scope.cancel()
        engine.close()
        sounds.release()
        super.onDestroy()
    }

    @SuppressLint("ClickableViewAccessibility", "InflateParams")
    override fun onCreateInputView(): View {
        val v = layoutInflater.inflate(R.layout.keyboard, null)
        status = v.findViewById(R.id.status)
        lang = v.findViewById(R.id.lang)
        cancel = v.findViewById(R.id.cancel)
        correctKey = v.findViewById(R.id.correct)
        correctKey.setOnClickListener { haptic(it); correct() }
        mic = v.findViewById(R.id.mic)
        level = v.findViewById(R.id.level)
        enter = v.findViewById(R.id.key_enter)
        micArea = v.findViewById(R.id.mic_area)

        mic.setOnTouchListener { view, e -> onMicTouch(view, e); true }
        cancel.setOnClickListener { cancelDictation(getString(R.string.cancelled)) }
        lang.setOnClickListener { cycleLanguage() }
        status.setOnClickListener {
            if (!hasMicPermission()) openSettings()
        }

        v.findViewById<View>(R.id.key_switch).apply {
            setOnClickListener { haptic(it); switchBack() }
            setOnLongClickListener { imm().showInputMethodPicker(); true }
        }
        v.findViewById<View>(R.id.key_comma).setOnClickListener { haptic(it); type(",") }
        v.findViewById<View>(R.id.key_period).setOnClickListener { haptic(it); type(".") }
        v.findViewById<View>(R.id.key_question).setOnClickListener { haptic(it); type("?") }
        v.findViewById<View>(R.id.key_space).setOnClickListener { haptic(it); type(" ") }
        v.findViewById<View>(R.id.key_backspace).setOnTouchListener { view, e -> onBackspaceTouch(view, e); true }
        enter.setOnClickListener { haptic(it); pressEnter() }

        // The keyboard is drawn to the bottom edge: keep its keys above the navigation bar.
        val bottom = v.paddingBottom
        v.setOnApplyWindowInsetsListener { view, insets ->
            val nav = insets.getInsets(android.view.WindowInsets.Type.navigationBars()).bottom
            view.setPadding(view.paddingLeft, view.paddingTop, view.paddingRight, bottom + nav)
            insets
        }

        root = v
        showIdle()
        return v
    }

    /** Shown even with a physical keyboard: it has nothing to type, only the microphone. */
    override fun onEvaluateInputViewShown(): Boolean {
        super.onEvaluateInputViewShown()
        return true
    }

    override fun onStartInputView(info: EditorInfo, restarting: Boolean) {
        super.onStartInputView(info, restarting)
        enter.text = when (enterAction(info)) {
            EditorInfo.IME_ACTION_SEND -> "➤"
            EditorInfo.IME_ACTION_SEARCH -> "⌕"
            EditorInfo.IME_ACTION_GO, EditorInfo.IME_ACTION_NEXT -> "→"
            EditorInfo.IME_ACTION_DONE -> "✓"
            else -> "↵"
        }
        lang.text = languageLabel(prefs.language)
        if (phase == Phase.IDLE) showIdle()
        // Opened from another keyboard's microphone key: listen at once.
        val voice = imm().currentInputMethodSubtype?.mode == "voice"
        if (voice && !restarting && phase == Phase.IDLE) {
            openedForVoice = true
            handsFree = true
            start()
        }
    }

    override fun onFinishInputView(finishingInput: Boolean) {
        offer?.dismiss()
        if (phase == Phase.RECORDING) cancelDictation(null)
        super.onFinishInputView(finishingInput)
    }

    // --- Microphone ---------------------------------------------------------

    private fun onMicTouch(view: View, e: MotionEvent) {
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                pressedAt = SystemClock.uptimeMillis()
                when (phase) {
                    Phase.IDLE -> {
                        haptic(view, HapticFeedbackConstants.LONG_PRESS)
                        handsFree = false
                        start()
                    }
                    else -> {}
                }
            }
            MotionEvent.ACTION_UP -> {
                if (phase != Phase.RECORDING) return
                val held = SystemClock.uptimeMillis() - pressedAt
                when {
                    handsFree -> finish() // The tap that ends a hands-free dictation.
                    held >= HOLD_MS -> finish() // Push-to-talk released.
                    else -> {
                        // A short tap: hands-free, until the next tap.
                        handsFree = true
                        status.text = getString(R.string.listening_free)
                    }
                }
            }
            MotionEvent.ACTION_CANCEL -> if (phase == Phase.RECORDING && !handsFree) cancelDictation(null)
        }
    }

    private fun start() {
        offer?.dismiss() // A new dictation: the names offered are not added.
        if (!hasMicPermission()) {
            showError(getString(R.string.need_mic))
            return
        }
        requestFocus()
        if (!recorder.start()) {
            abandonFocus()
            showError(getString(R.string.e_other))
            return
        }
        phase = Phase.RECORDING
        if (prefs.dictationSounds) sounds.start()
        mic.isActivated = true
        cancel.visibility = View.VISIBLE
        correctKey.visibility = View.GONE
        level.visibility = View.VISIBLE
        status.setTextColor(getColor(R.color.muted))
        status.text = getString(if (handsFree) R.string.listening_free else R.string.listening)
        val keys = prefs.keys
        scope.launch { runCatching { engine.warm(keys) } }
        val started = SystemClock.uptimeMillis()
        meter = scope.launch {
            while (isActive && phase == Phase.RECORDING) {
                val s = 1f + recorder.level.coerceIn(0f, 1f) * 0.5f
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
        abandonFocus()
        if (prefs.dictationSounds) sounds.end()
        meter?.cancel()
        phase = Phase.PROCESSING
        mic.isActivated = false
        level.visibility = View.INVISIBLE
        status.text = getString(R.string.processing)

        val info = currentInputEditorInfo
        val pkg = info?.packageName.orEmpty()
        val fieldId = info?.fieldId
        val field = readField(info)
        val config = prefs.config(pkg)
        val keys = prefs.keys
        // The names fixed by hand in the last dictation, still before the cursor of this field.
        val previous = lastCommitted
        val learnt = if (prefs.learnWords && field != null && previous != null && lastReplaced.isEmpty() && lastField == pkg to fieldId) {
            runCatching { correctedNames(previous, field.before, prefs.dictionary) }.getOrDefault(emptyList())
        } else {
            emptyList()
        }
        job = scope.launch {
            try {
                val r = engine.dictate(pcm, Recorder.RATE.toUInt(), keys, config, field)
                val now = currentInputEditorInfo
                val action = if (config.voiceCommands) spokenAction(r.raw) else null
                val sameField = now != null && now.packageName == pkg && now.fieldId == fieldId
                if (action == "correct" && sameField) {
                    correct()
                } else if (action != null && now != null && sameField) {
                    if (action == "undo") undo() else send(now)
                    done()
                } else if (sameField && config.voiceCommands && isSpokenInstruction(r.raw)) {
                    transform(r.raw, pkg, fieldId, config.category)
                } else if (now != null && sameField) {
                    val ic = currentInputConnection
                    // The spaces that join it to the text around, even when that text is not sent.
                    val before = ic?.getTextBeforeCursor(40, 0)?.toString().orEmpty()
                    val after = ic?.getTextAfterCursor(40, 0)?.toString().orEmpty()
                    val text = spaced(before, after, r.text.trim())
                    ic?.commitText(text, 1)
                    lastCommitted = text
                    lastReplaced = ""
                    lastField = pkg to fieldId
                    prefs.saveTiming(r, releasedAt, micLine(recorder))
                    remember(prefs, r, pkg, config.category)
                    // Offered only while the keyboard stays open.
                    val leaving = openedForVoice || prefs.autoReturn
                    done()
                    if (learnt.isNotEmpty() && !leaving) offerWords(learnt)
                } else {
                    getSystemService(ClipboardManager::class.java)
                        .setPrimaryClip(ClipData.newPlainText("Speaking To Me", r.text))
                    remember(prefs, r, pkg, config.category)
                    showError(getString(R.string.field_changed))
                }
            } catch (e: DictationException.Failed) {
                Log.w(TAG, "dictation failed: ${e.code}: ${e.detail}") // Never the text.
                prefs.saveFailure(e, releasedAt, micLine(recorder))
                showError(dictationError(e.code))
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.e(TAG, "dictation failed", e)
                showError(getString(R.string.e_other) + " (${e.javaClass.simpleName})")
            }
        }
    }

    /** Back to idle after a dictation, and to the previous keyboard if wanted. */
    private fun done() {
        showIdle()
        if (openedForVoice || prefs.autoReturn) {
            openedForVoice = false
            switchBack()
        }
    }

    private fun cancelDictation(message: String?) {
        job?.cancel()
        meter?.cancel()
        recorder.cancel()
        abandonFocus()
        showIdle()
        message?.let { status.text = it }
        if (openedForVoice) {
            openedForVoice = false
            switchBack()
        }
    }

    /**
     * The text around the cursor, when the user allows it: never in password
     * fields, in incognito mode or in password managers. Kept in memory for
     * the request only.
     */
    private fun readField(info: EditorInfo?): FieldText? {
        if (!prefs.useFieldText || !mayRead(info)) return null
        val ic = currentInputConnection ?: return null
        val before = ic.getTextBeforeCursor(1500, 0)?.toString() ?: return null
        val after = ic.getTextAfterCursor(300, 0)?.toString().orEmpty()
        return FieldText(before, after)
    }

    /** Never a password field, incognito mode or a password manager. */
    private fun mayRead(info: EditorInfo?): Boolean {
        if (info == null) return false
        val variation = info.inputType and InputType.TYPE_MASK_VARIATION
        val cls = info.inputType and InputType.TYPE_MASK_CLASS
        val password = (cls == InputType.TYPE_CLASS_TEXT && variation in PASSWORD_VARIATIONS) ||
            (cls == InputType.TYPE_CLASS_NUMBER && variation == InputType.TYPE_NUMBER_VARIATION_PASSWORD)
        val incognito = info.imeOptions and EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING != 0
        return !password && !incognito && fieldTextAllowed(info.packageName.orEmpty())
    }

    // --- Correction ------------------------------------------------------------

    /**
     * Proofreads the selection, or else the sentence at the cursor, as the
     * correction shortcut of the Windows app; "efface ça" puts it back.
     */
    private fun correct() {
        if (phase == Phase.RECORDING) return
        val info = currentInputEditorInfo
        val ic = currentInputConnection
        if (!mayRead(info) || ic == null) return showError(dictationError("E:no_text"))
        val before = ic.getTextBeforeCursor(1500, 0)?.toString().orEmpty()
        val after = ic.getTextAfterCursor(300, 0)?.toString().orEmpty()
        val selected = ic.getSelectedText(0)?.toString().orEmpty()
        val pkg = info!!.packageName.orEmpty()
        val fieldId = info.fieldId
        val config = prefs.config(pkg)
        phase = Phase.PROCESSING
        correctKey.visibility = View.INVISIBLE
        status.setTextColor(getColor(R.color.muted))
        status.text = getString(R.string.correcting)
        job = scope.launch {
            try {
                val c = engine.correct(prefs.keys, prefs.language, prefs.dictionary, config.instructions, FieldText(before, after), selected)
                val now = currentInputEditorInfo
                val ic2 = currentInputConnection
                when {
                    c == null -> { showIdle(); status.text = getString(R.string.no_mistake) }
                    now == null || ic2 == null || now.packageName != pkg || now.fieldId != fieldId -> showError(getString(R.string.text_changed))
                    !replace(ic2, c) -> showError(getString(R.string.text_changed))
                    else -> {
                        recordCorrection(prefs, c, pkg, config.category)
                        showIdle()
                        status.text = correctionText(c)
                    }
                }
            } catch (e: DictationException.Failed) {
                Log.w(TAG, "correction failed: ${e.code}: ${e.detail}") // Never the text.
                showError(dictationError(e.code))
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.e(TAG, "correction failed", e)
                showError(getString(R.string.e_other) + " (${e.javaClass.simpleName})")
            }
        }
    }

    // --- Spoken instructions and learnt names -------------------------------------

    /**
     * "Plus court", "en liste à puces", "traduis en anglais": rewrites the
     * selection, or else the last dictation if it is still just before the
     * cursor, as on Windows. "Efface ça" puts the old text back.
     */
    private suspend fun transform(raw: String, pkg: String, fieldId: Int?, category: String) {
        val ic = currentInputConnection ?: return showError(getString(R.string.text_changed))
        val selected = ic.getSelectedText(0)?.toString().orEmpty()
        val last = lastCommitted
        val old = when {
            selected.isNotBlank() -> selected
            last != null && ic.getTextBeforeCursor(last.length, 0)?.toString() == last -> last
            else -> null
        }
        if (old == null) {
            showIdle()
            status.text = getString(R.string.nothing_to_transform)
            return
        }
        val t = engine.transform(prefs.keys, raw, old, prefs.dictionary)
        val now = currentInputEditorInfo
        val ic2 = currentInputConnection
        if (now == null || ic2 == null || now.packageName != pkg || now.fieldId != fieldId) return showError(getString(R.string.text_changed))
        ic2.beginBatchEdit()
        try {
            if (selected.isNotBlank()) {
                if (ic2.getSelectedText(0)?.toString() != old) return showError(getString(R.string.text_changed))
            } else {
                if (ic2.getTextBeforeCursor(old.length, 0)?.toString() != old) return showError(getString(R.string.text_changed))
                ic2.deleteSurroundingText(old.length, 0)
            }
            ic2.commitText(t.text, 1)
        } finally {
            ic2.endBatchEdit()
        }
        lastCommitted = t.text
        lastReplaced = old
        recordTransform(t, category)
        done()
    }

    /** Offers the names fixed by hand: added only with ✓, within 10 seconds. */
    private fun offerWords(words: List<String>) {
        offer?.dismiss()
        var shown: WordsOffer? = null
        shown = WordsOffer(this, words) { add ->
            micArea.removeView(shown)
            if (offer === shown) offer = null
            if (add) {
                addWords(prefs, words)
                if (phase == Phase.IDLE) status.text = getString(R.string.words_added, words.joinToString(", "))
            }
        }
        offer = shown
        val m = (8 * resources.displayMetrics.density).toInt()
        micArea.addView(shown, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.WRAP_CONTENT, Gravity.TOP).apply { setMargins(m, m / 2, m, 0) })
    }

    /** Puts the corrected text in place of the old one, if the field still holds it. */
    private fun replace(ic: android.view.inputmethod.InputConnection, c: com.speakingtome.core.Correction): Boolean {
        val left = c.left.toInt()
        val right = c.right.toInt()
        ic.beginBatchEdit()
        try {
            if (c.selection) {
                if (ic.getSelectedText(0)?.toString() != c.old) return false
            } else {
                if (ic.getTextBeforeCursor(left, 0)?.toString() != c.old.substring(0, left) ||
                    ic.getTextAfterCursor(right, 0)?.toString() != c.old.substring(left)
                ) return false
                ic.deleteSurroundingText(left, right)
            }
            ic.commitText(c.new, 1)
            lastCommitted = c.new
            lastReplaced = c.old
            return true
        } finally {
            ic.endBatchEdit()
        }
    }

    // --- Keys ---------------------------------------------------------------

    private fun type(text: String) {
        currentInputConnection?.commitText(text, 1)
    }

    private var repeat: Job? = null

    private fun onBackspaceTouch(view: View, e: MotionEvent) {
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                view.isPressed = true
                haptic(view)
                sendDownUpKeyEvents(KeyEvent.KEYCODE_DEL)
                repeat = scope.launch {
                    delay(400)
                    while (isActive) {
                        sendDownUpKeyEvents(KeyEvent.KEYCODE_DEL)
                        delay(60)
                    }
                }
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                view.isPressed = false
                repeat?.cancel()
            }
        }
    }

    private fun enterAction(info: EditorInfo): Int =
        if (info.imeOptions and EditorInfo.IME_FLAG_NO_ENTER_ACTION != 0) EditorInfo.IME_ACTION_NONE
        else info.imeOptions and EditorInfo.IME_MASK_ACTION

    private fun pressEnter() {
        val info = currentInputEditorInfo ?: return
        when (val action = enterAction(info)) {
            EditorInfo.IME_ACTION_GO, EditorInfo.IME_ACTION_SEARCH, EditorInfo.IME_ACTION_SEND,
            EditorInfo.IME_ACTION_NEXT, EditorInfo.IME_ACTION_DONE -> currentInputConnection?.performEditorAction(action)
            else -> sendDownUpKeyEvents(KeyEvent.KEYCODE_ENTER)
        }
    }

    private fun switchBack() {
        if (!switchToPreviousInputMethod()) imm().showInputMethodPicker()
    }

    private fun cycleLanguage() {
        val list = prefs.favoriteLanguages
        prefs.language = list[(list.indexOf(prefs.language) + 1) % list.size]
        lang.text = languageLabel(prefs.language)
    }

    private fun languageLabel(code: String) = if (code == "auto") getString(R.string.lang_auto) else code.uppercase()

    // --- State shown ----------------------------------------------------------

    private fun showIdle() {
        phase = Phase.IDLE
        if (root == null) return
        mic.isActivated = false
        cancel.visibility = View.GONE
        correctKey.visibility = View.VISIBLE
        level.visibility = View.INVISIBLE
        status.setTextColor(getColor(R.color.muted))
        status.text = getString(if (hasMicPermission()) R.string.hint_idle else R.string.need_mic)
    }

    private fun showError(message: String) {
        showIdle()
        status.setTextColor(getColor(R.color.error))
        status.text = message
    }

    // --- System ---------------------------------------------------------------

    private fun imm() = getSystemService(InputMethodManager::class.java)

    private fun hasMicPermission() = checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED

    private fun openSettings() {
        startActivity(Intent(this, SettingsActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    private fun haptic(v: View, kind: Int = HapticFeedbackConstants.KEYBOARD_TAP) {
        v.performHapticFeedback(kind)
    }

    private fun requestFocus() = audioFocus.request()

    private fun abandonFocus() = audioFocus.abandon()

    /** The last dictation written, for "efface ça". */
    private var lastCommitted: String? = null
    /** What a correction replaced, put back by "efface ça". */
    private var lastReplaced = ""
    /** The field of the last dictation (package, field id), for the names fixed by hand. */
    private var lastField: Pair<String, Int?>? = null

    /** "Efface ça": removes the last dictation if it is still just before the cursor. */
    private fun undo() {
        val text = lastCommitted
        lastCommitted = null
        val ic = currentInputConnection
        if (text == null || ic == null || ic.getTextBeforeCursor(text.length, 0)?.toString() != text) {
            Toast.makeText(this, R.string.nothing_to_undo, Toast.LENGTH_SHORT).show()
            return
        }
        ic.beginBatchEdit()
        ic.deleteSurroundingText(text.length, 0)
        if (lastReplaced.isNotEmpty()) ic.commitText(lastReplaced, 1)
        ic.endBatchEdit()
        lastReplaced = ""
    }

    /** "Envoie": the field's own action (send, go, search…), else the enter key. */
    private fun send(info: EditorInfo) {
        lastCommitted = null
        val ic = currentInputConnection ?: return
        val action = info.imeOptions and EditorInfo.IME_MASK_ACTION
        if (info.imeOptions and EditorInfo.IME_FLAG_NO_ENTER_ACTION == 0 &&
            action != EditorInfo.IME_ACTION_NONE && action != EditorInfo.IME_ACTION_UNSPECIFIED
        ) {
            ic.performEditorAction(action)
        } else {
            ic.sendKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_ENTER))
            ic.sendKeyEvent(KeyEvent(KeyEvent.ACTION_UP, KeyEvent.KEYCODE_ENTER))
        }
    }

    companion object {
        private const val TAG = "SpeakingToMe"
        /** Held this long, the microphone is push-to-talk; shorter, a tap. */
        private const val HOLD_MS = 300L
        private const val MAX_RECORDING_MS = 120_000L
        private val PASSWORD_VARIATIONS = setOf(
            InputType.TYPE_TEXT_VARIATION_PASSWORD,
            InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD,
            InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD,
        )
    }
}
