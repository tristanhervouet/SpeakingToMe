package com.speakingtome.keyboard

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class SettingsSearchTest {
    private fun e(title: String, section: String, around: String = "") = SettingsSearch.Entry(title, section, title).apply { this.around.append(around) }

    private val all = listOf(
        e("Clés API", "Clés API", "Chiffrées sur ce téléphone. Microsoft Azure"),
        e("Dictée hors ligne", "Dictée hors ligne", "Téléchargez les langues sur ce téléphone"),
        e("Vibrer à chaque touche", "Apparence et vibration"),
        e("Corriger les fautes de frappe à l'espace", "Suggestions et correction", "autocorrection orthographe"),
    )

    private fun find(q: String) = SettingsSearch.find(all, q).map { it.title }

    @Test
    fun withoutAccentsOrCapitals() {
        assertEquals(listOf("Clés API"), find("cles"))
        assertEquals(listOf("Clés API"), find("CLÉS  api "))
        assertEquals(listOf("Dictée hors ligne"), find("dictee"))
    }

    @Test
    fun wordsInAnyOrderAndInTheExplanations() {
        assertEquals(listOf("Vibrer à chaque touche"), find("touche vibr"))
        assertEquals(listOf("Corriger les fautes de frappe à l'espace"), find("ortho"))
        assertEquals(listOf("Clés API"), find("azure"))
        assertEquals(listOf("Corriger les fautes de frappe à l'espace"), find("suggestions frappe"))
        assertTrue(find("apparence").isEmpty())
        assertEquals(listOf("Corriger les fautes de frappe à l'espace"), find("l’espace"))
    }

    @Test
    fun theNameComesFirst() {
        val two = listOf(e("Bulle", "Bulle", "la langue au-dessus"), e("Langue", "Dictée"))
        assertEquals("Langue", SettingsSearch.find(two, "langue").first().title)
    }

    @Test
    fun nothingForNothing() {
        assertTrue(find("  ").isEmpty())
        assertTrue(find("zzz").isEmpty())
        assertTrue(find("igne").isEmpty()) // The start of a word, not its middle.
    }
}
