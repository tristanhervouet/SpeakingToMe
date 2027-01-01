package com.speakingtome.keyboard

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LayoutsTest {
    private val all = listOf("azerty", "qwerty", "qwertz").flatMap { n ->
        FieldKind.entries.flatMap { k -> listOf(Layouts.letters(n, true, k), Layouts.letters(n, false, k)) }
    } + Layouts.symbols() + Layouts.moreSymbols() + Layouts.numbers(true) + Layouts.numbers(false)

    @Test
    fun everyLayoutCanDeleteAndEnter() {
        for (l in all) {
            val codes = l.rows.flatMap { it.keys }.map { it.code }
            for (c in listOf(KeyCode.BACKSPACE, KeyCode.ENTER, KeyCode.SPACE)) assertEquals("$c", 1, codes.count { it == c })
        }
    }

    @Test
    fun noKeyIsTooNarrowOrOutside() {
        for (l in all) for (r in l.rows) {
            assertTrue(r.keys.all { it.width >= 1f })
            assertTrue(r.keys.sumOf { it.width.toDouble() } <= l.units + 0.001)
        }
    }

    @Test
    fun everyLetterOnce() {
        for (n in listOf("azerty", "qwerty", "qwertz")) {
            val keys = Layouts.letters(n, true).rows.flatMap { it.keys }.map { it.text }
            for (c in 'a'..'z') assertEquals("$n $c", 1, keys.count { it == c.toString() })
        }
    }

    @Test
    fun frenchAccentsAndDigits() {
        fun e(numbers: Boolean) = Layouts.letters("azerty", numbers).rows.flatMap { it.keys }.first { it.text == "e" }.alternates
        assertEquals("é", e(true).first())
        assertEquals("3", e(false).first())
        assertTrue("é" in e(false))
        val o = Layouts.letters("azerty", true).rows.flatMap { it.keys }.first { it.text == "o" }
        assertTrue("œ" in o.alternates)
    }

    @Test
    fun onlyDigitsAreShownInTheCorner() {
        fun hints(numbers: Boolean) = Layouts.letters("azerty", numbers).rows.flatMap { it.keys }.mapNotNull { it.hint }
        assertEquals(emptyList<String>(), hints(true))
        assertEquals("1234567890".map { it.toString() }, hints(false))
    }

    @Test
    fun layoutOfTheLanguage() {
        assertEquals("azerty", Layouts.forLanguage("fr"))
        assertEquals("qwertz", Layouts.forLanguage("de"))
        assertEquals("qwerty", Layouts.forLanguage("en"))
    }

    @Test
    fun swipeGoesRoundTheLayoutsKept() {
        val kept = listOf("azerty", "qwerty")
        assertEquals("qwerty", Layouts.neighbour(kept, "azerty", 1))
        assertEquals("qwerty", Layouts.neighbour(kept, "azerty", -1))
        assertEquals("azerty", Layouts.neighbour(kept, "qwerty", 1))
        assertEquals("qwertz", Layouts.neighbour(Layouts.NAMES, "azerty", -1))
        assertEquals("azerty", Layouts.neighbour(listOf("azerty"), "azerty", 1))
    }

    @Test
    fun twoSpacesMakeAPeriod() {
        assertTrue(Typing.periodForSpaces("t "))
        assertFalse(Typing.periodForSpaces(". "))
        assertFalse(Typing.periodForSpaces("  "))
        assertFalse(Typing.periodForSpaces(" "))
    }

    @Test
    fun wordBeforeTheCursor() {
        assertEquals(5, Typing.wordLength("bonjour monde"))
        assertEquals(6, Typing.wordLength("bonjour monde "))
        assertEquals(3, Typing.wordLength("oui..."))
        assertEquals(0, Typing.wordLength(""))
        assertEquals(0, Typing.wordsLength("un deux trois", 0))
        assertEquals(10, Typing.wordsLength("un deux trois", 2))
        assertEquals(13, Typing.wordsLength("un deux trois", 9))
    }
}
