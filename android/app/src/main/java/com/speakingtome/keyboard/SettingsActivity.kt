package com.speakingtome.keyboard

import com.speakingtome.core.categoryOfPackage
import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.ColorStateList
import android.graphics.Typeface
import android.net.Uri
import android.os.Bundle
import android.provider.Settings
import android.text.format.DateFormat
import android.view.Gravity
import android.view.View
import android.view.WindowInsets
import android.view.inputmethod.InputMethodManager
import android.widget.AdapterView
import android.widget.ArrayAdapter
import android.widget.CheckBox
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.Spinner
import android.widget.TextView
import android.widget.Toast
import androidx.core.widget.doAfterTextChanged
import com.speakingtome.core.AzureKey
import com.speakingtome.core.DictationException
import com.speakingtome.core.Keys
import com.speakingtome.core.checkKey
import com.speakingtome.core.DownloadProgress
import com.speakingtome.core.cleanKey
import com.speakingtome.core.offlineDownload
import com.speakingtome.core.offlineLanguages
import com.speakingtome.core.findAzureRegion
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.util.Calendar

/** Outlives the screen, for a key still being checked when it closes. */
private val appScope = MainScope()

/**
 * The app, laid out like the Windows one: Home (state, statistics, a field
 * to try, the history), Keyboard, Dictionary, and Settings (setup, keys,
 * dictation), with a search over all the settings.
 */
class SettingsActivity : Activity() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private lateinit var prefs: Prefs
    private val history by lazy { History.get(this) }

    private lateinit var mistral: EditText
    private lateinit var gemini: EditText
    private lateinit var azure: EditText
    private lateinit var azureStatus: TextView
    private lateinit var azureList: LinearLayout
    /** Azure Speech keys, one per region, as on Windows. */
    private var azureKeys = listOf<AzureKey>()
    /** The key last accepted for each provider, so a key is checked once. */
    private val checked = mutableMapOf<String, String>()

    private var query = ""
    private var search: Job? = null
    private var oldest: Long? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.settings)
        prefs = Prefs(this)

        val root = findViewById<View>(R.id.root)
        root.background = Aurora(this)
        // Drawn under the status and navigation bars: keep the content between them.
        val frame = findViewById<View>(R.id.frame)
        root.setOnApplyWindowInsetsListener { _, insets ->
            val bars = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.ime())
            frame.setPadding(bars.left, bars.top, bars.right, bars.bottom)
            insets
        }

        setUpSections()
        setUpNavigation()
        setUpHome()
        setUpSettings()
        setUpSync()
        setUpClips()
        setUpSearch()
        dictionaryShown = prefs.dictionary
        findViewById<EditText>(R.id.dictionary).setText(dictionaryShown)
        findViewById<EditText>(R.id.instructions).setText(prefs.instructions)
        // After a rotation or the dark theme: where the user was.
        savedInstanceState?.getInt("page")?.let { page -> if (pages.any { it.first == page }) show(page) }
        savedInstanceState?.getInt("section")?.let { id -> sections.find { it.id == id }?.let(::open) }
    }

    override fun onSaveInstanceState(out: Bundle) {
        super.onSaveInstanceState(out)
        out.putInt("page", shown)
        out.putInt("section", opened?.id ?: 0)
    }

    override fun onResume() {
        super.onResume()
        refreshSetup()
        refreshHome()
        refreshSync()
        refreshClips()
        showApps()
        showOffline()
        Updates.check(this)
        showUpdate()
        refreshSections()
        // Pick up what changed on Windows, at most once a minute.
        if (Sync.isOn(this) && System.currentTimeMillis() - prefs.syncLast > 60_000) syncNow(quiet = true)
    }

    override fun onPause() {
        save()
        // A key pasted without "Add": add it anyway, even once the screen is left.
        val pending = cleanKey(azure.text.toString())
        if (pending.isNotEmpty() && azureKeys.none { it.key == pending }) {
            val prefs = prefs
            appScope.launch {
                runCatching { findAzureRegion(pending) }.onSuccess { region ->
                    val k = prefs.keys
                    prefs.keys = Keys(k.mistral, k.gemini, k.azure.filter { it.region != region } + AzureKey(region, pending))
                }
            }
        }
        super.onPause()
    }

    override fun onDestroy() {
        scope.cancel()
        super.onDestroy()
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        refreshSetup()
        refreshHome()
    }

    // --- Pages ------------------------------------------------------------------

    private val pages by lazy {
        listOf(
            R.id.nav_home to R.id.page_home,
            R.id.nav_keyboard to R.id.page_keyboard,
            R.id.nav_dictionary to R.id.page_dictionary,
            R.id.nav_settings to R.id.page_settings,
        )
    }

    private fun setUpNavigation() {
        for ((nav, _) in pages) findViewById<View>(nav).setOnClickListener { show(nav) }
        show(R.id.nav_home)
    }

    private var shown = R.id.nav_home

    private fun show(nav: Int) {
        close()
        shown = nav
        for ((n, _) in pages) findViewById<View>(n).isSelected = n == nav
        findViewById<View>(R.id.find_bar).visibility = if (nav in SEARCHED) View.VISIBLE else View.GONE
        findViewById<EditText>(R.id.find).setText("") // Shows the page.
        showFound("")
        if (nav == R.id.nav_home && ::prefs.isInitialized && ::mistral.isInitialized) refreshHome()
        if (nav == R.id.nav_dictionary && ::prefs.isInitialized) showCommands()
        hideKeyboard()
        listenBack()
    }

    // --- Sections -----------------------------------------------------------------

    /** The section opened in place of the list of its page. */
    private var opened: Section? = null
    /** How far the list was scrolled, to come back to the same place. */
    private var listAt = 0
    private val rows = mutableListOf<SectionRow>()

    private fun join(vararg parts: String?) = parts.filterNotNull().joinToString(" · ").replaceFirstChar { it.uppercase() }
    private fun choice(labels: Int, values: List<String>, value: String) = resources.getStringArray(labels).getOrNull(values.indexOf(value)).orEmpty()

    private val sections by lazy {
        listOf(
            Section(R.id.nav_keyboard, R.id.sec_layouts, R.drawable.ic_key_keyboard, R.string.kb_layouts_title, R.string.kb_layouts_note, R.string.find_layouts) {
                prefs.keyLayouts.joinToString(", ") { it.uppercase() } to false
            },
            Section(R.id.nav_keyboard, R.id.sec_look, R.drawable.ic_set_colors, R.string.kb_look_title, tags = R.string.find_theme) {
                join(choice(R.array.kb_themes, Look.MODES, prefs.keyTheme), choice(R.array.kb_darks, Look.DARK, prefs.keyDark).takeIf { prefs.keyTheme != "light" }) to false
            },
            Section(R.id.nav_keyboard, R.id.sec_keys, R.drawable.ic_set_size, R.string.kb_keys_title, tags = R.string.find_size) {
                join(choice(R.array.kb_sizes, Prefs.KEY_SIZES, prefs.keySize), getString(R.string.kb_number_row).takeIf { prefs.numberRow }, getString(R.string.kb_hand).takeIf { prefs.oneHand != "off" }) to false
            },
            Section(R.id.nav_keyboard, R.id.sec_bar, R.drawable.ic_set_buttons, R.string.kb_bar_title, R.string.kb_bar_note) {
                join(
                    getString(R.string.kb_show_switch).takeIf { prefs.showKeyboardSwitch },
                    getString(R.string.language).takeIf { prefs.showDictationLanguage },
                    getString(R.string.gif_title).takeIf { Gifs.on && prefs.showGifs },
                ).ifEmpty { getString(R.string.sum_none) } to false
            },
            Section(R.id.nav_keyboard, R.id.sec_words, R.drawable.ic_set_spell, R.string.kb_words_title, R.string.kb_words_note, R.string.find_suggestions) {
                join(getString(R.string.sum_suggest).takeIf { prefs.suggestions }, getString(R.string.sum_correct).takeIf { prefs.autoCorrect }).ifEmpty { getString(R.string.sum_off) } to false
            },
            Section(R.id.nav_keyboard, R.id.sec_clips, R.drawable.ic_key_clipboard, R.string.clips_title, R.string.clips_about, R.string.find_clips) {
                getString(if (Clips.isOn(this)) R.string.sum_drive_on else R.string.sum_drive_off) to false
            },
            Section(R.id.nav_keyboard, R.id.sec_gifs, R.drawable.ic_set_gif, R.string.gif_title, R.string.gif_about, R.string.find_gif) {
                getString(if (prefs.gifsFromText) R.string.sum_gif_text else R.string.sum_gif_now) to false
            },
            Section(R.id.nav_dictionary, R.id.sec_commands, R.drawable.ic_set_commands, R.string.cmd_title) {
                getString(if (prefs.voiceCommands) R.string.sum_commands else R.string.sum_off) to false
            },
            Section(R.id.nav_settings, R.id.sec_setup, R.drawable.ic_mic_line, R.string.page_setup) {
                val mic = hasMic()
                join(getString(if (mic) R.string.sum_mic_ok else R.string.sum_mic_no), getString(if (BubbleService.isEnabled(this)) R.string.sum_bubble_on else R.string.sum_bubble_off)) to !mic
            },
            Section(R.id.nav_settings, R.id.sec_api, R.drawable.ic_set_key, R.string.keys, R.string.keys_note, R.string.find_keys) {
                val k = prefs.keys
                val names = join("Mistral".takeIf { k.mistral.isNotEmpty() }, "Gemini".takeIf { k.gemini.isNotEmpty() }, "Azure".takeIf { k.azure.isNotEmpty() })
                names.ifEmpty { getString(R.string.sum_no_key) } to names.isEmpty()
            },
            Section(R.id.nav_settings, R.id.sec_dictation, R.drawable.ic_set_voice, R.string.page_language) {
                join(choice(R.array.languages, Prefs.LANGUAGES, prefs.language), getString(R.string.cmd_title).takeIf { prefs.voiceCommands }) to false
            },
            Section(R.id.nav_settings, R.id.sec_style, R.drawable.ic_set_style, R.string.page_style, R.string.category_note) { getString(R.string.sum_style) to false },
            Section(R.id.nav_settings, R.id.sec_offline, R.drawable.ic_set_offline, R.string.offline_title, R.string.offline_intro, R.string.find_offline) {
                val names = resources.getStringArray(R.array.languages)
                runCatching { offlineLanguages(Offline.dir(this)) }.getOrDefault(emptyList()).filter { it.installed }
                    .mapNotNull { names.getOrNull(Prefs.LANGUAGES.indexOf(it.lang)) }.joinToString(", ").ifEmpty { getString(R.string.sum_offline_none) } to false
            },
            Section(R.id.nav_settings, R.id.sec_sync, R.drawable.ic_set_sync, R.string.sync_title, R.string.sync_note, R.string.find_sync) {
                val problem = Sync.isOn(this) && prefs.syncError.isNotEmpty()
                getString(if (problem) R.string.sum_problem else if (Sync.isOn(this)) R.string.sum_drive_on else R.string.sum_drive_off) to problem
            },
            Section(R.id.nav_settings, R.id.sec_history, R.drawable.ic_set_history, R.string.history_title) {
                getString(if (prefs.historyOn) R.string.sum_kept else R.string.sum_not_kept) to false
            },
            Section(R.id.nav_settings, R.id.sec_about, R.drawable.ic_info, R.string.about, tags = R.string.find_about) { "Version " + Updates.version(this) to false },
        ).filter { Gifs.on || it.id != R.id.sec_gifs }
    }

    /** The list of each page, in cards of what goes together. */
    private fun setUpSections() {
        // Where a new card begins.
        val first = setOf(R.id.sec_words, R.id.sec_dictation, R.id.sec_sync)
        for ((nav, hub) in HUBS) {
            val list = findViewById<LinearLayout>(hub)
            var card: LinearLayout? = null
            for (s in sections.filter { it.nav == nav }) {
                if (card == null || s.id in first) card = LinearLayout(this, null, 0, R.style.Card_List).also {
                    it.orientation = LinearLayout.VERTICAL
                    list.addView(it, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply { bottomMargin = dp(12) })
                }
                val row = SectionRow(this, s) { open(s) }
                rows += row
                card.addView(row, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
            }
        }
        findViewById<View>(R.id.section_back).setOnClickListener { close() }
    }

    private fun refreshSections() = rows.forEach { it.refresh() }

    private fun page(nav: Int) = findViewById<android.widget.ScrollView>(pages.first { it.first == nav }.second)

    /** What is on a page: its cards and its list, or the section opened. */
    private fun place() {
        val content = page(shown).getChildAt(0) as android.view.ViewGroup
        val own = sections.map { it.id }.toSet()
        for (i in 0 until content.childCount) content.getChildAt(i).let { v ->
            v.visibility = if (if (v.id in own) v.id == opened?.id else opened == null) View.VISIBLE else View.GONE
        }
        val s = opened
        findViewById<View>(R.id.brand).visibility = if (s == null) View.VISIBLE else View.GONE
        findViewById<View>(R.id.section_bar).visibility = if (s == null) View.GONE else View.VISIBLE
        findViewById<View>(R.id.find_bar).visibility = if (s == null && shown in SEARCHED) View.VISIBLE else View.GONE
        if (s != null) {
            findViewById<TextView>(R.id.section_title).setText(s.title)
            findViewById<Info>(R.id.section_info).about = if (s.about != 0) getText(s.about) else ""
        }
    }

    private fun open(s: Section) {
        if (shown != s.nav) show(s.nav)
        if (opened == null) listAt = page(s.nav).scrollY
        hideKeyboard()
        opened = s
        place()
        page(s.nav).scrollTo(0, 0)
        listenBack()
    }

    private fun close() {
        if (opened == null) return
        hideKeyboard()
        if (::mistral.isInitialized) save()
        opened = null
        place()
        refreshSections()
        val page = page(shown)
        page.post { page.scrollTo(0, listAt) }
        listenBack()
    }

    /** What the back key does here before leaving the app: closes the section, or the search. */
    private fun back(): Boolean {
        val find = findViewById<EditText>(R.id.find)
        when {
            opened != null -> close()
            find.text.isNotEmpty() -> find.setText("")
            else -> return false
        }
        return true
    }

    private var backCallback: Any? = null

    /** Since Android 13, back must be asked for, and only while it is needed. */
    private fun listenBack() {
        if (android.os.Build.VERSION.SDK_INT < 33) return
        val needed = opened != null || findViewById<EditText>(R.id.find).text.isNotEmpty()
        val now = backCallback as? android.window.OnBackInvokedCallback
        if (needed && now == null) {
            val callback = android.window.OnBackInvokedCallback { back() }
            onBackInvokedDispatcher.registerOnBackInvokedCallback(android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT, callback)
            backCallback = callback
        } else if (!needed && now != null) {
            onBackInvokedDispatcher.unregisterOnBackInvokedCallback(now)
            backCallback = null
        }
    }

    @Deprecated("For Android 12 and earlier.")
    override fun onBackPressed() {
        @Suppress("DEPRECATION")
        if (!back()) super.onBackPressed()
    }

    /** The spoken commands, as on the Windows dictionary page; their switch is in the settings. */
    private fun showCommands() {
        findViewById<View>(R.id.cmd_off).visibility = if (prefs.voiceCommands) View.GONE else View.VISIBLE
    }

    // --- Home -------------------------------------------------------------------

    private fun setUpHome() {
        // A dictation in the field to try: show its timings and the history at once.
        findViewById<EditText>(R.id.try_field).doAfterTextChanged {
            search?.cancel()
            search = scope.launch {
                delay(400)
                refreshHome()
            }
        }
        findViewById<EditText>(R.id.history_search).doAfterTextChanged { text ->
            search?.cancel()
            search = scope.launch {
                delay(200)
                query = text.toString()
                loadHistory()
            }
        }
        findViewById<View>(R.id.history_more).setOnClickListener { loadHistory(more = true) }
    }

    private fun refreshHome() {
        val bubble = BubbleService.isEnabled(this)
        val ready = hasMic() && (bubble || imeEnabled())
        val keys = prefs.keys
        val hasKey = keys.mistral.isNotEmpty() || keys.gemini.isNotEmpty() || keys.azure.isNotEmpty()
        val (title, body) = when {
            !ready -> R.string.setup_title to R.string.setup_text
            !hasKey -> R.string.nokey_title to R.string.nokey_text
            bubble -> R.string.ready_title to R.string.ready_bubble
            else -> R.string.ready_title to R.string.ready_keyboard
        }
        findViewById<TextView>(R.id.ready_title).setText(title)
        // How to dictate is behind the "i"; what is missing is said.
        val done = ready && hasKey
        findViewById<TextView>(R.id.ready_text).apply {
            setText(body)
            visibility = if (done) View.GONE else View.VISIBLE
        }
        findViewById<Info>(R.id.ready_info).about = if (!done) "" else getString(body) + if (bubble) "\n\n" + getString(R.string.ready_hint) else ""

        runCatching { history.stats() }.getOrNull()?.let { stats ->
            findViewById<TextView>(R.id.stat_week).text = "%,d".format(stats.wordsThisWeek)
            findViewById<TextView>(R.id.stat_wpm).text = stats.wordsPerMinute.toString()
            findViewById<TextView>(R.id.stat_streak).text = if (stats.streak > 0) "${stats.streak} 🔥" else "0"
        }
        runCatching { history.details() }.onFailure { android.util.Log.w("SpeakingToMe", "statistics", it) }.getOrNull()?.let { showDetails(it) }
        findViewById<Info>(R.id.last_timing).about = timingText(prefs.lastTiming)
        findViewById<View>(R.id.history_off).visibility = if (prefs.historyOn) View.GONE else View.VISIBLE
        loadHistory()
    }

    /** The button of the About card: looks now, and says what it found. */
    private fun checkUpdate() {
        val button = findViewById<TextView>(R.id.update_check)
        val state = findViewById<TextView>(R.id.update_state)
        button.isEnabled = false
        state.visibility = View.VISIBLE
        state.setText(R.string.update_checking)
        Updates.check(this, force = true) { result ->
            if (isDestroyed) return@check
            button.isEnabled = true
            when (result) {
                is Updates.Result.Newer -> {
                    state.text = getString(R.string.update_found, result.release.version)
                    button.text = getString(R.string.update_download, result.release.version)
                    button.setOnClickListener { Updates.open(this, result.release) }
                }
                Updates.Result.UpToDate -> state.text = getString(R.string.update_none, Updates.version(this))
                Updates.Result.Failed -> state.setText(R.string.update_failed)
            }
            showUpdate()
        }
    }

    /** A newer version, on the home page; asks once to allow its notifications. */
    private fun showUpdate() {
        val r = Updates.available(this)
        findViewById<TextView>(R.id.update_banner).apply {
            visibility = if (r == null) View.GONE else View.VISIBLE
            if (r != null) {
                text = getString(R.string.update_banner, r.version)
                setOnClickListener { Updates.open(this@SettingsActivity, r) }
            }
        }
        if (android.os.Build.VERSION.SDK_INT >= 33 && !prefs.askedNotifications &&
            checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != android.content.pm.PackageManager.PERMISSION_GRANTED
        ) {
            prefs.askedNotifications = true
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 2)
        }
    }

    /** The statistics and cost cards, as the Windows statistics page. */
    private fun showDetails(d: History.Details) {
        val card = findViewById<View>(R.id.stats_card)
        card.visibility = if (d.dictations > 0 || d.corrections > 0) View.VISIBLE else View.GONE
        findViewById<Bars>(R.id.stats_days).values = d.days.map { it.second }
        fun n(v: Long) = "%,d".format(v)
        fun time(min: Double) = if (min < 60) getString(R.string.minutes_n, min.toInt()) else getString(R.string.hours_n, "%.1f".format(min / 60))
        val lines = mutableListOf(
            getString(R.string.stats_dictations, n(d.dictations), n(d.words)),
            getString(R.string.stats_spoken, time(d.audioMs / 60_000.0)),
            getString(R.string.stats_saved, time(d.minutesSaved)),
            getString(R.string.stats_corrections, n(d.corrections)),
            getString(R.string.stats_best_streak, d.bestStreak),
        )
        val total = d.byCategory.sumOf { it.second }.coerceAtLeast(1)
        if (d.byCategory.isNotEmpty()) {
            lines += getString(R.string.stats_by_category) + " " +
                d.byCategory.joinToString(" · ") { (c, w) -> "${categoryLabel(c)} ${w * 100 / total} %" }
        }
        findViewById<TextView>(R.id.stats_lines).text = lines.joinToString("\n")
        fun usd(v: Double) = if (v > 0 && v < 0.01) "%.4f $".format(v) else "%.2f $".format(v)
        val month = d.usageMonth.cost()
        val all = d.usageTotal.cost()
        val sum = all.first + all.second + all.third
        findViewById<TextView>(R.id.cost_lines).text = if (d.priced == 0L) getString(R.string.cost_none) else listOf(
            getString(R.string.cost_month, usd(month.first + month.second + month.third)),
            getString(R.string.cost_total, usd(sum), n(d.priced)),
            getString(R.string.cost_avg, usd(sum / d.priced)),
            getString(R.string.cost_split, usd(all.third), usd(all.first), usd(all.second)),
        ).joinToString("\n")
    }

    /** The history, grouped by day; `more` adds the older page. */
    private fun loadHistory(more: Boolean = false) {
        val list = findViewById<LinearLayout>(R.id.history_list)
        val items = runCatching { history.list(query, if (more) oldest else null) }.getOrDefault(emptyList())
        if (!more) list.removeAllViews()
        var lastDay = if (more) list.tag as? String else null
        for (item in items) {
            val day = dayLabel(item.createdAt)
            if (day != lastDay) {
                list.addView(TextView(this).apply {
                    this.text = day
                    textSize = 12f
                    typeface = Typeface.create(resources.getFont(R.font.jakarta), Typeface.BOLD)
                    setTextColor(getColor(R.color.muted))
                    setPadding(0, dp(14), 0, 0)
                })
                lastDay = day
            }
            list.addView(entryView(item))
        }
        list.tag = lastDay
        if (items.isNotEmpty()) oldest = items.last().createdAt
        findViewById<View>(R.id.history_more).visibility = if (items.size == History.PAGE) View.VISIBLE else View.GONE
        val empty = !more && items.isEmpty()
        findViewById<TextView>(R.id.history_empty).apply {
            visibility = if (empty) View.VISIBLE else View.GONE
            setText(if (query.isNotBlank()) R.string.history_no_match else R.string.recent_empty)
        }
    }

    private fun entryView(item: History.Item): View {
        val v = layoutInflater.inflate(R.layout.history_entry, findViewById(R.id.history_list), false)
        val text = v.findViewById<TextView>(R.id.text)
        val note = v.findViewById<TextView>(R.id.note)
        val editBox = v.findViewById<View>(R.id.edit_box)
        val edit = v.findViewById<EditText>(R.id.edit)
        val actions = v.findViewById<View>(R.id.actions)
        var current = item.text

        val meta = buildList {
            add(DateFormat.getTimeFormat(this@SettingsActivity).format(item.createdAt))
            val category = categoryLabel(item.category)
            add(category)
            appLabel(item.app)?.takeIf { !it.equals(category, ignoreCase = true) }?.let { add(it) }
            add(getString(R.string.words, item.words))
            item.language?.let { add(it.uppercase()) }
        }
        v.findViewById<TextView>(R.id.meta).text = meta.joinToString("   ")
        text.text = current

        fun flash(message: String) {
            note.text = message
            note.visibility = View.VISIBLE
            note.postDelayed({ note.visibility = View.GONE }, 1600)
        }

        fun editing(on: Boolean) {
            editBox.visibility = if (on) View.VISIBLE else View.GONE
            text.visibility = if (on) View.GONE else View.VISIBLE
            actions.visibility = if (on) View.GONE else View.VISIBLE
        }

        v.findViewById<View>(R.id.copy).setOnClickListener {
            getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("Speaking To Me", current))
            flash(getString(R.string.copied_short))
        }
        v.findViewById<View>(R.id.modify).setOnClickListener {
            edit.setText(current)
            editing(true)
            edit.requestFocus()
        }
        v.findViewById<View>(R.id.cancel).setOnClickListener { editing(false) }
        v.findViewById<View>(R.id.save).setOnClickListener {
            val new = edit.text.toString().trim()
            val added = runCatching { history.update(item.id, new) }.getOrDefault(emptyList())
            current = new
            text.text = new
            editing(false)
            showSuggestions(v, added.filter { w -> !inDictionary(w) })
        }
        v.findViewById<View>(R.id.delete).setOnClickListener {
            runCatching { history.delete(item.id) }
            (v.parent as? LinearLayout)?.removeView(v)
        }
        return v
    }

    /** After an edit, the new words, to add to the dictionary in one tap. */
    private fun showSuggestions(entry: View, words: List<String>) {
        val box = entry.findViewById<View>(R.id.suggest_box)
        val row = entry.findViewById<LinearLayout>(R.id.suggest)
        row.removeAllViews()
        if (words.isEmpty()) {
            box.visibility = View.GONE
            return
        }
        row.addView(TextView(this).apply {
            setText(R.string.suggest_words)
            textSize = 12.5f
            setTextColor(getColor(R.color.muted))
            setPadding(0, 0, dp(8), 0)
        })
        for (w in words) {
            row.addView(TextView(this).apply {
                text = "+ $w"
                textSize = 12.5f
                setTextColor(getColor(R.color.accent))
                setBackgroundResource(R.drawable.chip_bg)
                setPadding(dp(10), dp(4), dp(10), dp(4))
                layoutParams = LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply { marginEnd = dp(6) }
                setOnClickListener {
                    addToDictionary(w)
                    row.removeView(this)
                    Toast.makeText(this@SettingsActivity, getString(R.string.dict_word_added, w), Toast.LENGTH_SHORT).show()
                    if (row.childCount <= 1) box.visibility = View.GONE
                }
            })
        }
        box.visibility = View.VISIBLE
    }

    private fun inDictionary(word: String) =
        prefs.dictionary.lines().any { line -> line.split("->").any { it.trim().equals(word, ignoreCase = true) } }

    private fun addToDictionary(word: String) {
        val field = findViewById<EditText>(R.id.dictionary)
        val now = field.text.toString().trimEnd()
        val updated = if (now.isEmpty()) word else "$now\n$word"
        field.setText(updated)
        save()
    }

    private fun dayLabel(ms: Long): String {
        val day = Calendar.getInstance().apply { timeInMillis = ms }
        val today = Calendar.getInstance()
        val yesterday = Calendar.getInstance().apply { add(Calendar.DAY_OF_YEAR, -1) }
        fun same(a: Calendar, b: Calendar) = a.get(Calendar.YEAR) == b.get(Calendar.YEAR) && a.get(Calendar.DAY_OF_YEAR) == b.get(Calendar.DAY_OF_YEAR)
        return when {
            same(day, today) -> getString(R.string.today)
            same(day, yesterday) -> getString(R.string.yesterday)
            else -> DateFormat.format("EEEE d MMMM yyyy", ms).toString().replaceFirstChar { it.uppercase() }
        }
    }

    private fun categoryLabel(category: String) = getString(
        when (category) {
            "email" -> R.string.cat_email
            "messaging" -> R.string.cat_messaging
            "ai" -> R.string.cat_ai
            "document" -> R.string.cat_document
            else -> R.string.cat_other
        },
    )

    private val labels = mutableMapOf<String, String?>()

    /** The name of the app a text was written in, when Android lets us know it. */
    private fun appLabel(pkg: String): String? = labels.getOrPut(pkg) {
        if (pkg.isEmpty() || pkg == packageName) null
        else runCatching { packageManager.getApplicationLabel(packageManager.getApplicationInfo(pkg, 0)).toString() }
            .getOrElse { pkg.substringAfterLast('.').replaceFirstChar { it.uppercase() } }
    }

    // --- Settings ---------------------------------------------------------------

    /** One button per language, three per row; the current language stays chosen. */
    private fun showFavoriteLanguages() {
        val box = findViewById<LinearLayout>(R.id.fav_langs)
        box.removeAllViews()
        val names = resources.getStringArray(R.array.languages)
        val favorites = prefs.favoriteLanguages
        val columns = if (resources.configuration.screenWidthDp > 560) 6 else 3
        fun cell() = LinearLayout.LayoutParams(0, dp(40), 1f).apply { setMargins(dp(3), dp(3), dp(3), dp(3)) }
        Prefs.LANGUAGES.chunked(columns).forEach { codes ->
            val row = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL; isBaselineAligned = false }
            codes.forEach { code ->
                row.addView(CheckBox(this).apply {
                    text = names[Prefs.LANGUAGES.indexOf(code)]
                    textSize = 13.5f
                    buttonDrawable = null
                    gravity = Gravity.CENTER
                    setPadding(dp(4), 0, dp(4), 0)
                    setBackgroundResource(R.drawable.choice_bg)
                    setTextColor(ColorStateList(arrayOf(intArrayOf(android.R.attr.state_checked), intArrayOf()), intArrayOf(getColor(R.color.accent), getColor(R.color.fg))))
                    maxLines = 1
                    ellipsize = android.text.TextUtils.TruncateAt.END
                    isChecked = code in favorites
                    isEnabled = code != prefs.language
                    setOnCheckedChangeListener { _, on ->
                        val now = prefs.favoriteLanguages
                        prefs.favoriteLanguages = if (on) now + code else now - code
                        prefs.settingsUpdatedAt = System.currentTimeMillis()
                    }
                }, cell())
            }
            repeat(columns - codes.size) { row.addView(View(this), cell()) }
            box.addView(row)
        }
    }

    private var styleCategory = "other"

    /** The style and correction of the kind of app picked above them. */
    private fun setUpStyles() {
        val names = Prefs.CATEGORIES.map { categoryLabel(it) }
        findViewById<Spinner>(R.id.category).apply {
            adapter = ArrayAdapter(this@SettingsActivity, R.layout.spinner_item, names)
            setSelection(Prefs.CATEGORIES.indexOf(styleCategory))
            onItemSelectedListener = object : AdapterView.OnItemSelectedListener {
                override fun onItemSelected(parent: AdapterView<*>?, view: View?, position: Int, rowId: Long) {
                    styleCategory = Prefs.CATEGORIES[position]
                    showStyle()
                }
                override fun onNothingSelected(parent: AdapterView<*>?) {}
            }
        }
        showStyle()
    }

    private fun showStyle() {
        val category = styleCategory
        val (style, level) = prefs.styleOf(category)
        fun save(newStyle: String, newLevel: String) {
            if (category != styleCategory || (newStyle to newLevel) == prefs.styleOf(category)) return
            prefs.setStyleOf(category, newStyle, newLevel)
            prefs.settingsUpdatedAt = System.currentTimeMillis()
        }
        spinner(R.id.style, R.array.styles, Prefs.STYLES, style) { save(it, prefs.styleOf(category).second) }
        spinner(R.id.level, R.array.levels, Prefs.LEVELS, level) { save(prefs.styleOf(category).first, it) }
    }

    /** The apps dictated into, each with its kind: found by the app, or chosen by the user. */
    private fun showApps() {
        val list = findViewById<LinearLayout>(R.id.apps_list)
        list.removeAllViews()
        val apps = prefs.appsSeen
        findViewById<View>(R.id.apps_empty).visibility = if (apps.isEmpty()) View.VISIBLE else View.GONE
        for (pkg in apps) {
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = android.view.Gravity.CENTER_VERTICAL
                if (list.childCount > 0) setPadding(0, dp(8), 0, 0)
            }
            row.addView(TextView(this).apply {
                text = appLabel(pkg) ?: pkg
                textSize = 14f
                setTextColor(getColor(R.color.fg))
                maxLines = 1
                ellipsize = android.text.TextUtils.TruncateAt.END
            }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
            val values = listOf<String?>(null) + Prefs.CATEGORIES
            val names = listOf(getString(R.string.cat_auto, categoryLabel(categoryOfPackage(pkg)))) + Prefs.CATEGORIES.map { categoryLabel(it) }
            row.addView(Spinner(this, null, 0, R.style.Select).apply {
                adapter = ArrayAdapter(this@SettingsActivity, R.layout.spinner_item, names)
                setSelection(values.indexOf(prefs.categoryOverride(pkg)).coerceAtLeast(0))
                onItemSelectedListener = object : AdapterView.OnItemSelectedListener {
                    override fun onItemSelected(parent: AdapterView<*>?, view: View?, position: Int, rowId: Long) =
                        prefs.setCategoryOverride(pkg, values[position])
                    override fun onNothingSelected(parent: AdapterView<*>?) {}
                }
            }, LinearLayout.LayoutParams(dp(190), dp(46)).apply { marginStart = dp(10) })
            list.addView(row)
        }
    }

    /** Offline dictation: one row per language, downloaded on its own. */
    private fun showOffline() {
        val list = findViewById<LinearLayout>(R.id.offline_list)
        list.removeAllViews()
        val dir = Offline.dir(this)
        val names = resources.getStringArray(R.array.languages)
        fun name(code: String) = names.getOrNull(Prefs.LANGUAGES.indexOf(code)) ?: code
        val langs = runCatching { offlineLanguages(dir) }.getOrDefault(emptyList())
            .sortedBy { Prefs.LANGUAGES.indexOf(it.lang) }
        for (l in langs) {
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                minimumHeight = dp(58)
            }
            val label = android.text.SpannableStringBuilder(name(l.lang))
            if (l.shared.isNotEmpty()) {
                val start = label.length
                label.append("\n").append(getString(R.string.offline_with, l.shared.joinToString(", ") { name(it) }))
                label.setSpan(android.text.style.ForegroundColorSpan(getColor(R.color.muted)), start, label.length, 0)
                label.setSpan(android.text.style.RelativeSizeSpan(0.85f), start, label.length, 0)
            }
            row.addView(TextView(this).apply {
                text = label
                textSize = 14f
                setTextColor(getColor(R.color.fg))
                // Arabic too starts on the side of the app's language.
                textDirection = View.TEXT_DIRECTION_LOCALE
                textAlignment = View.TEXT_ALIGNMENT_VIEW_START
            }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
            if (l.installed) {
                row.addView(TextView(this).apply {
                    setText(R.string.offline_installed)
                    textSize = 13f
                    setTypeface(typeface, Typeface.BOLD)
                    setTextColor(getColor(R.color.accent))
                })
                row.addView(TextView(this, null, 0, R.style.Btn_Ghost).apply {
                    setText(R.string.offline_remove)
                    setTextColor(getColor(R.color.danger))
                    setOnClickListener {
                        runCatching { com.speakingtome.core.Engine().offlineRemove(dir, l.lang) }
                        showOffline()
                    }
                }, LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, dp(40)))
            } else {
                val mb = (l.size.toLong() / 1_000_000).coerceAtLeast(1)
                row.addView(TextView(this, null, 0, R.style.Btn_Secondary).apply {
                    text = getString(R.string.offline_download, mb.toString())
                    setOnClickListener { download(l.lang, this) }
                }, LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, dp(40)))
            }
            list.addView(row)
        }
    }

    /** Downloads a language; the button shows how far it is. */
    private fun download(lang: String, button: TextView) {
        val list = findViewById<LinearLayout>(R.id.offline_list)
        for (i in 0 until list.childCount) list.getChildAt(i).isEnabled = false
        button.isEnabled = false
        button.text = getString(R.string.offline_progress, 0)
        val progress = object : DownloadProgress {
            override fun progress(done: ULong, total: ULong) {
                val pct = if (total > 0uL) (done.toDouble() * 100 / total.toDouble()).toInt() else 0
                button.post { button.text = getString(R.string.offline_progress, pct) }
            }
        }
        appScope.launch {
            val error = runCatching { offlineDownload(Offline.dir(this@SettingsActivity), lang, progress) }.exceptionOrNull()
            if (error != null) {
                android.util.Log.w("SpeakingToMe", "offline download failed", error)
                val code = (error as? DictationException.Failed)?.code?.removePrefix("E:") ?: "?"
                Toast.makeText(this@SettingsActivity, getString(R.string.offline_failed, code), Toast.LENGTH_LONG).show()
            }
            if (!isDestroyed) showOffline()
        }
    }

    private fun setUpSettings() {
        findViewById<View>(R.id.mic_allow).setOnClickListener {
            requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO), 1)
        }
        findViewById<View>(R.id.bubble_enable).setOnClickListener {
            startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS))
        }
        findViewById<TextView>(R.id.about_version).text = getString(R.string.about_version, Updates.version(this))
        findViewById<View>(R.id.update_check).setOnClickListener { checkUpdate() }
        findViewById<View>(R.id.app_info).setOnClickListener {
            startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:$packageName")))
        }
        findViewById<View>(R.id.ime_enable).setOnClickListener {
            startActivity(Intent(Settings.ACTION_INPUT_METHOD_SETTINGS))
        }
        findViewById<View>(R.id.ime_pick).setOnClickListener {
            getSystemService(InputMethodManager::class.java).showInputMethodPicker()
        }

        val keys = prefs.keys
        mistral = findViewById<EditText>(R.id.key_mistral).apply { setText(keys.mistral) }
        gemini = findViewById<EditText>(R.id.key_gemini).apply { setText(keys.gemini) }
        // A key is checked when pasted or typed, as the Azure ones are.
        watchKey("mistral", mistral, findViewById(R.id.mistral_state))
        watchKey("gemini", gemini, findViewById(R.id.gemini_state))

        azure = findViewById(R.id.key_azure)
        azureStatus = findViewById(R.id.azure_status)
        azureList = findViewById(R.id.azure_list)
        azureKeys = keys.azure
        showAzureKeys()
        findViewById<View>(R.id.azure_add).setOnClickListener { addAzureKey() }
        azure.setOnEditorActionListener { _, _, _ -> addAzureKey(); true }

        spinner(R.id.language, R.array.languages, Prefs.LANGUAGES, prefs.language) {
            if (it != prefs.language) {
                prefs.language = it
                prefs.settingsUpdatedAt = System.currentTimeMillis()
            }
            showFavoriteLanguages()
        }
        showFavoriteLanguages()
        setUpStyles()
        check(R.id.voice_commands, prefs.voiceCommands) { prefs.voiceCommands = it }
        check(R.id.dictation_sounds, prefs.dictationSounds) { prefs.dictationSounds = it }
        check(R.id.insert_effect, prefs.insertEffect) { prefs.insertEffect = it }
        check(R.id.use_field, prefs.useFieldText) { prefs.useFieldText = it }
        check(R.id.learn_words, prefs.learnWords) { prefs.learnWords = it }
        setUpLayouts()
        for (id in listOf(R.id.spell_pick, R.id.spell_setup_pick)) findViewById<View>(id).setOnClickListener {
            // This page has no public name; the one of the keyboards is close to it.
            val page = Intent(Intent.ACTION_MAIN).setClassName("com.android.settings", "com.android.settings.Settings\$SpellCheckersSettingsActivity")
            runCatching { startActivity(page) }.onFailure { runCatching { startActivity(Intent(android.provider.Settings.ACTION_INPUT_METHOD_SETTINGS)) } }
        }
        spinner(R.id.kb_theme, R.array.kb_themes, Look.MODES, prefs.keyTheme) { prefs.keyTheme = it; showLooks() }
        spinner(R.id.kb_dark, R.array.kb_darks, Look.DARK, prefs.keyDark) { prefs.keyDark = it; showLooks() }
        spinner(R.id.kb_size, R.array.kb_sizes, Prefs.KEY_SIZES, prefs.keySize) { prefs.keySize = it }
        spinner(R.id.kb_hand, R.array.kb_hands, Prefs.HANDS, prefs.oneHand) {
            prefs.oneHand = it
            if (it != "off") prefs.handSide = it
        }
        if (!Gifs.on) findViewById<View>(R.id.kb_show_gifs).visibility = View.GONE
        check(R.id.kb_number_row, prefs.numberRow) { prefs.numberRow = it }
        check(R.id.kb_vibration, prefs.keyVibration) { prefs.keyVibration = it }
        check(R.id.kb_show_switch, prefs.showKeyboardSwitch) { prefs.showKeyboardSwitch = it }
        check(R.id.kb_show_gifs, prefs.showGifs) { prefs.showGifs = it }
        check(R.id.gif_from_text, prefs.gifsFromText) { prefs.gifsFromText = it }
        check(R.id.kb_show_language, prefs.showDictationLanguage) { prefs.showDictationLanguage = it }
        check(R.id.kb_suggestions, prefs.suggestions) { prefs.suggestions = it }
        check(R.id.kb_correct, prefs.autoCorrect) { prefs.autoCorrect = it }
        findViewById<View>(R.id.kb_forget).setOnClickListener {
            Words.forget(prefs)
            Toast.makeText(this, R.string.kb_forgotten, Toast.LENGTH_SHORT).show()
        }
        check(R.id.auto_return, prefs.autoReturn) { prefs.autoReturn = it }
        check(R.id.lang_badge, prefs.showLanguageBadge) { prefs.showLanguageBadge = it }
        check(R.id.history_on, prefs.historyOn) {
            prefs.historyOn = it
            refreshHome()
        }
        findViewById<View>(R.id.history_clear).setOnClickListener {
            AlertDialog.Builder(this)
                .setMessage(R.string.history_clear_confirm)
                .setPositiveButton(R.string.history_clear_yes) { _, _ ->
                    runCatching { history.clear() }
                    Toast.makeText(this, R.string.history_cleared, Toast.LENGTH_SHORT).show()
                    refreshHome()
                }
                .setNegativeButton(R.string.cancel, null)
                .show()
        }
    }

    /** The arrangements kept: one at least. */
    private fun setUpLayouts() {
        val boxes = mapOf("azerty" to R.id.kb_azerty, "qwerty" to R.id.kb_qwerty, "qwertz" to R.id.kb_qwertz)
        for ((name, id) in boxes) check(id, name in prefs.keyLayouts) { on ->
            val kept = prefs.keyLayouts.filter { it != name } + listOfNotNull(name.takeIf { on })
            if (kept.isEmpty()) {
                findViewById<CheckBox>(id).isChecked = true
                Toast.makeText(this, R.string.kb_one_layout, Toast.LENGTH_SHORT).show()
            } else {
                prefs.keyLayouts = kept
            }
        }
    }

    // --- Search -------------------------------------------------------------------

    private fun setUpSearch() {
        val field = findViewById<EditText>(R.id.find)
        field.doAfterTextChanged { showFound(it.toString()) }
        field.setOnEditorActionListener { _, _, _ -> hideKeyboard(); true }
        findViewById<View>(R.id.find_clear).setOnClickListener { field.setText("") }
    }

    /** A setting found, the page and the section where it is. */
    private class Found(val entry: SettingsSearch.Entry<View>, val nav: Int, val section: Section?)

    /** The settings found, on whatever page they are, in place of the cards. */
    private fun showFound(query: String) {
        val searching = query.isNotBlank()
        findViewById<View>(R.id.find_clear).visibility = if (query.isEmpty()) View.GONE else View.VISIBLE
        findViewById<View>(R.id.find_page).visibility = if (searching) View.VISIBLE else View.GONE
        listenBack()
        for ((n, page) in pages) findViewById<View>(page).visibility = if (n == shown && !searching) View.VISIBLE else View.GONE
        val list = findViewById<LinearLayout>(R.id.find_list)
        list.removeAllViews()
        if (!searching) return
        // Read each time: what the cards show depends on the keys, the permissions and the languages.
        val entries = listOf(R.id.nav_settings, R.id.nav_keyboard, R.id.nav_dictionary).flatMap { nav ->
            val content = page(nav).getChildAt(0) as android.view.ViewGroup
            val own = sections.filter { it.nav == nav }
            val hub = HUBS.first { it.first == nav }.second
            val cards = (0 until content.childCount).map { content.getChildAt(it) }.filter { v -> v.id != hub && own.none { it.id == v.id } }
            fun texts(vararg ids: Int) = ids.filter { it != 0 }.joinToString(" ") { getString(it) }
            SettingsSearch.read(cards).map { Found(it, nav, null) } + own.flatMap { s ->
                val inside = findViewById<android.view.ViewGroup>(s.id)
                SettingsSearch.read((0 until inside.childCount).map { inside.getChildAt(it) }, getString(s.title), texts(s.about, s.tags)).map { Found(it, nav, s) }
            }
        }.map { f -> SettingsSearch.Entry(f.entry.title, f.entry.section, f).apply { around.append(f.entry.around) } }
        val found = SettingsSearch.find(entries, query).take(20)
        if (found.isEmpty()) {
            list.addView(TextView(this, null, 0, R.style.Body).apply {
                text = getString(R.string.find_none, query.trim())
                setTextColor(getColor(R.color.muted))
                setPadding(dp(12), dp(12), dp(12), dp(12))
            })
        }
        for (e in found) {
            val page = findViewById<TextView>(e.target.nav).text.toString()
            val path = listOf(page, e.section).filter { it != e.title }.distinct().joinToString(" › ")
            list.addView(TextView(this, null, 0, R.style.Body).apply {
                text = android.text.SpannableStringBuilder(e.title).apply {
                    setSpan(android.text.style.StyleSpan(Typeface.BOLD), 0, length, 0)
                    if (path.isNotEmpty()) {
                        val start = length
                        append("\n").append(path)
                        setSpan(android.text.style.ForegroundColorSpan(getColor(R.color.muted)), start, length, 0)
                        setSpan(android.text.style.RelativeSizeSpan(0.88f), start, length, 0)
                    }
                }
                setBackgroundResource(R.drawable.btn_ghost)
                setPadding(dp(12), dp(10), dp(12), dp(10))
                setOnClickListener { goTo(e.target) }
            }, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
        }
    }

    /** Opens the page of a setting, brings it into view and lights it up for a moment. */
    private fun goTo(found: Found) {
        hideKeyboard()
        show(found.nav)
        found.section?.let(::open)
        // The section itself: it is there, nothing to light up.
        if (found.section != null && found.entry.title == getString(found.section.title)) return
        val target = found.entry.target
        val page = page(found.nav)
        // Once the keyboard has left and the page has its size.
        page.postDelayed({
            if (isDestroyed || !target.isAttachedToWindow) return@postDelayed
            val r = android.graphics.Rect(0, 0, target.width, target.height)
            page.offsetDescendantRectToMyCoords(target, r)
            page.smoothScrollTo(0, (r.top - page.height / 4).coerceAtLeast(0))
            val light = android.graphics.drawable.GradientDrawable().apply {
                setColor(getColor(R.color.accent))
                cornerRadius = dp(8).toFloat()
                setBounds(-dp(6), -dp(4), target.width + dp(6), target.height + dp(4))
            }
            light.alpha = 0
            target.overlay.add(light)
            android.animation.ValueAnimator.ofInt(0, 70, 70, 0).apply {
                duration = 1_600
                addUpdateListener { light.alpha = it.animatedValue as Int; target.invalidate() }
                addListener(object : android.animation.AnimatorListenerAdapter() {
                    override fun onAnimationEnd(animation: android.animation.Animator) = target.overlay.remove(light)
                })
                start()
            }
        }, 250)
    }

    private fun hideKeyboard() {
        val root = findViewById<View>(R.id.root)
        // The focus would else go to the next field, which would call the keyboard back.
        root.requestFocus()
        getSystemService(InputMethodManager::class.java).hideSoftInputFromWindow(root.windowToken, 0)
    }

    private fun refreshSetup() {
        val mic = hasMic()
        findViewById<TextView>(R.id.mic_state).apply {
            setText(R.string.mic_ok)
            visibility = if (mic) View.VISIBLE else View.GONE
        }
        findViewById<View>(R.id.mic_allow).visibility = if (mic) View.GONE else View.VISIBLE
        val bubble = BubbleService.isEnabled(this)
        findViewById<TextView>(R.id.bubble_state).apply {
            text = "✓ " + getString(R.string.bubble_on)
            visibility = if (bubble) View.VISIBLE else View.GONE
        }
        findViewById<View>(R.id.bubble_setup).visibility = if (bubble) View.GONE else View.VISIBLE
        val ime = imeEnabled()
        findViewById<TextView>(R.id.ime_state).apply {
            text = if (ime) "✓ " + getString(R.string.ime_ok) else getString(R.string.ime_off)
            setTextColor(getColor(if (ime) R.color.accent else R.color.error))
        }
        findViewById<View>(R.id.ime_enable).visibility = if (ime) View.GONE else View.VISIBLE
        // Before Android 12, there is no way to know which one is chosen.
        if (android.os.Build.VERSION.SDK_INT >= 31) {
            val manager = getSystemService(android.view.textservice.TextServicesManager::class.java)
            val on = manager.isSpellCheckerEnabled && manager.currentSpellCheckerInfo?.packageName == packageName
            findViewById<TextView>(R.id.spell_state).apply {
                text = "✓ " + getString(R.string.spell_on)
                visibility = if (on) View.VISIBLE else View.GONE
            }
            findViewById<View>(R.id.spell_setup).visibility = if (ime && !on) View.VISIBLE else View.GONE
        }
    }

    private fun imeEnabled() =
        getSystemService(InputMethodManager::class.java).enabledInputMethodList.any { it.packageName == packageName }

    private fun hasMic() = checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED

    private fun save() {
        prefs.keys = Keys(cleanKey(mistral.text.toString()), cleanKey(gemini.text.toString()), azureKeys)
        // Only an edit made here: a dictionary changed by a sync meanwhile is not overwritten.
        val dictionary = findViewById<EditText>(R.id.dictionary).text.toString()
        if (dictionary != dictionaryShown) {
            prefs.dictionary = dictionary
            dictionaryShown = dictionary
            runCatching { history.setDictionary(dictionary) }
            Sync.request(this, delayMs = 2_000)
        }
        prefs.instructions = findViewById<EditText>(R.id.instructions).text.toString()
    }

    /** Checks a Mistral or Gemini key once the user stops typing, and says whether it is accepted. */
    private fun watchKey(provider: String, field: EditText, state: TextView) {
        var job: Job? = null
        field.doAfterTextChanged {
            job?.cancel()
            val key = cleanKey(field.text.toString())
            if (key.isEmpty() || checked[provider] == key) {
                if (key.isEmpty()) state.visibility = View.GONE
                return@doAfterTextChanged
            }
            job = scope.launch {
                delay(700)
                state.setTextColor(getColor(R.color.muted))
                state.visibility = View.VISIBLE
                state.setText(R.string.key_checking)
                try {
                    checkKey(provider, key)
                    checked[provider] = key
                    state.setTextColor(getColor(R.color.accent))
                    state.setText(R.string.key_ok)
                    save()
                } catch (e: DictationException.Failed) {
                    state.setTextColor(getColor(R.color.error))
                    state.text = when (e.code) {
                        "E:bad_key" -> getString(R.string.e_bad_key)
                        "E:network", "E:timeout" -> getString(R.string.e_network)
                        else -> getString(R.string.e_other) + " (${e.code.removePrefix("E:")})"
                    }
                }
            }
        }
    }

    /** An Azure key works in one region only: find it, as on Windows, then keep one key per region. */
    private fun addAzureKey() {
        val key = cleanKey(azure.text.toString())
        if (key.isEmpty()) return
        azureStatus.setTextColor(getColor(R.color.muted))
        azureStatus.visibility = View.VISIBLE
        azureStatus.text = getString(R.string.azure_searching)
        scope.launch {
            try {
                val region = findAzureRegion(key)
                azureKeys = azureKeys.filter { it.region != region } + AzureKey(region, key)
                azure.setText("")
                azureStatus.setTextColor(getColor(R.color.accent))
                azureStatus.text = getString(R.string.azure_added, region)
                showAzureKeys()
                save()
            } catch (e: DictationException.Failed) {
                azureStatus.setTextColor(getColor(R.color.error))
                azureStatus.text = when (e.code) {
                    "E:bad_key" -> getString(R.string.e_bad_key)
                    "E:network", "E:timeout" -> getString(R.string.e_network)
                    else -> getString(R.string.e_other) + " (${e.code})"
                }
            }
        }
    }

    private fun showAzureKeys() {
        azureList.removeAllViews()
        for (k in azureKeys) {
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setBackgroundResource(R.drawable.entry_bg)
                setPadding(dp(12), 0, dp(4), 0)
                layoutParams = LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply { bottomMargin = dp(8) }
            }
            row.addView(TextView(this).apply {
                text = getString(R.string.azure_region, k.region) + "   ••••" + k.key.takeLast(4)
                textSize = 14f
                setTextColor(getColor(R.color.fg))
            }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
            row.addView(TextView(this, null, 0, R.style.Btn_Ghost).apply {
                setText(R.string.azure_remove)
                setTextColor(getColor(R.color.danger))
                setOnClickListener {
                    azureKeys = azureKeys.filter { it.region != k.region }
                    showAzureKeys()
                    save()
                }
            }, LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, dp(40)))
            azureList.addView(row)
        }
    }

    /** The keyboard by day and by night, or only the one that serves. */
    private fun showLooks() {
        val day = prefs.keyTheme != "dark"
        val night = prefs.keyTheme != "light"
        findViewById<View>(R.id.kb_day).visibility = if (day) View.VISIBLE else View.GONE
        findViewById<View>(R.id.kb_night).visibility = if (night) View.VISIBLE else View.GONE
        findViewById<View>(R.id.kb_dark_choice).visibility = if (night) View.VISIBLE else View.GONE
        for (label in listOf(R.id.kb_day_label, R.id.kb_night_label)) findViewById<View>(label).visibility = if (day && night) View.VISIBLE else View.GONE
        findViewById<LookPreview>(R.id.kb_night_look).look = prefs.keyDark
    }

    private fun spinner(id: Int, labels: Int, values: List<String>, current: String, set: (String) -> Unit) {
        findViewById<Spinner>(id).apply {
            // Android would put back the choice shown before a rotation or the dark theme, over one made on the keyboard since.
            isSaveEnabled = false
            adapter = ArrayAdapter.createFromResource(this@SettingsActivity, labels, R.layout.spinner_item)
            setSelection(values.indexOf(current).coerceAtLeast(0))
            onItemSelectedListener = object : AdapterView.OnItemSelectedListener {
                override fun onItemSelected(parent: AdapterView<*>?, view: View?, position: Int, rowId: Long) = set(values[position])
                override fun onNothingSelected(parent: AdapterView<*>?) {}
            }
        }
    }

    private fun check(id: Int, current: Boolean, set: (Boolean) -> Unit) {
        findViewById<CheckBox>(id).apply {
            isSaveEnabled = false
            isChecked = current
            setOnCheckedChangeListener { _, on -> set(on) }
        }
    }

    // --- Sync with Windows -------------------------------------------------------

    /** The text last put in the dictionary field, to tell the user's edits from a sync's. */
    private var dictionaryShown = ""
    private var syncing: Job? = null
    private var pendingPassphrase: String? = null

    private fun setUpSync() {
        findViewById<View>(R.id.sync_join).setOnClickListener { joinSync(null) }
        findViewById<EditText>(R.id.sync_pass).setOnEditorActionListener { _, _, _ -> joinSync(null); true }
        findViewById<View>(R.id.sync_now).setOnClickListener { syncNow(quiet = false) }
        findViewById<View>(R.id.sync_leave).setOnClickListener {
            Sync.leave(this)
            refreshSync()
        }
    }

    private fun refreshSync(running: Int = 0) {
        val on = Sync.isOn(this)
        findViewById<View>(R.id.sync_join_box).visibility = if (on) View.GONE else View.VISIBLE
        findViewById<View>(R.id.sync_on_box).visibility = if (on) View.VISIBLE else View.GONE
        val state = findViewById<TextView>(R.id.sync_state)
        val error = prefs.syncError
        state.setTextColor(getColor(if (running == 0 && error.isNotEmpty()) R.color.error else R.color.muted))
        state.text = when {
            running != 0 -> getString(running)
            error.isNotEmpty() -> syncError(error)
            !on -> getString(R.string.sync_off)
            prefs.syncLast == 0L -> getString(R.string.sync_never)
            else -> getString(
                R.string.sync_done,
                android.text.format.DateUtils.getRelativeTimeSpanString(prefs.syncLast, System.currentTimeMillis(), 60_000),
                prefs.syncDevices,
            )
        }
        if (!on) state.setTextColor(getColor(if (running == 0 && error.isNotEmpty()) R.color.error else R.color.muted))
        // A dictionary brought by the sync, unless the user is editing it.
        val field = findViewById<EditText>(R.id.dictionary)
        if (prefs.dictionary != dictionaryShown && field.text.toString() == dictionaryShown) {
            dictionaryShown = prefs.dictionary
            field.setText(dictionaryShown)
        }
    }

    private fun syncError(code: String): String {
        val id = resources.getIdentifier("sync_" + code.replace(':', '_').lowercase(), "string", packageName)
        return if (id != 0) getString(id) else getString(R.string.sync_e_other, code.removePrefix("E:"))
    }

    /** Signs in to Drive (a Google screen the first time), finds the Windows folder, checks the passphrase. */
    private fun joinSync(token: String?) {
        val pass = pendingPassphrase.takeIf { token != null } ?: findViewById<EditText>(R.id.sync_pass).text.toString()
        if (pass.length < 8) {
            prefs.syncError = "E:pass_short"
            refreshSync()
            return
        }
        syncing?.cancel()
        refreshSync(R.string.sync_joining)
        syncing = scope.launch {
            try {
                Sync.join(this@SettingsActivity, pass, token)
                pendingPassphrase = null
                findViewById<EditText>(R.id.sync_pass).setText("")
                prefs.syncError = ""
                refreshHome()
            } catch (e: Sync.NeedsConsent) {
                pendingPassphrase = pass
                startIntentSenderForResult(e.intent.intentSender, REQ_DRIVE_JOIN, null, 0, 0, 0)
            } catch (e: Sync.Failed) {
                prefs.syncError = e.code
            } catch (e: java.io.IOException) {
                prefs.syncError = "E:network"
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                android.util.Log.w("SpeakingToMe", "sync join failed", e)
                prefs.syncError = "E:" + e.javaClass.simpleName
            }
            refreshSync()
        }
    }

    private fun syncNow(quiet: Boolean) {
        if (syncing?.isActive == true) return
        if (!quiet) refreshSync(R.string.sync_running)
        syncing = scope.launch {
            try {
                Sync.now(this@SettingsActivity)
                refreshHome()
            } catch (e: Sync.NeedsConsent) {
                // In the background, no Google screen without a tap.
                if (!quiet) startIntentSenderForResult(e.intent.intentSender, REQ_DRIVE_SYNC, null, 0, 0, 0)
            } catch (_: Sync.Failed) {
            }
            refreshSync()
        }
    }

    // --- The clipboard of WinPaste ---------------------------------------------------

    private var clipsJob: Job? = null
    private var clipsPass: String? = null

    /** Only the dots change: for the keyboards, the field stays a password. */
    private fun setUpReveal(box: Int, field: Int) {
        findViewById<CheckBox>(box).setOnCheckedChangeListener { _, on ->
            findViewById<EditText>(field).apply {
                val at = selectionEnd
                transformationMethod = if (on) null else android.text.method.PasswordTransformationMethod.getInstance()
                setSelection(at.coerceIn(0, length()))
            }
        }
    }

    private fun setUpClips() {
        setUpReveal(R.id.clips_pass_show, R.id.clips_pass)
        setUpReveal(R.id.sync_pass_show, R.id.sync_pass)
        findViewById<CheckBox>(R.id.clips_send).apply {
            isChecked = prefs.clipsSend
            setOnCheckedChangeListener { _, on ->
                prefs.clipsSend = on
                findViewById<View>(R.id.clips_secret).apply { isEnabled = on; alpha = if (on) 1f else 0.45f }
            }
        }
        findViewById<CheckBox>(R.id.clips_secret).apply {
            isEnabled = prefs.clipsSend
            alpha = if (isEnabled) 1f else 0.45f
            isChecked = prefs.clipsSecret
            setOnCheckedChangeListener { _, on -> prefs.clipsSecret = on }
        }
        findViewById<View>(R.id.clips_join).setOnClickListener { joinClips(null) }
        findViewById<EditText>(R.id.clips_pass).setOnEditorActionListener { _, _, _ -> joinClips(null); true }
        findViewById<View>(R.id.clips_now).setOnClickListener { clips(R.string.clips_refreshing, REQ_DRIVE_CLIPS_NOW) { Clips.refresh(this) } }
        findViewById<View>(R.id.clips_leave).setOnClickListener {
            clipsJob?.cancel()
            clipsJob = scope.launch {
                Clips.leave(this@SettingsActivity)
                refreshClips()
            }
        }
    }

    private fun joinClips(token: String?) {
        val pass = clipsPass.takeIf { token != null } ?: findViewById<EditText>(R.id.clips_pass).text.toString()
        clipsPass = pass
        clips(R.string.clips_joining, REQ_DRIVE_CLIPS_JOIN) {
            if (pass.length < 8) throw Sync.Failed("E:pass_short")
            Clips.join(this, pass, token)
            clipsPass = null
            findViewById<EditText>(R.id.clips_pass).setText("")
            findViewById<CheckBox>(R.id.clips_pass_show).isChecked = false
            hideKeyboard()
        }
    }

    /** Runs one step and says how it went; a Google screen first when it has to be allowed. */
    private fun clips(doing: Int, request: Int, step: suspend () -> Unit) {
        clipsJob?.cancel()
        refreshClips(getString(doing))
        clipsJob = scope.launch {
            var error: String? = null
            try {
                step()
            } catch (e: Sync.NeedsConsent) {
                startIntentSenderForResult(e.intent.intentSender, request, null, 0, 0, 0)
            } catch (e: Sync.Failed) {
                error = clipsError(this@SettingsActivity, e.code)
            } catch (e: java.io.IOException) {
                error = getString(R.string.sync_e_network)
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                android.util.Log.w("SpeakingToMe", "clips failed: ${e.javaClass.simpleName}")
                error = clipsError(this@SettingsActivity, "E:" + e.javaClass.simpleName)
            }
            refreshClips(error, error != null)
        }
    }

    private fun refreshClips(message: String? = null, error: Boolean = false) {
        val on = Clips.isOn(this)
        findViewById<View>(R.id.clips_join_box).visibility = if (on) View.GONE else View.VISIBLE
        findViewById<View>(R.id.clips_on_box).visibility = if (on) View.VISIBLE else View.GONE
        val state = findViewById<TextView>(R.id.clips_state)
        state.setTextColor(getColor(if (error) R.color.error else R.color.muted))
        state.text = message
        state.visibility = if (message == null) View.GONE else View.VISIBLE
        if (message != null || !on) return
        scope.launch {
            val count = Clips.load(this@SettingsActivity)?.count()?.toInt() ?: return@launch
            if (prefs.clipsLast == 0L) return@launch
            state.text = getString(
                R.string.clips_state, count,
                android.text.format.DateUtils.getRelativeTimeSpanString(prefs.clipsLast, System.currentTimeMillis(), 60_000),
            )
            state.visibility = View.VISIBLE
        }
    }

    @Deprecated("The Activity result API needs androidx; this app uses the platform Activity.")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode == REQ_DRIVE_CLIPS_JOIN || requestCode == REQ_DRIVE_CLIPS_NOW) {
            if (resultCode != RESULT_OK) return refreshClips(getString(R.string.sync_e_drive_auth), true)
            val token = runCatching {
                com.google.android.gms.auth.api.identity.Identity.getAuthorizationClient(this).getAuthorizationResultFromIntent(data).accessToken
            }.getOrNull()
            if (requestCode == REQ_DRIVE_CLIPS_JOIN) joinClips(token ?: return) else findViewById<View>(R.id.clips_now).performClick()
            return
        }
        if (requestCode != REQ_DRIVE_JOIN && requestCode != REQ_DRIVE_SYNC) return
        if (resultCode != RESULT_OK) {
            prefs.syncError = "E:drive_auth"
            refreshSync()
            return
        }
        val token = runCatching {
            com.google.android.gms.auth.api.identity.Identity.getAuthorizationClient(this).getAuthorizationResultFromIntent(data).accessToken
        }.getOrNull()
        if (requestCode == REQ_DRIVE_JOIN) joinSync(token ?: return) else syncNow(quiet = false)
    }

    private companion object {
        /** The pages with the search above them. */
        val SEARCHED = setOf(R.id.nav_keyboard, R.id.nav_settings)
        /** Where the list of sections of a page is. */
        val HUBS = listOf(R.id.nav_keyboard to R.id.hub_keyboard, R.id.nav_dictionary to R.id.hub_dictionary, R.id.nav_settings to R.id.hub_settings)
        const val REQ_DRIVE_JOIN = 20
        const val REQ_DRIVE_SYNC = 21
        const val REQ_DRIVE_CLIPS_JOIN = 22
        const val REQ_DRIVE_CLIPS_NOW = 23
    }

    private fun dp(v: Int) = (v * resources.displayMetrics.density).toInt()
}
