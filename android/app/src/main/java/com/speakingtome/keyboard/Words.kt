package com.speakingtome.keyboard

import android.content.Context
import android.util.Log
import com.speakingtome.core.WordEngine
import com.speakingtome.core.WordSuggestions
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File

/**
 * The words the keyboard proposes. Everything happens on the phone. What is
 * kept there: how often words are typed, and which follow which, never the
 * sentences; the settings can erase it.
 */
class Words(private val prefs: Prefs, private val scope: CoroutineScope) {
    private var engine: WordEngine? = null
    private var loading: Job? = null
    private var job: Job? = null
    private var layout = ""
    /** The dictation dictionary last given to the engine; null: nothing of the user's yet. */
    private var personal: String? = null
    @Volatile private var changed = false
    private val oneByOne = Dispatchers.Default.limitedParallelism(1)
    /** The last answer, used as it is when the space comes right after. */
    private var last: Pair<String, WordSuggestions>? = null

    /** Loads the dictionaries once, then keeps the user's words up to date. */
    fun prepare(arrangement: String) {
        if (loading?.isActive == true) return
        loading = scope.launch {
            withContext(oneByOne) {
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
                    if (personal == null || forgotten) {
                        forgotten = false
                        changed = false
                        e.loadHabits(habits(prefs), today())
                    }
                    if (prefs.dictionary != personal) {
                        personal = prefs.dictionary
                        e.setPersonal(own(prefs))
                    }
                    live = e
                }.onFailure { Log.w("SpeakingToMe", "suggestions not ready", it) }
            }
            last = null
        }
    }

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

    /** A word typed and kept, or the one written in its place; `before` is the text before it. */
    fun typed(before: String, word: String) = change { it.learn(before, word, 1f, today()) }

    /** A word touched in the bar, instead of what was typed. */
    fun chosen(before: String, typed: String, word: String) = change {
        // What was typed, kept as it is: a correction refused.
        if (word == typed) it.refuse(typed) else it.accept(typed)
        it.learn(before, word, 2f, today())
    }

    /** A correction undone: never done again. */
    fun undone(before: String, typed: String, written: String) = change {
        it.refuse(typed)
        it.learn(before, written, -1f, today())
        it.learn(before, typed, 2f, today())
    }

    /** One at a time, in order, without holding up the keys. */
    private fun change(what: (WordEngine) -> Unit) {
        val e = engine ?: return
        scope.launch(oneByOne) {
            if (e !== engine) return@launch
            runCatching { what(e) }.onFailure { Log.w("SpeakingToMe", "habit not kept: ${it.javaClass.simpleName}") }
            changed = true
        }
    }

    /** Writes the habits down, when the keyboard closes. */
    fun save() {
        val e = engine ?: return
        scope.launch(oneByOne) {
            if (!changed || forgotten || e !== engine) return@launch
            changed = false
            runCatching {
                val file = file(prefs.appContext)
                val part = File(file.path + ".part")
                part.writeText(e.saveHabits())
                part.renameTo(file)
            }.onFailure { Log.w("SpeakingToMe", "habits not saved: ${it.javaClass.simpleName}") }
        }
    }

    fun close() {
        job?.cancel()
        val e = engine
        engine = null
        live = null
        // Not while the dictionaries are being read.
        if (loading?.isActive != true) e?.close()
    }

    companion object {
        val LANGUAGES = listOf("fr", "en")

        /** Erased from the settings: the engine must forget too. */
        @Volatile private var forgotten = false

        private fun file(context: Context) = File(context.noBackupFilesDir, "habits.txt")
        /** The engine of the keyboard while it runs, which the spell checker shares. */
        @Volatile var live: WordEngine? = null
            private set

        /** One for the spell checker alone, when another keyboard is used. */
        fun load(prefs: Prefs) = WordEngine(LANGUAGES.map { l -> prefs.appContext.assets.open("$l.dict").use { it.readBytes() } }, Layouts.lettersOf(prefs.keyLayout)).apply {
            loadHabits(habits(prefs), today())
            setPersonal(own(prefs))
        }

        /** The words of the dictation dictionary. */
        private fun own(prefs: Prefs): List<String> = prefs.dictionary.lines().flatMap { line ->
            val text = if ("=>" in line) "" else line.substringAfter("->")
            text.split(' ', '\t').filter { w -> w.length >= 2 && w.all { it.isLetter() || it == '\'' || it == '-' } }
        }.distinct()

        /** What was kept last time; before 0.13, only a count of the unknown words. */
        private fun habits(prefs: Prefs): String {
            val file = file(prefs.appContext)
            if (file.exists()) return file.readText()
            val old = runCatching { JSONObject(prefs.typedWords) }.getOrDefault(JSONObject())
            return old.keys().asSequence().joinToString("\n") { "w\t$it\t${old.optInt(it)}\t${today()}\t${if (old.optInt(it) >= 2) 1 else 0}" }
        }

        private fun today() = (System.currentTimeMillis() / 86_400_000).toUInt()

        fun forget(prefs: Prefs) {
            forgotten = true
            prefs.typedWords = "{}"
            file(prefs.appContext).delete()
        }
    }
}
