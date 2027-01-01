package com.speakingtome.keyboard

import android.content.Context
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder

/**
 * The GIFs of KLIPY (docs.klipy.com), with the key of the app. What is looked
 * for goes there, and nothing else: no identifier of the phone. As its rules
 * ask, the phone talks to KLIPY directly, and keeps no copy: the previews stay
 * in memory, the GIF sent is erased by `Shared`.
 */
object Gifs {
    private const val API = "https://api.klipy.com/api/v1"
    /** Of the whole app, given at build time; "" in a build without GIFs. */
    private const val KEY = BuildConfig.KLIPY_KEY
    val on get() = KEY.isNotEmpty()

    /** A GIF heavier than that would not get through most apps. */
    private const val MAX_BYTES = 15_000_000

    class Gif(val title: String, /** A small moving image. */ val preview: String, /** The GIF to send. */ val gif: String)

    class Page(val gifs: List<Gif>, val more: Boolean)

    /** `code`: "key", "limit", "network" or the number of the answer. */
    class Failed(val code: String) : Exception(code)

    /** What this looks for, or the GIFs of the moment. */
    fun find(query: String, page: Int, count: Int = 24): Page {
        val q = query.trim()
        val what = if (q.isEmpty()) "trending?" else "search?q=${enc(q)}&"
        return parse(String(get("$API/${enc(KEY)}/gifs/${what}page=$page&per_page=$count&content_filter=medium&format_filter=gif,webp", 3_000_000)))
    }

    /**
     * A few words of the sentence being written, to look for GIFs about it:
     * no number, no address, and none of the words that say nothing alone.
     */
    fun about(text: String): String {
        val sentence = text.split(Regex("[.!?…\\n]+(?=\\s|$)|\\n")).lastOrNull { it.isNotBlank() } ?: return ""
        return sentence.split(Regex("\\s+")).filter { w -> w.none { it.isDigit() || it == '@' || it == '/' || it == '_' } && '.' !in w.trim('.') }
            .flatMap { it.split(Regex("[^\\p{L}\\p{M}]+")) }
            .filter { it.length > 1 && it.lowercase() !in EMPTY }
            .take(4).joinToString(" ").lowercase()
    }

    private val EMPTY = (
        "je tu il elle on nous vous ils elles me te se moi toi lui le la les un une des du de qu que qui quoi dont et ou où mais donc ni car au aux en dans sur " +
            "sous avec pour par chez ce cet cette ces ça mon ma mes ton ta tes son sa ses notre votre nos vos leur leurs est es suis sont sommes êtes était " +
            "étais va vais vas ai as ont avons avez avoir être ne pas si là aussi comme quand puis alors " +
            "you he she it we they him her us them my your his its our their the an and or but so to of in at for with from by is are am was were be been do " +
            "does did have has had will would can could this that there here not if as just what when who don ll ve re"
        ).split(' ').toSet()

    fun parse(json: String): Page {
        val data = JSONObject(json).optJSONObject("data") ?: return Page(emptyList(), false)
        val list = data.optJSONArray("data") ?: return Page(emptyList(), false)
        val gifs = (0 until list.length()).mapNotNull { i ->
            val g = list.optJSONObject(i) ?: return@mapNotNull null
            // An advertisement has no file.
            val file = g.optJSONObject("file") ?: return@mapNotNull null
            fun url(kind: String, vararg sizes: String) = sizes.firstNotNullOfOrNull { s ->
                file.optJSONObject(s)?.optJSONObject(kind)?.optString("url")?.takeIf { it.startsWith("https://") }
            }
            val gif = url("gif", "md", "sm", "hd", "xs") ?: return@mapNotNull null
            Gif(g.optString("title"), url("webp", "sm", "xs") ?: url("gif", "sm", "xs") ?: gif, gif)
        }
        return Page(gifs, data.optBoolean("has_next"))
    }

    fun download(url: String): ByteArray = get(url, MAX_BYTES)

    private fun get(url: String, max: Int): ByteArray {
        val c = URL(url).openConnection() as HttpURLConnection
        try {
            c.connectTimeout = 10_000
            c.readTimeout = 20_000
            val code = c.responseCode
            if (code !in 200..299) throw Failed(when (code) { 401, 403 -> "key"; 429 -> "limit"; else -> "$code" })
            val out = ByteArrayOutputStream()
            c.inputStream.use { s ->
                val part = ByteArray(16_384)
                while (true) {
                    val n = s.read(part)
                    if (n < 0) break
                    out.write(part, 0, n)
                    if (out.size() > max) throw Failed("size")
                }
            }
            return out.toByteArray()
        } catch (e: IOException) {
            throw Failed("network")
        } finally {
            c.disconnect()
        }
    }

    private fun enc(s: String) = URLEncoder.encode(s, "UTF-8").replace("+", "%20")

    fun error(context: Context, code: String): String = when (code) {
        "key" -> context.getString(R.string.gif_e_key)
        "limit" -> context.getString(R.string.gif_e_limit)
        "network" -> context.getString(R.string.gif_e_network)
        else -> context.getString(R.string.gif_e_other, code)
    }
}
