package com.speakingtome.keyboard

import android.util.Log
import com.speakingtome.core.WordEngine
import com.speakingtome.core.WordSuggestions
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject

/**
 * The words the keyboard proposes. Everything happens on the phone; the only
 * thing kept is the list of unknown words typed several times (names, slang),
 * which the settings can erase.
 */
class Words(private val prefs: Prefs, private val scope: CoroutineScope) {
    private var engine: WordEngine? = null
    private var loading: Job? = null
    private var job: Job? = null
    private var layout = ""
    /** What the personal words were made from, to rebuild them only when it changes. */
    private var personal = ""
    /** The last answer, used as it is when the space comes right after. */
    private var last: Pair<String, WordSuggestions>? = null

    /** Loads the dictionaries once, then keeps the user's words up to date. */
    fun prepare(arrangement: String) {
        if (loading?.isActive == true) return
        loading = scope.launch {
            withContext(Dispatchers.Default) {
                runCatching {
                    if (engine == null) {
                        val t = System.currentTimeMillis()
                        val files = LANGUAGES.map { l -> prefs.appContext.assets.open("$l.dict").use { it.readBytes() } }
                        layout = arrangement
                        engine = WordEngine(files, Layouts.lettersOf(arrangement))
                        Log.i("SpeakingToMe", "dictionaries ready in ${System.currentTimeMillis() - t} ms")
                    }
                    val e = engine!!
                    if (layout != arrangement) {
                        layout = arrangement
                        e.setRows(Layouts.lettersOf(arrangement))
                    }
                    val source = prefs.dictionary + prefs.typedWords
                    if (source != personal) {
                        personal = source
                        e.setPersonal(own())
                    }
                }.onFailure { Log.w("SpeakingToMe", "suggestions not ready", it) }
            }
            last = null
        }
    }

    /** The words of the dictation dictionary, and those typed often enough. */
    private fun own(): List<String> {
        val written = prefs.dictionary.lines().flatMap { line ->
            val text = if ("=>" in line) "" else line.substringAfter("->")
            text.split(' ', '\t').filter { w -> w.length >= 2 && w.all { it.isLetter() || it == '\'' || it == '-' } }
        }
        return (written + typed().filter { it.value >= KNOWN_AFTER }.keys).distinct()
    }

    private fun typed(): Map<String, Int> = runCatching {
        val o = JSONObject(prefs.typedWords)
        o.keys().asSequence().associateWith { o.optInt(it) }
    }.getOrDefault(emptyMap())

    /** Answers on the main thread, unless a newer question replaces this one. */
    fun ask(before: String, answer: (WordSuggestions) -> Unit) {
        val e = engine ?: return
        last?.takeIf { it.first == before }?.let { return answer(it.second) }
        job?.cancel()
        job = scope.launch {
            val r = withContext(Dispatchers.Default) { runCatching { e.suggest(before) }.getOrNull() } ?: return@launch
            last = before to r
            answer(r)
        }
    }

    /** The answer now: for the space, which cannot wait. */
    fun now(before: String): WordSuggestions? =
        last?.takeIf { it.first == before }?.second ?: runCatching { engine?.suggest(before) }.getOrNull()

    /** An unknown word typed and kept; `sure`: the user insisted on it. */
    fun learn(word: String, sure: Boolean) {
        val e = engine ?: return
        if (word.length < 3 || word.length > 30 || word.any { !it.isLetter() && it != '\'' && it != '-' } || e.knows(word)) return
        val all = typed().toMutableMap()
        all[word] = if (sure) maxOf(KNOWN_AFTER, (all[word] ?: 0) + 1) else (all[word] ?: 0) + 1
        // The rare ones go first when there are too many.
        val keep = if (all.size > MOST) all.entries.sortedByDescending { it.value }.take(MOST - 200).associate { it.toPair() } + (word to all.getValue(word)) else all
        prefs.typedWords = JSONObject(keep).toString()
        if (all.getValue(word) >= KNOWN_AFTER) prepare(layout)
    }

    fun close() {
        job?.cancel()
        val e = engine
        engine = null
        // Not while the dictionaries are being read.
        if (loading?.isActive != true) e?.close()
    }

    companion object {
        val LANGUAGES = listOf("fr", "en")
        private const val KNOWN_AFTER = 2
        private const val MOST = 2000
    }
}
