package com.speakingtome.keyboard

import android.view.View
import android.view.ViewGroup
import android.widget.CheckBox
import android.widget.EditText
import android.widget.Spinner
import android.widget.TextView
import java.text.Normalizer

/** Finds a setting from a few words, in any order, without capitals or accents. */
object SettingsSearch {
    /** A setting: its name, the card it is in, and the words around it (explanations, choices, synonyms). */
    class Entry<T>(val title: String, val section: String, val target: T) {
        val around = StringBuilder()
    }

    fun plain(s: String): String =
        Normalizer.normalize(s.lowercase(), Normalizer.Form.NFD).filter { Character.getType(it) != Character.NON_SPACING_MARK.toInt() }.replace('’', '\'')

    /** Every word of the query must start a word of the setting; those found in its name come first. */
    fun <T> find(entries: List<Entry<T>>, query: String): List<Entry<T>> {
        val words = plain(query).split(SPLIT).filter { it.isNotEmpty() }
        if (words.isEmpty()) return emptyList()
        return entries.mapNotNull { e ->
            val title = plain(e.title).split(SPLIT)
            val own = title + plain(e.around.toString()).split(SPLIT)
            val all = own + plain(e.section).split(SPLIT)
            // The name of its card alone is not enough: the card itself is found by it.
            if (!words.all { w -> all.any { it.startsWith(w) } } || words.none { w -> own.any { it.startsWith(w) } }) return@mapNotNull null
            e to words.count { w -> title.any { it.startsWith(w) } }
        }.sortedByDescending { it.second }.map { it.first }
    }

    private val SPLIT = Regex("[^\\p{L}\\p{N}]+")

    /**
     * Reads the settings on some cards: a bold text, a box to tick or a button
     * is a setting; a plain text, or what the "i" says, explains the one before
     * it. What is hidden at the moment is left out. The `tag` of a view adds
     * synonyms. With `name`, the cards are those of a section, found by it too.
     */
    fun read(cards: List<View>, name: String = "", about: String = ""): List<Entry<View>> {
        val out = mutableListOf<Entry<View>>()
        if (name.isNotEmpty() && cards.isNotEmpty()) out += Entry(name, name, cards[0]).apply { around.append(about) }
        for (card in cards) {
            var section = name
            fun walk(v: View) {
                if (v.visibility != View.VISIBLE) return
                when {
                    v is Info -> out.lastOrNull()?.around?.append(' ')?.append(v.about)
                    v is EditText -> out.lastOrNull()?.around?.append(' ')?.append(v.hint ?: "")
                    v is Spinner -> v.adapter?.let { a -> for (n in 0 until a.count) out.lastOrNull()?.around?.append(' ')?.append(a.getItem(n)) }
                    v is TextView -> {
                        val text = v.text.toString()
                        val bold = v.typeface?.isBold == true || v.paint.isFakeBoldText
                        val named = v is CheckBox || (bold && !v.isClickable) || (v.isClickable && v.id != View.NO_ID)
                        if (text.isBlank()) return
                        if (named || section.isEmpty()) {
                            if (section.isEmpty()) section = text
                            out += Entry(text, section, v)
                        } else {
                            out.last().around.append(' ').append(text)
                        }
                        (v.tag as? String)?.let { out.last().around.append(' ').append(it) }
                    }
                    v is ViewGroup -> for (n in 0 until v.childCount) walk(v.getChildAt(n))
                }
            }
            walk(card)
        }
        return out
    }
}
