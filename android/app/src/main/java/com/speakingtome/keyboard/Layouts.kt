package com.speakingtome.keyboard

/** What a key does when it does not simply write its text. */
enum class KeyCode { TEXT, SHIFT, BACKSPACE, SYMBOLS, MORE_SYMBOLS, LETTERS, EMOJI, SPACE, ENTER }

/**
 * A key: what it writes, how wide it is (1 = a letter), and the variants of
 * a long press, the most useful first.
 */
data class Key(
    val text: String,
    val code: KeyCode = KeyCode.TEXT,
    val width: Float = 1f,
    val alternates: List<String> = emptyList(),
    /** Drawn as a function key (darker) rather than a letter. */
    val function: Boolean = code != KeyCode.TEXT && code != KeyCode.SPACE,
) {
    /** Shown in the corner: the digit a long press gives, without the row of digits. Accents are not shown. */
    val hint: String? get() = alternates.firstOrNull()?.takeIf { !function && it.length == 1 && it[0].isDigit() }
}

data class Row(val keys: List<Key>, /** Shorter than the others: the row of digits. */ val short: Boolean = false)

data class Layout(val rows: List<Row>) {
    /** The width of the widest row, in letters: every row is laid out on it. */
    val units: Float = rows.maxOf { r -> r.keys.sumOf { it.width.toDouble() } }.toFloat()
}

/** What the field expects, which changes the keys next to the space bar. */
enum class FieldKind { TEXT, EMAIL, URL, NUMBER, PHONE }

/** The key arrangements: plain data, without anything of Android. */
object Layouts {
    val NAMES = listOf("azerty", "qwerty", "qwertz")

    /** The arrangement people of this language are used to. */
    fun forLanguage(language: String): String = when (language) {
        "fr" -> "azerty"
        "de" -> "qwertz"
        else -> "qwerty"
    }

    /** The arrangement `step` places after this one among those kept, going round. */
    fun neighbour(kept: List<String>, current: String, step: Int): String =
        kept[Math.floorMod(kept.indexOf(current) + step, kept.size)]

    private val ACCENTS = mapOf(
        'a' to "àâæáäãåā", 'c' to "çćč", 'd' to "ď", 'e' to "éèêëęėē", 'g' to "ğ", 'i' to "îïíìįī",
        'l' to "ł", 'n' to "ñńň", 'o' to "ôœóòöõøō", 'r' to "ř", 's' to "ßśš", 't' to "ť",
        'u' to "ùûüúū", 'y' to "ÿý", 'z' to "žźż",
    )

    private val LETTERS = mapOf(
        "azerty" to listOf("azertyuiop", "qsdfghjklm", "wxcvbn'"),
        "qwerty" to listOf("qwertyuiop", "asdfghjkl", "zxcvbnm"),
        "qwertz" to listOf("qwertzuiopü", "asdfghjklöä", "yxcvbnm"),
    )

    /** The rows of letters, for the suggestions to know which keys touch. */
    fun lettersOf(name: String): List<String> = LETTERS[name] ?: LETTERS.getValue("qwerty")

    private const val DIGITS = "1234567890"

    /** Long presses of the digits: fractions and exponents are rare, the degree and currency less so. */
    private fun digits() = Row(DIGITS.map { Key(it.toString()) }, short = true)

    fun letters(name: String, numberRow: Boolean, kind: FieldKind = FieldKind.TEXT): Layout {
        val lines = LETTERS[name] ?: LETTERS.getValue("qwerty")
        val rows = mutableListOf<Row>()
        if (numberRow) rows += digits()
        lines.forEachIndexed { i, line ->
            val keys = line.mapIndexed { x, c ->
                val accents = ACCENTS[c].orEmpty().map { it.toString() }
                // Without the row of digits, they are a long press on the first line.
                val digit = if (i == 0 && !numberRow && x < DIGITS.length) listOf(DIGITS[x].toString()) else emptyList()
                val quote = if (c == '\'') listOf("’", "\"", "«", "»", "-") else emptyList()
                Key(c.toString(), alternates = digit + accents + quote)
            }
            rows += if (i < lines.lastIndex) Row(keys) else {
                val side = (lines.maxOf { it.length } - line.length) / 2f
                Row(listOf(Key("", KeyCode.SHIFT, side)) + keys + Key("", KeyCode.BACKSPACE, side))
            }
        }
        rows += bottom(Key("?123", KeyCode.SYMBOLS, 1.5f), kind, lines.maxOf { it.length })
        return Layout(rows)
    }

    /** The bottom row; the space bar takes what the others leave. */
    private fun bottom(mode: Key, kind: FieldKind, units: Int): Row {
        val left = when (kind) {
            FieldKind.EMAIL -> Key("@", function = true)
            FieldKind.URL -> Key("/", alternates = listOf(":", "-", "_"), function = true)
            else -> Key(",", alternates = listOf(";", ":", "!", "?"), function = true)
        }
        val period = when (kind) {
            FieldKind.EMAIL, FieldKind.URL -> Key(".", alternates = listOf(".com", ".fr", "-", "_"), function = true)
            else -> Key(".", alternates = listOf("?", "!", "…", ":", ";", "-"), function = true)
        }
        val keys = listOf(mode, left, Key("", KeyCode.EMOJI), Key(" ", KeyCode.SPACE), period, Key("", KeyCode.ENTER, 1.5f))
        val others = keys.filter { it.code != KeyCode.SPACE }.sumOf { it.width.toDouble() }.toFloat()
        return Row(keys.map { if (it.code == KeyCode.SPACE) it.copy(width = units - others) else it })
    }

    private fun row(chars: String, alternates: Map<Char, String> = emptyMap()) =
        chars.map { c -> Key(c.toString(), alternates = alternates[c].orEmpty().map { it.toString() }) }

    private fun side(text: String, code: KeyCode) = Key(text, code, 1.5f)

    fun symbols(kind: FieldKind = FieldKind.TEXT) = Layout(
        listOf(
            Row(row(DIGITS, mapOf('1' to "¹½¼", '2' to "²", '3' to "³¾", '0' to "°∅"))),
            Row(row("@#€_&-+()/", mapOf('€' to "$£¥៛¢", '-' to "–—·", '+' to "±", '(' to "[{<", ')' to "]}>"))),
            Row(
                listOf(side("=\\<", KeyCode.MORE_SYMBOLS)) +
                    row("*\"':;!?", mapOf('*' to "†★", '"' to "«»“”", '\'' to "’‘", '!' to "¡", '?' to "¿")) +
                    side("", KeyCode.BACKSPACE),
            ),
            bottom(Key("ABC", KeyCode.LETTERS, 1.5f), kind, 10),
        ),
    )

    fun moreSymbols(kind: FieldKind = FieldKind.TEXT) = Layout(
        listOf(
            Row(row("~`|•√π÷×§∆")),
            Row(row("$£¥៛^°={}\\", mapOf('=' to "≠≈∞", '°' to "′″"))),
            Row(listOf(side("?123", KeyCode.SYMBOLS)) + row("%©®™✓[]", mapOf('%' to "‰")) + side("", KeyCode.BACKSPACE)),
            bottom(Key("ABC", KeyCode.LETTERS, 1.5f), kind, 10),
        ),
    )

    /** Large keys, for the fields that only take a number or a phone number. */
    fun numbers(phone: Boolean): Layout {
        fun line(a: String, b: String, c: String, last: Key) = Row(listOf(Key(a), Key(b), Key(c), last))
        val end = if (phone) Key("+", function = true) else Key(",", function = true)
        return Layout(
            listOf(
                line("1", "2", "3", Key("", KeyCode.BACKSPACE)),
                line("4", "5", "6", Key("-", alternates = if (phone) emptyList() else listOf("+", "/", ":"), function = true)),
                line("7", "8", "9", if (phone) Key(" ", KeyCode.SPACE) else Key(".", function = true)),
                Row(listOf(if (phone) Key("*", function = true) else Key(" ", KeyCode.SPACE), Key("0"), if (phone) Key("#", alternates = listOf("+"), function = true) else end, Key("", KeyCode.ENTER))),
            ),
        )
    }
}

/** Small decisions of the typing, kept apart so they can be tested. */
object Typing {
    /** Two spaces after a word make a period. */
    fun periodForSpaces(before: String): Boolean =
        before.length >= 2 && before.last() == ' ' && before[before.length - 2].let { it.isLetterOrDigit() || it in ")»\"'’%" }

    /** The same for several words. */
    fun wordsLength(before: String, words: Int): Int {
        var left = before
        repeat(words) { left = left.dropLast(wordLength(left)) }
        return before.length - left.length
    }

    /** How many characters the word before the cursor takes, with the spaces after it. */
    fun wordLength(before: String): Int {
        var i = before.length
        while (i > 0 && before[i - 1].isWhitespace()) i--
        if (i > 0 && before[i - 1].isLetterOrDigit()) while (i > 0 && before[i - 1].isLetterOrDigit()) i--
        else while (i > 0 && !before[i - 1].isLetterOrDigit() && !before[i - 1].isWhitespace()) i--
        return before.length - i
    }
}
