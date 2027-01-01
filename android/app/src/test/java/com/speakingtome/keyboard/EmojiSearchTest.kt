package com.speakingtome.keyboard

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class EmojiSearchTest {
    private val search = File("src/main/assets/emoji.txt").useLines { EmojiSearch(it) }

    private fun first(query: String, n: Int = 8) = search.find(query).take(n)

    @Test
    fun `finds in French and in English, accents or not`() {
        for (q in listOf("gâteau", "gateau", "cake", "anniversaire")) assertTrue(q, "🎂" in search.find(q).take(12))
        for (q in listOf("coeur", "cœur rouge", "red heart")) assertTrue(q, "❤️" in search.find(q).take(20))
        assertEquals("🇫🇷", first("france", 1).single())
        assertTrue("🇰🇭" in first("cambodge"))
        assertTrue("👍" in first("pouce"))
        assertTrue("😂" in search.find("rire joie").take(8))
        assertTrue(search.find("xyzzy").isEmpty() && search.find("  ").isEmpty())
    }

    @Test
    fun `an exact name comes first`() {
        assertEquals("🐈", first("chat", 1).single())
        assertEquals("🐕", first("chien", 1).single())
    }

    @Test
    fun `skin colours`() {
        assertEquals(listOf("👍", "👍🏻", "👍🏼", "👍🏽", "👍🏾", "👍🏿"), EmojiSearch.tones("👍"))
        assertEquals("✌🏽", EmojiSearch.tones("✌️")[3])
        assertEquals("🕵🏽‍♀️", EmojiSearch.tones("🕵️‍♀️")[3])
        assertEquals("🏽", EmojiSearch.toneOf("👍🏽"))
        assertEquals("", EmojiSearch.toneOf("👍"))
    }
}
