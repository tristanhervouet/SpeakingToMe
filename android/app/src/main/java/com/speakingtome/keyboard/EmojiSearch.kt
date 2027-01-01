package com.speakingtome.keyboard

/** Finds emojis by their French or English name, in the list of Unicode (`emoji.txt`, made by tools/emoji). */
class EmojiSearch(list: Sequence<String>) {
    private class Entry(val emoji: String, /** The French and the English one. */ val names: List<List<String>>, val words: List<String>)

    private val entries = list.mapNotNull { line ->
        val c = line.split('\t')
        if (c.size < 5) return@mapNotNull null
        Entry(c[0], listOf(split(c[1]), split(c[3])), split(c[2]) + split(c[4]))
    }.toList()

    /** Every word must start one of an emoji's words; those whose name it is come first. */
    fun find(query: String): List<String> {
        val asked = split(query)
        if (asked.isEmpty()) return emptyList()
        return entries.mapNotNull { e ->
            if (!asked.all { a -> e.words.any { it.startsWith(a) } || e.names.any { n -> n.any { it.startsWith(a) } } }) return@mapNotNull null
            e.emoji to when {
                e.names.any { it == asked } -> 4
                e.names.any { n -> asked.all { it in n } } -> 3
                asked.all { it in e.words } -> 2
                e.names.any { n -> asked.all { a -> n.any { it.startsWith(a) } } } -> 1
                else -> 0
            }
        }.sortedByDescending { it.second }.map { it.first }
    }

    companion object {
        private val SPLIT = Regex("[^\\p{L}\\p{N}]+")

        private fun split(s: String) = SettingsSearch.plain(s).replace("œ", "oe").split(SPLIT).filter { it.isNotEmpty() }

        private val TONES = '\uDFFB'..'\uDFFF'
        private val TONE_LIST = listOf("") + TONES.map { "\uD83C$it" }

        /** This emoji in the six skin colours, the yellow one first. */
        fun tones(emoji: String): List<String> = TONE_LIST.map { tone(emoji, it) }

        /** The colour goes right after the first character, in place of the "drawn in colour" mark. */
        fun tone(emoji: String, tone: String): String {
            if (tone.isEmpty() || emoji.isEmpty()) return emoji
            val first = Character.charCount(emoji.codePointAt(0))
            return emoji.substring(0, first) + tone + emoji.substring(first).removePrefix("\uFE0F")
        }

        /** The skin colour in an emoji, or "". */
        fun toneOf(emoji: String): String = TONE_LIST.drop(1).firstOrNull { it in emoji }.orEmpty()
    }
}
