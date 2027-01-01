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
import com.speakingtome.core.ClipLine
import com.speakingtome.core.ClipAction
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
import android.content.res.Configuration
import android.widget.LinearLayout
import android.widget.TextView
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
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
 * The keyboard: the microphone above ordinary keys. Hold it to talk, or tap
 * it for hands-free dictation and tap again to finish. The text goes straight
 * into the field with `commitText`: no clipboard, no accessibility service.
 * What is typed is never stored, logged or sent.
 */
class VoiceKeyboardService : InputMethodService(), KeysView.Listener {
    private enum class Phase { IDLE, RECORDING, PROCESSING }
    private enum class Panel { LETTERS, SYMBOLS, MORE_SYMBOLS, NUMBERS, EMOJI, CLIPS, GIFS }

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

    private var root: View? = null
    private lateinit var status: TextView
    private lateinit var lang: TextView
    private lateinit var correctKey: TextView
    /** The style the views were made with. */
    private var look = ""
    private lateinit var mic: View
    private lateinit var voice: VoicePanel
    private lateinit var keys: KeysView
    private lateinit var emojis: EmojiPanel
    private lateinit var clips: ClipPanel
    private lateinit var gifs: GifPanel
    private lateinit var column: LinearLayout
    /** What stands beside the keys when they are on one side. */
    private lateinit var hand: LinearLayout
    private lateinit var clipKey: View
    private lateinit var gifKey: View
    private lateinit var bar: View
    /** The panel whose search the keys write in, instead of the field. */
    private var finder: Finder? = null
    private val searching get() = finder != null
    private var clipJob: Job? = null
    private lateinit var offerArea: FrameLayout
    private var panel = Panel.LETTERS
    private var kind = FieldKind.TEXT
    /** A symbol was typed: the next space goes back to the letters. */
    private var symbolTyped = false
    private var lastSpaceAt = 0L
    private var lastShiftAt = 0L

    private lateinit var words: Words
    private lateinit var strip: LinearLayout
    private lateinit var slots: List<TextView>
    /** What stands beside the microphone while it is large. */
    private lateinit var wide: List<View>
    /** Whether words are proposed in this field, whether typos are fixed, and whether new words are kept. */
    private var proposing = false
    private var correcting = false
    private var learning = false
    /** Three words beside a small microphone, instead of the large one. */
    private var compact = false
    private var telling: Job? = null
    private var widen: Job? = null
    /** The last typo fixed: a backspace right after puts back what was typed. */
    private var fixed: Fix? = null
    /** A space written after a chosen word: a comma takes its place. */
    private var autoSpace = false
    /** The names fixed by hand, offered for the dictionary. */
    private var offer: WordsOffer? = null

    override fun onCreate() {
        super.onCreate()
        prefs = Prefs(this)
        words = Words(prefs, scope)
        prefs.listen(onPrefs)
        getSystemService(ClipboardManager::class.java).addPrimaryClipChangedListener(onCopy)
    }

    // Android lets only the keyboard in use see what is copied in the other apps.
    private val onCopy = ClipboardManager.OnPrimaryClipChangedListener { takeCopy() }

    /** Adds what was just copied on the phone to the history of WinPaste. */
    private fun takeCopy() {
        if (!prefs.clipsOn || !prefs.clipsSend) return
        val clipboard = getSystemService(ClipboardManager::class.java)
        val about = clipboard.primaryClipDescription ?: return
        if (about.timestamp == prefs.clipsCopied) return
        prefs.clipsCopied = about.timestamp
        // Marked by the app it comes from, such as a password manager.
        val secret = about.extras?.getBoolean("android.content.extra.IS_SENSITIVE") == true
        if ((secret && !prefs.clipsSecret) || !about.hasMimeType("text/*")) return
        val text = clipboard.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.text?.toString() ?: return
        if (text.isBlank() || text.length > CLIP_MAX) return
        scope.launch {
            try {
                Clips.copied(this@VoiceKeyboardService, text)
            } catch (e: com.speakingtome.core.DictationException.Failed) {
                Log.w("SpeakingToMe", "copy not kept: ${e.code}")
            } catch (e: java.io.IOException) {
                Log.w("SpeakingToMe", "copy not kept: ${e.javaClass.simpleName}")
            }
        }
    }

    // Chosen in the app while the keyboard is open there: seen at once.
    private val onPrefs = android.content.SharedPreferences.OnSharedPreferenceChangeListener { _, key ->
        if (key in LOOK_KEYS && isInputViewShown && phase == Phase.IDLE) onStartInputView(currentInputEditorInfo, false)
    }

    private class Fix(val typed: String, val written: String, val after: String, val before: String)

    override fun onDestroy() {
        getSystemService(ClipboardManager::class.java).removePrimaryClipChangedListener(onCopy)
        prefs.ignore(onPrefs)
        words.close()
        recorder.cancel()
        scope.cancel()
        engine.close()
        sounds.release()
        super.onDestroy()
    }

    @SuppressLint("ClickableViewAccessibility", "InflateParams")
    override fun onCreateInputView(): View {
        look = Look.of(this, prefs)
        val ui = Look.wrap(this, look)
        val v = android.view.LayoutInflater.from(ui).inflate(R.layout.keyboard, null)
        status = v.findViewById(R.id.status)
        lang = v.findViewById(R.id.lang)
        correctKey = v.findViewById(R.id.correct)
        correctKey.setOnClickListener {
            haptic(it)
            if (proofreading || proposal != null) stopCorrection() else correct(apply = false)
        }
        mic = v.findViewById(R.id.mic)
        offerArea = v.findViewById(R.id.offer_area)
        strip = v.findViewById(R.id.words)
        slots = listOf(R.id.word_first, R.id.word_left, R.id.word_middle, R.id.word_right, R.id.word_last).map { v.findViewById(it) }
        slots.forEach { slot -> slot.setOnClickListener { haptic(it); pick(slot.text.toString()) } }
        compact = false
        bar = v.findViewById(R.id.bar)
        clipKey = v.findViewById<android.widget.ImageView>(R.id.clips).apply {
            setColorFilter(ui.getColor(R.color.key_text))
            setOnClickListener { haptic(it); openClips() }
        }
        gifKey = v.findViewById<TextView>(R.id.gifs).apply { setOnClickListener { haptic(it); openGifs() } }
        wide = listOf(v.findViewById<View>(R.id.key_switch), lang, clipKey, gifKey)
        finder = null
        mic.setOnTouchListener { view, e -> onMicTouch(view, e); true }
        lang.setOnClickListener { haptic(it); cycleLanguage() }
        v.findViewById<android.widget.ImageView>(R.id.key_switch).apply {
            setColorFilter(ui.getColor(R.color.key_text))
            setOnClickListener { haptic(it); switchBack() }
            setOnLongClickListener { imm().showInputMethodPicker(); true }
        }

        val overlay = KeyOverlay(ui)
        keys = KeysView(ui, overlay).also { it.listener = this }
        emojis = EmojiPanel(ui, prefs, { haptic(keys); type(it) }, { haptic(keys); find(emojis, Panel.EMOJI, it) }, { haptic(keys); openGifs() }, { haptic(keys); show(Panel.LETTERS) }, ::onBackspaceTouch)
        clips = ClipPanel(ui, { haptic(keys); insertClip(it) }, ::showImage, { what, c -> haptic(keys); doToClip(what, c) }, { c, f -> haptic(keys); changeClip(c.id, ClipAction.File(f)) }, { haptic(keys); find(clips, Panel.CLIPS, it) }, { haptic(keys); show(Panel.LETTERS) }, ::onBackspaceTouch)
        gifs = GifPanel(ui, scope, { haptic(keys); insertGif(it) }, { haptic(keys); find(gifs, Panel.GIFS, it) }, { haptic(keys); show(Panel.LETTERS) }, { haptic(keys); emojis.open(); show(Panel.EMOJI) })
        column = v.findViewById(R.id.column)
        column.apply {
            val wide = LinearLayout.LayoutParams.MATCH_PARENT
            for (p in listOf(clips, gifs)) addView(p, LinearLayout.LayoutParams(wide, 0))
            addView(emojis, LinearLayout.LayoutParams(wide, 0))
            addView(keys, LinearLayout.LayoutParams(wide, LinearLayout.LayoutParams.WRAP_CONTENT))
        }
        hand = LinearLayout(ui).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.BOTTOM
        }
        (v as FrameLayout).addView(hand, FrameLayout.LayoutParams(0, FrameLayout.LayoutParams.MATCH_PARENT))
        voice = VoicePanel(ui, { recorder.level }, { haptic(voice); finish() }, { haptic(voice); cancelDictation(getString(R.string.cancelled)) })
        for (over in listOf(overlay, voice)) {
            v.addView(over, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT))
        }

        // The keyboard is drawn to the bottom edge: keep its keys above the navigation bar.
        ViewCompat.setOnApplyWindowInsetsListener(v) { _, insets ->
            fitNavigationBar(insets)
            insets
        }

        root = v
        window.window?.let {
            @Suppress("DEPRECATION")
            it.navigationBarColor = Look.color(ui, R.attr.kb_ground)
            if (android.os.Build.VERSION.SDK_INT >= 29) it.isNavigationBarContrastEnforced = false
            androidx.core.view.WindowCompat.getInsetsController(it, v).isAppearanceLightNavigationBars = look == Look.LIGHT
        }
        show(Panel.LETTERS)
        showIdle()
        return v
    }

    /**
     * The bar's height even while Android calls it hidden: a keyboard rebuilt
     * by a rotation or the dark theme is told zero and not always corrected,
     * so the window manager is asked too.
     */
    private fun fitNavigationBar(insets: WindowInsetsCompat?) {
        val v = root ?: return
        val told = insets?.getInsetsIgnoringVisibility(WindowInsetsCompat.Type.navigationBars())?.bottom ?: 0
        val screen = if (android.os.Build.VERSION.SDK_INT >= 30) {
            getSystemService(android.view.WindowManager::class.java).maximumWindowMetrics.windowInsets
                .getInsetsIgnoringVisibility(android.view.WindowInsets.Type.navigationBars()).bottom
        } else {
            0
        }
        val nav = maxOf(told, screen)
        val bottom = nav + (4 * resources.displayMetrics.density).toInt()
        if (v.paddingBottom != bottom) v.setPadding(v.paddingLeft, v.paddingTop, v.paddingRight, bottom)
        // Told in the middle of a layout, the new height would be ignored and the last row cut.
        v.post { v.requestLayout() }
    }

    override fun onWindowShown() {
        super.onWindowShown()
        root?.let { v -> v.post { fitNavigationBar(ViewCompat.getRootWindowInsets(v)) } }
    }

    /** Never the full-screen editor of landscape: the field stays visible. */
    override fun onEvaluateFullscreenMode() = false

    /** Shown even with a physical keyboard: the microphone is still wanted. */
    override fun onEvaluateInputViewShown(): Boolean {
        super.onEvaluateInputViewShown()
        return true
    }

    override fun onStartInputView(info: EditorInfo, restarting: Boolean) {
        super.onStartInputView(info, restarting)
        if (look != Look.of(this, prefs)) setInputView(onCreateInputView())
        keys.enterIcon = when (enterAction(info)) {
            EditorInfo.IME_ACTION_SEND -> R.drawable.ic_key_send
            EditorInfo.IME_ACTION_SEARCH -> R.drawable.ic_key_search
            EditorInfo.IME_ACTION_GO, EditorInfo.IME_ACTION_NEXT -> R.drawable.ic_key_next
            EditorInfo.IME_ACTION_DONE -> R.drawable.ic_key_done
            else -> R.drawable.ic_key_enter
        }
        keys.vibrate = prefs.keyVibration
        // Normal: as tall as Gboard, with or without the row of digits.
        val size = when (prefs.keySize) { "small" -> 204; "large" -> 256; else -> 228 }
        keys.heightDp = if (landscape()) minOf(size - 60, 172) else size
        kind = kindOf(info)
        emojis.gifs = gifsAllowed()
        fitHand()
        showWide(!compact)
        cursor = info.initialSelEnd
        eraseText = null
        val closed = (!clipsAllowed() && (panel == Panel.CLIPS || finder === clips)) || (!gifsAllowed() && (panel == Panel.GIFS || finder === gifs))
        if (!restarting || closed) {
            finder = null
            keys.shift = Shift.OFF
            symbolTyped = false
            show(if (kind == FieldKind.NUMBER || kind == FieldKind.PHONE) Panel.NUMBERS else Panel.LETTERS)
        } else {
            show(panel)
        }
        updateShift()
        setUpWords(info)
        lang.text = languageLabel(prefs.language)
        if (phase == Phase.IDLE) showIdle()
        if (!restarting) {
            Shared.clean(this)
            takeCopy() // Made while the keyboard was not running.
            scope.launch {
                Clips.sendQuietly(this@VoiceKeyboardService)
                Clips.refreshQuietly(this@VoiceKeyboardService)
            }
        }
    }

    override fun onFinishInputView(finishingInput: Boolean) {
        offer?.dismiss()
        words.save()
        clipJob?.cancel()
        if (root != null) {
            keys.release()
            // The next field starts on the letters, without what was searched.
            for (f in listOf(clips, emojis)) f.query = ""
            gifs.close()
            if (searching || panel in FULL) show(Panel.LETTERS, null)
        }
        if (phase == Phase.RECORDING) cancelDictation(null)
        super.onFinishInputView(finishingInput)
    }

    // --- Microphone ---------------------------------------------------------

    private fun onMicTouch(view: View, e: MotionEvent) {
        // A correction is shown there: the button applies it, if the finger came down on it.
        if (e.actionMasked == MotionEvent.ACTION_DOWN) touched = proposal
        touched?.let {
            if (e.actionMasked == MotionEvent.ACTION_UP && it === proposal) {
                haptic(view)
                applyProposal()
            }
            return
        }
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
                        voice.mode = VoicePanel.Mode.HANDS_FREE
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
            openSettings() // A keyboard cannot ask for a permission itself.
            return
        }
        requestFocus()
        if (!recorder.start()) {
            abandonFocus()
            showError(getString(R.string.e_other))
            return
        }
        phase = Phase.RECORDING
        setCompact(false)
        if (prefs.dictationSounds) sounds.start()
        mic.isSelected = false
        voice.open(if (handsFree) VoicePanel.Mode.HANDS_FREE else VoicePanel.Mode.HOLD, languageLabel(prefs.language))
        val keys = prefs.keys
        scope.launch { runCatching { engine.warm(keys) } }
        val started = SystemClock.uptimeMillis()
        meter = scope.launch {
            while (isActive && phase == Phase.RECORDING) {
                if (SystemClock.uptimeMillis() - started > MAX_RECORDING_MS) {
                    finish()
                    break
                }
                delay(200)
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
        voice.mode = VoicePanel.Mode.WRITING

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
                    correct(apply = true) // Asked aloud: the hands are elsewhere.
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
                    val leaving = prefs.autoReturn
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
        if (prefs.autoReturn) {
            switchBack()
        }
    }

    private fun cancelDictation(message: String?) {
        job?.cancel()
        meter?.cancel()
        recorder.cancel()
        abandonFocus()
        showIdle()
        message?.let(::say)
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
        val incognito = info.imeOptions and EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING != 0
        return !isPassword(info) && !incognito && fieldTextAllowed(info.packageName.orEmpty())
    }

    private fun isPassword(info: EditorInfo?): Boolean {
        val type = info?.inputType ?: return false
        val variation = type and InputType.TYPE_MASK_VARIATION
        return when (type and InputType.TYPE_MASK_CLASS) {
            InputType.TYPE_CLASS_TEXT -> variation in PASSWORD_VARIATIONS
            InputType.TYPE_CLASS_NUMBER -> variation == InputType.TYPE_NUMBER_VARIATION_PASSWORD
            else -> false
        }
    }

    // --- Correction ------------------------------------------------------------

    /**
     * Proofreads the selection, or else the sentence at the cursor, as the
     * correction shortcut of the Windows app; "efface ça" puts it back.
     */
    private fun correct(apply: Boolean) {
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
        setCompact(false)
        proofreading = true
        showCorrectKey()
        mic.isSelected = false
        say(getString(R.string.correcting))
        job = scope.launch {
            try {
                val c = engine.correct(prefs.keys, prefs.language, prefs.dictionary, config.instructions, FieldText(before, after), selected)
                val now = currentInputEditorInfo
                val ic2 = currentInputConnection
                when {
                    c == null -> { showIdle(); say(getString(R.string.no_mistake)) }
                    now == null || ic2 == null || now.packageName != pkg || now.fieldId != fieldId -> showError(getString(R.string.text_changed))
                    !apply && holds(ic2, c) -> showProposal(Proposal(c, pkg, config.category))
                    !replace(ic2, c) -> showError(getString(R.string.text_changed))
                    else -> {
                        recordCorrection(prefs, c, pkg, config.category)
                        showIdle()
                        say(correctionText(c))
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

    /** A correction found and shown on the large button, which applies it. */
    private class Proposal(val c: com.speakingtome.core.Correction, val pkg: String, val category: String)

    private var proposal: Proposal? = null
    private var touched: Proposal? = null
    /** A correction is being looked for. */
    private var proofreading = false

    private fun showProposal(p: Proposal) {
        showIdle()
        if (root == null) return
        say(getString(R.string.correct_apply, p.c.changes.take(PROPOSED).joinToString(", ") + if (p.c.changes.size > PROPOSED) "…" else ""))
        telling?.cancel() // It waits for an answer.
        proposal = p
        showCorrectKey()
    }

    private fun applyProposal() {
        val p = proposal ?: return
        val ic = currentInputConnection
        proposal = null
        if (ic == null || currentInputEditorInfo?.packageName != p.pkg || !replace(ic, p.c)) return showError(getString(R.string.text_changed))
        recordCorrection(prefs, p.c, p.pkg, p.category)
        showIdle()
    }

    /** "Aa✓" touched again: nothing is changed, and the bar is as before. */
    private fun stopCorrection() {
        if (proofreading) job?.cancel()
        showIdle()
    }

    /** "Aa✓", or the cross that gives up; the large button shows a tick when it applies a correction. */
    private fun showCorrectKey() {
        val busy = proofreading || proposal != null
        correctKey.text = if (busy) "✕" else "Aa✓"
        correctKey.contentDescription = getString(if (busy) R.string.correct_stop else R.string.key_correct)
        root?.findViewById<android.widget.ImageView>(R.id.mic_icon)?.setImageResource(if (proposal != null) R.drawable.ic_apply else R.drawable.ic_mic)
        mic.contentDescription = if (proposal != null) status.text else getString(R.string.hint_idle)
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
            say(getString(R.string.nothing_to_transform))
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
            offerArea.removeView(shown)
            if (offer === shown) offer = null
            if (add) {
                addWords(prefs, words)
                if (phase == Phase.IDLE) say(getString(R.string.words_added, words.joinToString(", ")))
            }
        }
        offer = shown
        val m = (8 * resources.displayMetrics.density).toInt()
        offerArea.addView(shown, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.WRAP_CONTENT, Gravity.TOP).apply { setMargins(m, m / 2, m, 0) })
    }

    /** True while the text that was corrected is still there, around the cursor or selected. */
    private fun holds(ic: android.view.inputmethod.InputConnection, c: com.speakingtome.core.Correction): Boolean {
        if (c.selection) return ic.getSelectedText(0)?.toString() == c.old
        val left = c.left.toInt()
        return ic.getTextBeforeCursor(left, 0)?.toString() == c.old.substring(0, left) &&
            ic.getTextAfterCursor(c.right.toInt(), 0)?.toString() == c.old.substring(left)
    }

    /** Puts the corrected text in place of the old one, if the field still holds it. */
    private fun replace(ic: android.view.inputmethod.InputConnection, c: com.speakingtome.core.Correction): Boolean {
        ic.beginBatchEdit()
        try {
            if (!holds(ic, c)) return false
            if (!c.selection) ic.deleteSurroundingText(c.left.toInt(), c.right.toInt())
            ic.commitText(c.new, 1)
            lastCommitted = c.new
            lastReplaced = c.old
            return true
        } finally {
            ic.endBatchEdit()
        }
    }

    // --- Keys ---------------------------------------------------------------

    private var messageShown = false

    private fun type(text: String) {
        currentInputConnection?.commitText(text, 1)
        // A message left by the last dictation: read by now.
        if (messageShown && phase == Phase.IDLE) showIdle()
    }

    override fun onText(text: String) {
        finder?.let {
            it.query += text
            keys.shift = Shift.OFF
            return
        }
        val space = autoSpace
        autoSpace = false
        if (text in ENDS && endWord(text, space)) {
            // Written with the word it ends.
        } else {
            fixed = null
            type(text)
        }
        lastSpaceAt = 0L
        if (panel == Panel.SYMBOLS || panel == Panel.MORE_SYMBOLS) symbolTyped = !text.last().isDigit()
        updateShift()
        typing()
    }

    override fun onKey(code: KeyCode) {
        finder?.let {
            if (code == KeyCode.SPACE) {
                it.query += " "
                return
            }
            // The results in full, in place of the keys.
            if (code == KeyCode.ENTER) return show(ownPanel(it), null)
        }
        when (code) {
            KeyCode.SPACE -> space()
            KeyCode.ENTER -> pressEnter()
            KeyCode.SHIFT -> {
                val now = SystemClock.uptimeMillis()
                keys.shift = when {
                    keys.shift == Shift.LOCKED -> Shift.OFF
                    now - lastShiftAt < DOUBLE_TAP_MS -> Shift.LOCKED
                    keys.shift == Shift.ON -> Shift.OFF
                    else -> Shift.ON
                }
                lastShiftAt = now
            }
            KeyCode.SYMBOLS -> show(Panel.SYMBOLS)
            KeyCode.MORE_SYMBOLS -> show(Panel.MORE_SYMBOLS)
            KeyCode.LETTERS -> show(Panel.LETTERS)
            KeyCode.EMOJI -> {
                emojis.open()
                show(Panel.EMOJI)
            }
            else -> {}
        }
    }

    override fun onShiftReleased() {
        keys.shift = Shift.OFF
        updateShift()
    }

    private fun space() {
        val now = SystemClock.uptimeMillis()
        val ic = currentInputConnection
        if (autoSpace) {
            // The chosen word already brought its space.
            autoSpace = false
            return
        }
        if (endWord(" ", false)) {
            lastSpaceAt = now
            updateShift()
            typing()
            return
        }
        fixed = null
        val period = kind == FieldKind.TEXT && now - lastSpaceAt < DOUBLE_SPACE_MS &&
            Typing.periodForSpaces(ic?.getTextBeforeCursor(2, 0)?.toString().orEmpty())
        if (period) {
            ic?.beginBatchEdit()
            ic?.deleteSurroundingText(1, 0)
            type(". ")
            ic?.endBatchEdit()
            lastSpaceAt = 0L
        } else {
            type(" ")
            lastSpaceAt = now
        }
        if (symbolTyped) {
            symbolTyped = false
            show(Panel.LETTERS)
        }
        updateShift()
        typing()
    }

    /** Held down, it deletes letter by letter, then word by word. */
    override fun onBackspace(count: Int) {
        finder?.let {
            val q = it.query
            it.query = if (count >= KeysView.WORDS_AFTER) "" else q.dropLast(if (q.length > 1 && q.last().isLowSurrogate()) 2 else 1)
            return
        }
        lastSpaceAt = 0L
        autoSpace = false
        val ic = currentInputConnection ?: return
        val fix = fixed
        fixed = null
        if (count == 0 && fix != null) {
            val written = fix.written + fix.after
            if (ic.getTextBeforeCursor(written.length, 0)?.toString() == written) {
                ic.beginBatchEdit()
                ic.deleteSurroundingText(written.length, 0)
                ic.commitText(fix.typed + fix.after, 1)
                ic.endBatchEdit()
                // The user insists: never fixed again.
                if (learning) words.undone(fix.before, fix.typed, fix.written)
                return
            }
        }
        val word = if (count >= KeysView.WORDS_AFTER && ic.getSelectedText(0).isNullOrEmpty()) {
            Typing.wordLength(ic.getTextBeforeCursor(60, 0)?.toString().orEmpty())
        } else {
            0
        }
        if (word > 0) ic.deleteSurroundingText(word, 0) else sendDownUpKeyEvents(KeyEvent.KEYCODE_DEL)
    }

    /** Where the cursor is, as the field last said. */
    private var cursor = -1
    /** What is before the cursor since a slide from backspace began, and how much of it is chosen. */
    private var eraseText: String? = null
    private var eraseLength = 0
    private var eraseFrom = -1

    /** The slide from backspace: the words are selected, so that one sees what goes. */
    override fun onErase(words: Int) {
        val ic = currentInputConnection ?: return
        val text = eraseText ?: run {
            fixed = null
            autoSpace = false
            lastSpaceAt = 0L
            eraseFrom = cursor
            // Something is selected already: it is that which goes.
            val before = finder?.query ?: if (ic.getSelectedText(0).isNullOrEmpty()) ic.getTextBeforeCursor(1000, 0)?.toString().orEmpty() else ""
            before.also { eraseText = it }
        }
        eraseLength = if (text.isEmpty()) words else Typing.wordsLength(text, words)
        if (finder == null && text.isNotEmpty() && eraseFrom >= eraseLength) ic.setSelection(eraseFrom - eraseLength, eraseFrom)
    }

    override fun onErased() {
        val text = eraseText ?: return
        eraseText = null
        val n = eraseLength
        eraseLength = 0
        finder?.let {
            it.query = text.dropLast(n)
            return
        }
        val ic = currentInputConnection ?: return
        when {
            n == 0 -> {}
            // Not told where the cursor is: nothing could be selected.
            text.isNotEmpty() && eraseFrom < n -> ic.deleteSurroundingText(n, 0)
            else -> ic.commitText("", 1)
        }
        updateShift()
        typing()
    }

    /** One character left or right; never past the ends, where the arrow would leave the field. */
    override fun onCursor(step: Int) {
        if (searching) return
        val ic = currentInputConnection ?: return
        val more = if (step < 0) ic.getTextBeforeCursor(1, 0) else ic.getTextAfterCursor(1, 0)
        if (!more.isNullOrEmpty()) sendDownUpKeyEvents(if (step < 0) KeyEvent.KEYCODE_DPAD_LEFT else KeyEvent.KEYCODE_DPAD_RIGHT)
    }

    override fun onSpaceHeld() = imm().showInputMethodPicker()

    /** The keys of one panel, in the arrangement chosen; the clipboard stays above them while it is searched. */
    private fun show(p: Panel, search: Finder? = finder.takeIf { p !in FULL }) {
        // Exactly the height of the keys replaced; they keep their last one while hidden.
        val full = keys.height
        panel = p
        finder = search
        listenBack(search != null)
        val dp = resources.displayMetrics.density
        // These take the place of the bar too: more is seen.
        val tall = search != null || p == Panel.CLIPS || p == Panel.GIFS
        bar.visibility = if (tall) View.GONE else View.VISIBLE
        for ((view, own) in listOf(clips to Panel.CLIPS, gifs to Panel.GIFS, emojis to Panel.EMOJI)) {
            val f = view as Finder
            val found = f === search
            if (f.searching != found) f.searching = found
            view.visibility = if (found || p == own) View.VISIBLE else View.GONE
            if (view.visibility == View.GONE) continue
            val above = if (landscape()) 92 else f.above
            val least = if (landscape()) 0 else if (view === clips) CLIPS_DP else if (view === gifs) GifPanel.FULL_DP else 0
            view.layoutParams = view.layoutParams.apply { height = if (found) (above * dp).toInt() else maxOf(full + if (tall) (BAR_DP * dp).toInt() else 0, (least * dp).toInt()) }
        }
        if (p != Panel.GIFS && search !== gifs) gifs.close()
        if (p in FULL) {
            keys.visibility = View.GONE
        } else {
            keys.layout = when (p) {
                Panel.SYMBOLS -> Layouts.symbols(kind)
                Panel.MORE_SYMBOLS -> Layouts.moreSymbols(kind)
                Panel.NUMBERS -> Layouts.numbers(kind == FieldKind.PHONE)
                else -> Layouts.letters(arrangement(), numberRow(), kind)
            }
            // The name of the arrangement is on the space bar when there are several.
            val kept = prefs.keyLayouts
            val several = p == Panel.LETTERS && kept.size > 1
            keys.spaceLabel = if (several) arrangement().uppercase() else getString(R.string.key_space)
            keys.neighbours = if (several) Layouts.neighbour(kept, arrangement(), -1).uppercase() to Layouts.neighbour(kept, arrangement(), 1).uppercase() else null
            keys.visibility = View.VISIBLE
            updateShift()
        }
    }

    private fun ownPanel(f: Finder) = if (f === clips) Panel.CLIPS else if (f === gifs) Panel.GIFS else Panel.EMOJI

    /** Back, or the arrow that puts a keyboard away: during a search, only the keys go, and what was found stays. */
    override fun onKeyDown(code: Int, event: KeyEvent): Boolean {
        val f = finder
        backTaken = code == KeyEvent.KEYCODE_BACK && f != null && isInputViewShown
        if (!backTaken) return super.onKeyDown(code, event)
        show(ownPanel(f!!), null)
        return true
    }

    private var backTaken = false
    /** What `onKeyDown` does, for the Androids that no longer send that key to a keyboard. */
    private var onBack: Any? = null

    private fun listenBack(on: Boolean) {
        if (android.os.Build.VERSION.SDK_INT < 33 || on == (onBack != null)) return
        val dispatcher = window.window?.onBackInvokedDispatcher ?: return
        if (on) {
            val back = android.window.OnBackInvokedCallback { finder?.let { show(ownPanel(it), null) } }
            dispatcher.registerOnBackInvokedCallback(android.window.OnBackInvokedDispatcher.PRIORITY_OVERLAY, back)
            onBack = back
        } else {
            dispatcher.unregisterOnBackInvokedCallback(onBack as android.window.OnBackInvokedCallback)
            onBack = null
        }
    }

    override fun onKeyUp(code: Int, event: KeyEvent): Boolean {
        if (code != KeyEvent.KEYCODE_BACK || !backTaken) return super.onKeyUp(code, event)
        backTaken = false
        return true
    }

    /** The search of a panel, above the keys, or the panel again in their place. */
    private fun find(f: Finder, own: Panel, on: Boolean) {
        keys.shift = Shift.OFF
        if (on) show(Panel.LETTERS, f) else show(own, null)
    }

    // --- One hand ------------------------------------------------------------------

    override fun onEnterHeld() {
        if (landscape()) return
        prefs.oneHand = if (prefs.oneHand == "off") prefs.handSide else "off" // `onPrefs` does the rest.
    }

    /** The keys on one side, for one thumb, with what changes that on the other. */
    private fun fitHand() {
        val side = prefs.oneHand.takeIf { it != "off" && !landscape() }
        val dp = resources.displayMetrics.density
        val free = if (side == null) 0 else (resources.displayMetrics.widthPixels * 0.19f).toInt()
        column.layoutParams = (column.layoutParams as FrameLayout.LayoutParams).apply {
            leftMargin = if (side == "right") free else 0
            rightMargin = if (side == "left") free else 0
        }
        hand.visibility = if (side == null) View.GONE else View.VISIBLE
        hand.removeAllViews()
        if (side == null) return
        hand.layoutParams = (hand.layoutParams as FrameLayout.LayoutParams).apply {
            width = free
            gravity = if (side == "right") Gravity.LEFT else Gravity.RIGHT
        }
        val other = if (side == "right") "left" else "right"
        fun button(image: Int, name: Int, what: () -> Unit) = hand.addView(
            android.widget.ImageView(hand.context).apply {
                setImageResource(image)
                setColorFilter(hand.context.getColor(R.color.key_text))
                scaleType = android.widget.ImageView.ScaleType.CENTER
                contentDescription = getString(name)
                setBackgroundResource(R.drawable.bar_button)
                setOnClickListener { haptic(it); what() }
            },
            LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, (54 * dp).toInt()).apply { val m = (5 * dp).toInt(); setMargins(m, m, m, m) },
        )
        button(if (other == "left") R.drawable.ic_side_left else R.drawable.ic_side_right, if (other == "left") R.string.hand_to_left else R.string.hand_to_right) {
            prefs.handSide = other
            prefs.oneHand = other
        }
        button(R.drawable.ic_expand, R.string.hand_off) { prefs.oneHand = "off" }
    }

    // --- GIFs ------------------------------------------------------------------------

    private fun gifsAllowed() = Gifs.on && !isPassword(currentInputEditorInfo)

    private fun openGifs() {
        if (phase != Phase.IDLE) return
        val ic = currentInputConnection
        val text = if (prefs.gifsFromText && mayRead(currentInputEditorInfo)) ic?.getSelectedText(0)?.toString().orEmpty().ifBlank { ic?.getTextBeforeCursor(300, 0)?.toString().orEmpty() } else ""
        gifs.open(Gifs.about(text))
        show(Panel.GIFS)
        gifs.note(if (Shared.accepts(currentInputEditorInfo, "image/gif")) null else getString(R.string.gif_link))
    }

    /** Sends a GIF, or writes its link where the field takes no image. */
    private fun insertGif(g: Gifs.Gif) {
        val info = currentInputEditorInfo ?: return
        if (!Shared.accepts(info, "image/gif")) {
            type(g.gif + " ")
            return show(Panel.LETTERS, null)
        }
        clipJob?.cancel()
        clipJob = scope.launch {
            gifs.note(getString(R.string.gif_sending))
            try {
                val data = kotlinx.coroutines.withContext(Dispatchers.IO) { Gifs.download(g.gif) }
                if (insertImage(info, data, "image/gif", g.title.ifEmpty { "GIF" })) show(Panel.LETTERS, null) else gifs.note(getString(R.string.image_refused))
            } catch (e: Gifs.Failed) {
                gifs.note(Gifs.error(this@VoiceKeyboardService, e.code))
            }
        }
    }

    /** `false`: another field has the cursor by now, or the app refused. */
    private fun insertImage(asked: EditorInfo, data: ByteArray, mime: String, name: String): Boolean {
        val info = currentInputEditorInfo ?: return false
        val ic = currentInputConnection ?: return false
        if (info.packageName != asked.packageName || info.fieldId != asked.fieldId) return false
        return Shared.insert(ic, info, Shared.put(this, data, mime.substringAfter('/')), mime, name)
    }

    // --- The clipboard of WinPaste ------------------------------------------------

    /** Never beside a password: what was copied may be one. */
    private fun clipsAllowed() = prefs.clipsOn && !isPassword(currentInputEditorInfo)

    private fun openClips() {
        if (phase != Phase.IDLE) return
        setCompact(false)
        clips.open()
        show(Panel.CLIPS)
        clipJob?.cancel()
        clipJob = scope.launch {
            // What the phone already has, at once; then what changed.
            Clips.load(this@VoiceKeyboardService)?.let(clips::show)
            if (System.currentTimeMillis() - prefs.clipsLast < CLIPS_FRESH_MS) return@launch
            clips.note(getString(R.string.clips_refreshing))
            try {
                clips.show(Clips.refresh(this@VoiceKeyboardService))
                clips.note(null)
            } catch (e: Sync.NeedsConsent) {
                clips.note(getString(R.string.clips_consent))
            } catch (e: Sync.Failed) {
                Clips.load(this@VoiceKeyboardService)?.let(clips::show)
                clips.note(clipsError(this@VoiceKeyboardService, e.code))
            }
        }
    }

    private val thumbs = object : android.util.LruCache<String, android.graphics.Bitmap>(16_000_000) {
        override fun sizeOf(key: String, value: android.graphics.Bitmap) = value.byteCount
    }

    /** An image of the history, decoded no larger than it is shown. */
    private fun showImage(c: ClipLine, asked: Boolean, show: (android.graphics.Bitmap?) -> Unit) {
        val name = c.image ?: return
        if (!asked) thumbs.get(name)?.let { return show(it) }
        scope.launch {
            val b = try {
                kotlinx.coroutines.withContext(Dispatchers.Default) {
                    Clips.image(this@VoiceKeyboardService, name, asked)?.let { decode(it, if (asked) resources.displayMetrics.widthPixels else resources.displayMetrics.widthPixels / 3) }
                }
            } catch (e: Sync.Failed) {
                Log.i(TAG, "image not read: ${e.code}")
                null
            } catch (e: Sync.NeedsConsent) {
                null
            }
            if (b != null && !asked) thumbs.put(name, b)
            show(b)
        }
    }

    private fun decode(png: ByteArray, width: Int): android.graphics.Bitmap? {
        val o = android.graphics.BitmapFactory.Options().apply { inJustDecodeBounds = true }
        android.graphics.BitmapFactory.decodeByteArray(png, 0, png.size, o)
        o.inJustDecodeBounds = false
        o.inSampleSize = 1
        // A long capture of a page is narrow: its height counts too.
        while (o.outWidth / (o.inSampleSize * 2) >= width || o.outWidth.toLong() * o.outHeight / (o.inSampleSize * o.inSampleSize) > 12_000_000) o.inSampleSize *= 2
        return android.graphics.BitmapFactory.decodeByteArray(png, 0, png.size, o)
    }

    /** Fetches an image, then does something with it; says why when it cannot. */
    private fun withImage(c: ClipLine, what: (ByteArray) -> Unit) {
        val name = c.image ?: return
        clipJob?.cancel()
        clipJob = scope.launch {
            clips.note(getString(R.string.clips_loading))
            try {
                val png = Clips.image(this@VoiceKeyboardService, name, asked = true) ?: return@launch
                clips.note(null)
                what(png)
            } catch (e: Sync.Failed) {
                clips.note(clipsError(this@VoiceKeyboardService, e.code))
            } catch (e: Sync.NeedsConsent) {
                clips.note(getString(R.string.clips_consent))
            }
        }
    }

    private fun shareImage(png: ByteArray) {
        val uri = Shared.put(this, png, "png")
        val send = Intent(Intent.ACTION_SEND).setType("image/png").putExtra(Intent.EXTRA_STREAM, uri).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        send.clipData = ClipData.newRawUri(null, uri)
        startActivity(Intent.createChooser(send, null).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    private fun toTopOfClips(c: ClipLine) = changeClip(c.id, ClipAction.Copy) {
        clips.toTop()
        clips.note(getString(R.string.clips_copied))
        clips.postDelayed({ clips.endNote(getString(R.string.clips_copied)) }, 3_000)
    }

    private fun doToClip(what: ClipPanel.Do, c: ClipLine) {
        when (what) {
            ClipPanel.Do.PIN -> changeClip(c.id, ClipAction.Pin(!c.pinned))
            ClipPanel.Do.DELETE -> changeClip(c.id, ClipAction.Delete) {
                clips.note(getString(R.string.clips_deleted)) { clips.note(null); changeClip(c.id, ClipAction.Restore) }
            }
            ClipPanel.Do.EDIT -> startActivity(
                Intent(this, ClipEditActivity::class.java).putExtra(ClipEditActivity.ID, c.id).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_MULTIPLE_TASK),
            )
            ClipPanel.Do.COPY, ClipPanel.Do.SHARE -> if (c.image != null) withImage(c) { png ->
                if (what == ClipPanel.Do.SHARE) return@withImage shareImage(png)
                getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newUri(contentResolver, "WinPaste", Shared.put(this, png, "png")))
                toTopOfClips(c)
            } else scope.launch {
                val text = Clips.load(this@VoiceKeyboardService)?.text(c.id) ?: return@launch
                if (text.length > CLIP_MAX) {
                    Toast.makeText(this@VoiceKeyboardService, R.string.clips_too_long, Toast.LENGTH_SHORT).show()
                } else if (what == ClipPanel.Do.COPY) {
                    val clipboard = getSystemService(ClipboardManager::class.java)
                    clipboard.setPrimaryClip(ClipData.newPlainText("WinPaste", text))
                    // Counted here, whether or not the copies of the phone are kept.
                    prefs.clipsCopied = clipboard.primaryClipDescription?.timestamp ?: 0
                    toTopOfClips(c)
                } else {
                    val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
                    startActivity(Intent.createChooser(send, null).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                }
            }
        }
    }

    /** At once on the phone, then on the computers. */
    private fun changeClip(id: String, action: ClipAction, then: () -> Unit = {}) {
        scope.launch {
            try {
                clips.note(null)
                clips.show(Clips.act(this@VoiceKeyboardService, id, action))
                then()
                Clips.sendQuietly(this@VoiceKeyboardService, asked = true)
            } catch (e: com.speakingtome.core.DictationException.Failed) {
                clips.note(clipsError(this@VoiceKeyboardService, e.code))
            } catch (e: java.io.IOException) {
                clips.note(clipsError(this@VoiceKeyboardService, "E:" + e.javaClass.simpleName))
            }
        }
    }

    /** Writes a text or an image of the history in the field. */
    private fun insertClip(c: ClipLine) {
        if (c.image == null) {
            scope.launch { Clips.load(this@VoiceKeyboardService)?.text(c.id)?.let(::insertText) }
            return
        }
        val info = currentInputEditorInfo ?: return
        if (!Shared.accepts(info, "image/png")) {
            clips.toBlocks()
            return clips.note(getString(R.string.image_share)) { withImage(c, ::shareImage) }
        }
        withImage(c) { png ->
            if (insertImage(info, png, "image/png", "WinPaste")) {
                clips.query = ""
                show(Panel.LETTERS, null)
            } else {
                clips.note(getString(R.string.image_refused))
            }
        }
    }

    /** In several pieces when it is long. */
    private fun insertText(text: String) {
        val ic = currentInputConnection ?: return
        if (!clipsAllowed()) return
        if (text.length > CLIP_MAX) {
            Toast.makeText(this, R.string.clips_too_long, Toast.LENGTH_SHORT).show()
            return
        }
        ic.beginBatchEdit()
        var from = 0
        while (from < text.length) {
            var to = minOf(from + 20_000, text.length)
            if (to < text.length && text[to - 1].isHighSurrogate()) to--
            ic.commitText(text.substring(from, to), 1)
            from = to
        }
        ic.endBatchEdit()
        fixed = null
        autoSpace = false
        clips.query = ""
        show(Panel.LETTERS, null)
    }

    private fun landscape() = resources.configuration.orientation == Configuration.ORIENTATION_LANDSCAPE

    /** Not in landscape, where it would hide the field: the digits are then long presses. */
    private fun numberRow() = prefs.numberRow && !landscape()

    private fun arrangement(): String = prefs.keyLayout

    /** A swipe on the space bar: the keys change at once, and so do the letters considered neighbours. */
    override fun onArrangement(step: Int) {
        prefs.keyLayout = Layouts.neighbour(prefs.keyLayouts, arrangement(), step)
        show(Panel.LETTERS)
        if (proposing) words.prepare(arrangement())
    }

    private fun kindOf(info: EditorInfo): FieldKind {
        val variation = info.inputType and InputType.TYPE_MASK_VARIATION
        return when (info.inputType and InputType.TYPE_MASK_CLASS) {
            InputType.TYPE_CLASS_NUMBER, InputType.TYPE_CLASS_DATETIME -> FieldKind.NUMBER
            InputType.TYPE_CLASS_PHONE -> FieldKind.PHONE
            InputType.TYPE_CLASS_TEXT -> when (variation) {
                InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS, InputType.TYPE_TEXT_VARIATION_WEB_EMAIL_ADDRESS -> FieldKind.EMAIL
                InputType.TYPE_TEXT_VARIATION_URI -> FieldKind.URL
                else -> FieldKind.TEXT
            }
            else -> FieldKind.TEXT
        }
    }

    /** A capital where the field wants one: at the start of a sentence, most often. */
    private fun updateShift() {
        if (searching) return
        if (root == null || panel != Panel.LETTERS || keys.shift == Shift.LOCKED || keys.shiftIsHeld()) return
        val type = currentInputEditorInfo?.inputType ?: 0
        val caps = type != InputType.TYPE_NULL && (currentInputConnection?.getCursorCapsMode(type) ?: 0) != 0
        keys.shift = if (caps) Shift.ON else Shift.OFF
    }

    override fun onUpdateSelection(oldStart: Int, oldEnd: Int, newStart: Int, newEnd: Int, composingStart: Int, composingEnd: Int) {
        super.onUpdateSelection(oldStart, oldEnd, newStart, newEnd, composingStart, composingEnd)
        cursor = newEnd
        if (eraseText != null) return // Words being chosen by a slide: the bar stays as it is.
        if (oldStart != newStart || oldEnd != newEnd) {
            if (proposal != null) showIdle() // It was for the text as it stood.
            updateShift()
            if (compact) propose()
        }
    }

    // --- Words proposed ---------------------------------------------------------

    /** What this field allows: nothing in passwords, addresses and codes. */
    private fun setUpWords(info: EditorInfo) {
        val type = info.inputType
        val spoken = prefs.phoneLanguage
        val known = spoken in Words.LANGUAGES || arrangement() == "azerty" || prefs.language in Words.LANGUAGES
        val variation = type and InputType.TYPE_MASK_VARIATION
        val text = type and InputType.TYPE_MASK_CLASS == InputType.TYPE_CLASS_TEXT
        proposing = prefs.suggestions && known && text && kind == FieldKind.TEXT && variation !in PASSWORD_VARIATIONS &&
            type and InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS == 0
        // As Android's own keyboard: a search or a name on one line is not corrected unless it asks for it.
        val asks = type and InputType.TYPE_TEXT_FLAG_AUTO_CORRECT != 0
        val lines = type and InputType.TYPE_TEXT_FLAG_MULTI_LINE != 0
        correcting = proposing && prefs.autoCorrect && (asks || (lines && variation != InputType.TYPE_TEXT_VARIATION_WEB_EDIT_TEXT))
        learning = proposing && mayRead(info)
        fixed = null
        autoSpace = false
        if (proposing) words.prepare(arrangement())
    }

    /** A key was just typed: the words take the place of the large microphone. */
    private fun typing() {
        if (!proposing || phase != Phase.IDLE || panel in FULL) return
        if (!compact) {
            fitWords(emptyList(), false)
            setCompact(true)
        }
        propose()
    }

    /** The text before the cursor, unless something is selected or a word goes on after it. */
    private fun beforeWord(): String? {
        val ic = currentInputConnection ?: return null
        if (!ic.getSelectedText(0).isNullOrEmpty()) return null
        if (ic.getTextAfterCursor(1, 0)?.firstOrNull()?.isLetter() == true) return null
        return ic.getTextBeforeCursor(150, 0)?.toString()
    }

    private fun propose() {
        val before = beforeWord()
        widen?.cancel()
        if (before == null) return setCompact(false)
        words.ask(before) { r ->
            if (!compact) return@ask
            // The best in the middle; when the next space fixes a typo, what was typed stays on its left.
            val fixing = correcting && r.correction != null
            val best = if (fixing) listOf(r.correction!!, r.typed) + r.words.filter { it != r.correction && it != r.typed } else r.words
            fitWords(best, fixing)
            // The microphone and its neighbours come back after a moment: sooner between two words.
            widen?.cancel()
            widen = scope.launch {
                delay(if (r.typed.isEmpty()) WIDEN_MS else WIDEN_LATER_MS)
                setCompact(false)
            }
        }
    }

    /**
     * Writes the words, best first, as large as the place allows: up to five
     * when they are short, else three, in smaller letters and closer together
     * when they are long. Each takes the place it needs.
     */
    private fun fitWords(best: List<String>, bold: Boolean) {
        val dm = resources.displayMetrics
        val room = bar.width - bar.paddingLeft - bar.paddingRight - (SMALL_MIC + 2 * SMALL_GAP + SMALL_CORRECT + 4) * dm.density
        val font = resources.getFont(R.font.jakarta)
        val heavy = android.graphics.Typeface.create(font, 700, false)
        val plain = android.graphics.Typeface.create(font, 400, false)
        val paint = android.graphics.Paint()
        fun needs(words: List<String>, sp: Int): List<Float> = words.mapIndexed { i, w ->
            paint.typeface = if (i == 0 && bold) heavy else plain
            paint.textSize = android.util.TypedValue.applyDimension(android.util.TypedValue.COMPLEX_UNIT_SP, sp.toFloat(), dm)
            maxOf(paint.measureText(w) + (if (sp >= 15) 14 else 7) * dm.density, 34 * dm.density)
        }
        val sizes = (17 downTo 15).map { 5 to it } + (17 downTo 13).map { 3 to it }
        val (count, sp) = sizes.firstOrNull { (n, sp) -> (n == 3 || best.size > 3) && needs(best.take(n), sp).sum() <= room } ?: (3 to 13)
        val words = best.take(count)
        val needs = needs(words, sp)
        val more = maxOf(0f, room - needs.sum()) / maxOf(1, words.size)
        slots.forEachIndexed { place, slot ->
            val i = PLACES[place]
            val word = words.getOrNull(i)
            slot.visibility = if (word == null) View.GONE else View.VISIBLE
            slot.text = word.orEmpty()
            if (word != null) {
                slot.setTextSize(android.util.TypedValue.COMPLEX_UNIT_SP, sp.toFloat())
                slot.typeface = if (i == 0 && bold) heavy else plain
                slot.layoutParams = (slot.layoutParams as LinearLayout.LayoutParams).apply { weight = needs[i] + more }
            }
            // The line after it, if another word follows.
            strip.getChildAt(2 * place + 1)?.visibility =
                if (word != null && (place + 1..slots.lastIndex).any { PLACES[it] < words.size }) View.VISIBLE else View.GONE
        }
    }

    /**
     * What is left of the microphone, those the settings leave. They give their
     * place to a message: the microphone grows to the left and stays where it is.
     */
    private fun showWide(on: Boolean) {
        wide.forEach {
            val chosen = when (it.id) {
                R.id.key_switch -> prefs.showKeyboardSwitch
                R.id.lang -> prefs.showDictationLanguage
                R.id.clips -> clipsAllowed()
                else -> prefs.showGifs && gifsAllowed()
            }
            it.visibility = if (on && !messageShown && chosen) View.VISIBLE else View.GONE
        }
        // Too narrow for its name (one hand, small screen): the icon alone.
        val part = if (prefs.oneHand != "off" && !landscape()) 0.81f else 1f
        val left = resources.configuration.screenWidthDp * part - 76 - 48 * wide.count { it.visibility == View.VISIBLE }
        val named = on && (messageShown || left >= 100)
        status.visibility = if (named) View.VISIBLE else View.GONE
        root?.findViewById<View>(R.id.mic_icon)?.let {
            it.layoutParams = (it.layoutParams as LinearLayout.LayoutParams).apply {
                marginEnd = if (named) (6 * resources.displayMetrics.density).toInt() else 0
            }
        }
    }

    /** Written on the microphone for a moment, or until a correction ends. */
    private fun say(message: String) {
        if (proposal != null) {
            proposal = null
            showCorrectKey()
        }
        messageShown = true
        status.text = message
        showWide(!compact)
        telling?.cancel()
        telling = scope.launch {
            delay(MESSAGE_MS)
            if (messageShown && phase == Phase.IDLE) showIdle()
        }
    }

    /** Three words and a small microphone, or the large microphone with its neighbours. */
    private fun setCompact(on: Boolean) {
        if (!on) widen?.cancel()
        if (compact == on) return
        compact = on
        strip.visibility = if (on) View.VISIBLE else View.GONE
        showWide(!on)
        fun dp(n: Int) = (n * resources.displayMetrics.density).toInt()
        mic.layoutParams = (mic.layoutParams as LinearLayout.LayoutParams).apply {
            width = if (on) dp(SMALL_MIC) else 0
            weight = if (on) 0f else 1f
            height = dp(if (on) 36 else 40)
            marginStart = dp(if (on) SMALL_GAP else 6)
            marginEnd = marginStart
        }
        correctKey.layoutParams = correctKey.layoutParams.apply {
            width = dp(if (on) SMALL_CORRECT else 52)
            height = dp(if (on) 36 else 38)
        }
        correctKey.setTextSize(android.util.TypedValue.COMPLEX_UNIT_SP, if (on) 12f else 13f)
    }

    /** A word touched in the bar replaces the one being typed. */
    private fun pick(word: String) {
        val before = beforeWord()
        val typed = before?.let { words.now(it) }?.typed
        if (word.isEmpty() || typed == null) return
        val ic = currentInputConnection ?: return
        fixed = null
        if (learning) words.chosen(before.dropLast(typed.length), typed, word)
        ic.beginBatchEdit()
        if (typed.isNotEmpty()) ic.deleteSurroundingText(typed.length, 0)
        ic.commitText("$word ", 1)
        ic.endBatchEdit()
        autoSpace = true
        lastSpaceAt = 0L
        updateShift()
        typing()
    }

    /**
     * A space or a punctuation mark ends the word: fixes it if it is surely a
     * typo, and writes the mark. `false`: nothing was written.
     */
    private fun endWord(mark: String, afterChosen: Boolean): Boolean {
        val ic = currentInputConnection ?: return false
        // "Bonjour ," → "Bonjour,"; French keeps the space before ? ! : ;
        if (afterChosen && (mark in ".,)…" || arrangement() != "azerty")) {
            if (ic.getTextBeforeCursor(1, 0)?.toString() != " ") return false
            ic.beginBatchEdit()
            ic.deleteSurroundingText(1, 0)
            ic.commitText(mark, 1)
            ic.endBatchEdit()
            return true
        }
        if (!proposing) return false
        val before = beforeWord() ?: return false
        val r = words.now(before) ?: return false
        if (r.typed.isEmpty()) return false
        val right = r.correction.takeIf { correcting }
        if (right == null) {
            if (learning) words.typed(before.dropLast(r.typed.length), r.typed)
            return false
        }
        ic.beginBatchEdit()
        ic.deleteSurroundingText(r.typed.length, 0)
        ic.commitText(right + mark, 1)
        ic.endBatchEdit()
        fixed = Fix(r.typed, right, mark, before.dropLast(r.typed.length))
        if (learning) words.typed(before.dropLast(r.typed.length), right)
        return true
    }

    private var repeat: Job? = null

    /** The backspace of the emoji panel. */
    private fun onBackspaceTouch(view: View, e: MotionEvent) {
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                view.isPressed = true
                haptic(view)
                onBackspace(0)
                repeat = scope.launch {
                    delay(400)
                    var n = 0
                    while (isActive) {
                        onBackspace(++n)
                        delay(if (n >= KeysView.WORDS_AFTER) 160 else 50)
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
        setCompact(false)
        voice.close()
        proposal = null
        proofreading = false
        showCorrectKey()
        mic.isSelected = false
        status.text = getString(if (hasMicPermission()) R.string.dictate else R.string.need_mic)
        messageShown = false
        showWide(true)
    }

    private fun showError(message: String) {
        showIdle()
        if (root == null) return
        mic.isSelected = true
        say(message)
    }

    // --- System ---------------------------------------------------------------

    private fun imm() = getSystemService(InputMethodManager::class.java)

    private fun hasMicPermission() = checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED

    private fun openSettings() {
        startActivity(Intent(this, SettingsActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    private fun haptic(v: View, kind: Int = HapticFeedbackConstants.KEYBOARD_TAP) {
        if (prefs.keyVibration) v.performHapticFeedback(kind)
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
        /** Changes written on the button that applies a correction. */
        const val PROPOSED = 4
        /** Beside the words, in dp. */
        const val SMALL_MIC = 44
        const val SMALL_GAP = 4
        const val SMALL_CORRECT = 42
        /** Which word goes in each place of the bar: the best in the middle. */
        val PLACES = intArrayOf(3, 1, 0, 2, 4)
        private const val TAG = "SpeakingToMe"
        /** Held this long, the microphone is push-to-talk; shorter, a tap. */
        private const val HOLD_MS = 300L
        /** The marks that end a word. */
        private const val ENDS = ".,!?;:)…"
        private const val WIDEN_MS = 2_500L
        /** Two rows of copies and the top of a third, with a line of message. */
        private const val WIDEN_LATER_MS = 3500L
        private const val CLIPS_DP = 340
        private const val MESSAGE_MS = 6_000L
        /** The height of the bar, as in keyboard.xml. */
        private const val BAR_DP = 50
        /** Read less than this ago, the clipboard is not asked for again. */
        private const val CLIPS_FRESH_MS = 15_000L
        /** The panels that take the place of the keys. */
        private val FULL = setOf(Panel.EMOJI, Panel.CLIPS, Panel.GIFS)
        private val LOOK_KEYS = setOf("key_theme", "key_dark", "one_hand")
        /** Android refuses more in one go; nobody wants that much in a message either. */
        private const val CLIP_MAX = 200_000
        private const val DOUBLE_TAP_MS = 300L
        private const val DOUBLE_SPACE_MS = 1_000L
        private const val MAX_RECORDING_MS = 120_000L
        private val PASSWORD_VARIATIONS = setOf(
            InputType.TYPE_TEXT_VARIATION_PASSWORD,
            InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD,
            InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD,
        )
    }
}
