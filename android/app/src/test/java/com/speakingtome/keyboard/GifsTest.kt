package com.speakingtome.keyboard

import org.junit.Assert.assertEquals
import org.junit.Test

class GifsTest {
    private fun file(url: String) = """{"url": "$url", "width": 200, "height": 150, "size": 1000}"""

    // As in the demonstration app of KLIPY.
    @Test
    fun `reads what KLIPY answers`() {
        val p = Gifs.parse(
            """{"result": true, "data": {"has_next": true, "data": [
                {"slug": "a", "title": "Chat", "type": "gif", "file": {
                    "hd": {"gif": ${file("https://static.klipy.com/a-hd.gif")}},
                    "md": {"gif": ${file("https://static.klipy.com/a-md.gif")}},
                    "sm": {"gif": ${file("https://static.klipy.com/a-sm.gif")}, "webp": ${file("https://static.klipy.com/a-sm.webp")}}}},
                {"type": "ad", "width": 300, "height": 200, "content": "<html>"},
                {"slug": "b", "title": "Seul", "type": "gif", "file": {"hd": {"gif": ${file("https://static.klipy.com/b.gif")}}}},
                {"slug": "c", "title": "Non", "type": "gif", "file": {"md": {"gif": ${file("http://static.klipy.com/c.gif")}}}}
            ]}}""",
        )
        assertEquals(true, p.more)
        assertEquals(listOf("Chat", "Seul"), p.gifs.map { it.title })
        assertEquals("https://static.klipy.com/a-md.gif", p.gifs[0].gif)
        assertEquals("https://static.klipy.com/a-sm.webp", p.gifs[0].preview)
        assertEquals("https://static.klipy.com/b.gif", p.gifs[1].preview)
    }

    @Test
    fun `an unexpected answer gives nothing`() {
        assertEquals(0, Gifs.parse("""{"result": false}""").gifs.size)
        assertEquals(0, Gifs.parse("""{"result": true, "data": {"data": []}}""").gifs.size)
    }

    @Test
    fun `looks for what the sentence is about`() {
        assertEquals("viens rouler demain", Gifs.about("Salut ! Est-ce que tu viens rouler avec nous demain ?"))
        assertEquals("joyeux anniversaire espère bien", Gifs.about("Joyeux anniversaire à toi, j'espère que tu vas bien"))
        assertEquals("tired tonight", Gifs.about("I am so tired tonight"))
        assertEquals("", Gifs.about("  "))
        assertEquals("", Gifs.about("et toi ?"))
    }

    @Test
    fun `sends no number and no address`() {
        assertEquals("appelle", Gifs.about("Appelle-moi au 06 12 34 56 78"))
        assertEquals("écris", Gifs.about("écris à jean.dupont@exemple.fr https://exemple.fr/a?b=c"))
    }
}
