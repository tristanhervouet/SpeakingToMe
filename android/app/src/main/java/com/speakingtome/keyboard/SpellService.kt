package com.speakingtome.keyboard

import android.provider.UserDictionary
import android.service.textservice.SpellCheckerService
import android.util.Log
import android.view.textservice.SentenceSuggestionsInfo
import android.view.textservice.SuggestionsInfo
import android.view.textservice.TextInfo
import com.speakingtome.core.CheckedWord
import com.speakingtome.core.WordEngine

/**
 * The spell checker of Android, in French and English at once. The one of the
 * phone follows the language of the system, whatever the keyboard: on a phone
 * in English, it underlines every French word. The user chooses this one in
 * the settings of Android. Nothing read here is kept or sent.
 */
class SpellService : SpellCheckerService() {
    private val prefs by lazy { Prefs(this) }
    private var own: WordEngine? = null

    override fun createSession(): Session = Reader()

    override fun onDestroy() {
        synchronized(this) {
            own?.close()
            own = null
        }
        super.onDestroy()
    }

    /** With the engine of the keyboard when it runs: the dictionaries are in memory once. */
    private fun check(text: String): List<CheckedWord> = synchronized(this) {
        try {
            Words.live?.let { e ->
                // It may be closed at this very moment: then ours answers.
                runCatching { e.check(text) }.getOrNull()?.let { found ->
                    own?.close()
                    own = null
                    return found
                }
            }
            (own ?: Words.load(prefs).also { own = it }).check(text)
        } catch (e: Exception) {
            Log.w("SpeakingToMe", "spelling not checked: ${e.javaClass.simpleName}")
            emptyList()
        }
    }

    private inner class Reader : Session() {
        /** The words added from the menu of a word underlined. */
        private var added = emptySet<String>()

        override fun onCreate() {
            added = runCatching {
                contentResolver.query(UserDictionary.Words.CONTENT_URI, arrayOf(UserDictionary.Words.WORD), null, null, null)?.use { c ->
                    buildSet { while (c.moveToNext()) c.getString(0)?.let { add(it.lowercase()) } }
                }
            }.getOrNull().orEmpty()
        }

        /** Every word is answered for: Android takes its line away from one put right. */
        override fun onGetSentenceSuggestionsMultiple(texts: Array<out TextInfo>, limit: Int): Array<SentenceSuggestionsInfo> =
            texts.map { info ->
                val text = info.text.orEmpty()
                val words = check(text)
                SentenceSuggestionsInfo(
                    words.map { w -> answer(text.substring(w.start.toInt(), (w.start + w.length).toInt()), w.instead, limit, info) }.toTypedArray(),
                    words.map { it.start.toInt() }.toIntArray(),
                    words.map { it.length.toInt() }.toIntArray(),
                )
            }.toTypedArray()

        override fun onGetSuggestions(info: TextInfo, limit: Int): SuggestionsInfo {
            val word = info.text.orEmpty()
            return answer(word, check(word).firstOrNull { it.instead.isNotEmpty() }?.instead.orEmpty(), limit, info)
        }

        private fun answer(word: String, instead: List<String>, limit: Int, info: TextInfo): SuggestionsInfo {
            val right = instead.isEmpty() || word.lowercase() in added
            return if (right) {
                SuggestionsInfo(SuggestionsInfo.RESULT_ATTR_IN_THE_DICTIONARY, null, info.cookie, info.sequence)
            } else {
                SuggestionsInfo(SuggestionsInfo.RESULT_ATTR_LOOKS_LIKE_TYPO or SuggestionsInfo.RESULT_ATTR_HAS_RECOMMENDED_SUGGESTIONS,
                    instead.take(limit.coerceAtLeast(1)).toTypedArray(), info.cookie, info.sequence)
            }
        }
    }
}
