package com.speakingtome.keyboard

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.ImageDecoder
import android.graphics.drawable.AnimatedImageDrawable
import android.graphics.drawable.ColorDrawable
import android.util.LruCache
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.AbsListView
import android.widget.BaseAdapter
import android.widget.FrameLayout
import android.widget.GridView
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.nio.ByteBuffer

/** The GIFs of the moment, or those looked for. A tap sends one. */
@SuppressLint("ViewConstructor")
class GifPanel(
    context: Context,
    private val scope: CoroutineScope,
    private val onPick: (Gifs.Gif) -> Unit,
    private val onSearch: (Boolean) -> Unit,
    onLetters: () -> Unit,
    onEmojis: () -> Unit,
) : LinearLayout(context), Finder {
    private val dp = resources.displayMetrics.density
    private fun px(v: Int) = (v * dp).toInt()
    private val fg = context.getColor(R.color.key_text)
    private val muted = context.getColor(R.color.muted)

    override val above = 176
    override var query = ""
        set(v) {
            if (field == v) return
            field = v
            find.show(v, searching)
            // Each answer counts in the limit of the key: wait for the end of the word.
            load(if (v.isEmpty()) 0 else 600)
        }
    override var searching = false
        set(v) {
            field = v
            // While the keys are there, this puts them away: the GIFs found stay.
            letters.text = if (v) "" else "ABC"
            letters.foreground = if (v) context.getDrawable(R.drawable.ic_keys_down)!!.mutate().apply { setTint(fg) } else null
            letters.contentDescription = context.getString(if (v) R.string.gif_see else R.string.gif_letters)
            emojis.visibility = if (v) GONE else VISIBLE
            find.show(query, v)
        }

    private val note = TextView(context)
    private val empty = TextView(context)
    private val grid = GridView(context)
    private val find = FindField(context, HINT, { if (!searching) onSearch(true) }, {
        if (query.isEmpty()) onSearch(false) else query = ""
    })
    private val letters = button("ABC") { if (searching) onSearch(false) else onLetters() }
    private val emojis = button("😀") { onEmojis() }

    private var gifs = emptyList<Gifs.Gif>()
    private var page = 0
    private var more = false
    private var job: Job? = null
    /** What is shown was asked with this. */
    private var shown: String? = null

    @OptIn(ExperimentalCoroutinesApi::class)
    private val loading = Dispatchers.IO.limitedParallelism(4)
    /** The previews, in memory only. */
    private val previews = object : LruCache<String, ByteArray>(12_000_000) {
        override fun sizeOf(key: String, value: ByteArray) = value.size
    }

    private fun button(text: String, what: () -> Unit) = TextView(context).apply {
        this.text = text
        textSize = 15f
        setTextColor(fg)
        gravity = Gravity.CENTER
        setBackgroundResource(R.drawable.bar_button)
        foregroundGravity = Gravity.CENTER
        setOnClickListener { what() }
    }

    private inner class Cell : FrameLayout(context) {
        private val image = ImageView(context).apply { scaleType = ImageView.ScaleType.CENTER_CROP; clipToOutline = true; setBackgroundResource(R.drawable.key_bg) }
        private var url = ""
        private var job: Job? = null

        init {
            setPadding(px(2), px(2), px(2), px(2))
            addView(image, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT))
        }

        fun show(g: Gifs.Gif) {
            image.contentDescription = g.title.ifEmpty { "GIF" }
            if (url == g.preview && image.drawable != null) return
            url = g.preview
            image.setImageDrawable(null)
            job?.cancel()
            job = scope.launch {
                val d = withContext(loading) {
                    runCatching {
                        val data = previews.get(g.preview) ?: Gifs.download(g.preview).also { previews.put(g.preview, it) }
                        ImageDecoder.decodeDrawable(ImageDecoder.createSource(ByteBuffer.wrap(data)))
                    }.getOrNull()
                }
                if (url != g.preview || !isAttachedToWindow) return@launch
                image.setImageDrawable(d)
                (d as? AnimatedImageDrawable)?.start()
            }
        }
    }

    private val adapter = object : BaseAdapter() {
        override fun getCount() = gifs.size
        override fun getItem(i: Int) = gifs[i]
        override fun getItemId(i: Int) = i.toLong()
        override fun getView(i: Int, old: View?, parent: ViewGroup): View =
            (old as? Cell ?: Cell().apply { layoutParams = AbsListView.LayoutParams(AbsListView.LayoutParams.MATCH_PARENT, px(ROW)) }).apply { show(gifs[i]) }
    }

    init {
        orientation = VERTICAL
        for (t in listOf(note, empty)) t.apply {
            textSize = 13f
            setTextColor(muted)
            typeface = resources.getFont(R.font.jakarta)
            gravity = Gravity.CENTER
            setPadding(px(16), px(6), px(16), px(6))
        }
        note.visibility = GONE
        val top = LinearLayout(context).apply { setPadding(px(3), px(3), px(3), px(3)) }
        top.addView(letters, LayoutParams(px(52), LayoutParams.MATCH_PARENT))
        top.addView(find, LayoutParams(0, LayoutParams.MATCH_PARENT, 1f).apply { marginStart = px(4); marginEnd = px(4) })
        top.addView(emojis, LayoutParams(px(52), LayoutParams.MATCH_PARENT))
        addView(top, LayoutParams(LayoutParams.MATCH_PARENT, px(TOP)))
        addView(note, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))
        grid.numColumns = if (resources.configuration.screenWidthDp > 560) 5 else 3
        grid.selector = ColorDrawable(0)
        grid.adapter = adapter
        grid.setOnItemClickListener { _, _, i, _ -> gifs.getOrNull(i)?.let(onPick) }
        grid.setOnScrollListener(object : AbsListView.OnScrollListener {
            override fun onScrollStateChanged(v: AbsListView?, state: Int) {}
            override fun onScroll(v: AbsListView?, first: Int, visible: Int, total: Int) {
                if (more && total > 0 && first + visible >= total - 3 && job?.isActive != true) load(0, next = true)
            }
        })
        val middle = FrameLayout(context)
        middle.addView(grid, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT))
        middle.addView(empty, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT))
        addView(middle, LayoutParams(LayoutParams.MATCH_PARENT, 0, 1f))
    }

    /** Looked for without being asked: replaced by the GIFs of the moment when nothing is found. */
    private var guess = ""

    /** Opens on what the text being written is about, or on the GIFs of the moment. */
    fun open(about: String) {
        guess = about
        query = about
        if (shown != about || gifs.isEmpty()) load(0)
    }

    /** No image moves while the panel is hidden. */
    fun close() {
        job?.cancel()
        gifs = emptyList()
        shown = null
        query = ""
        job?.cancel()
        adapter.notifyDataSetChanged()
        note(null)
    }

    fun note(text: String?) {
        note.text = text
        note.visibility = if (text.isNullOrEmpty()) GONE else VISIBLE
    }

    private fun load(wait: Long, next: Boolean = false) {
        job?.cancel()
        val asked = query
        if (asked.trim().length == 1) return
        job = scope.launch {
            delay(wait)
            if (!next) {
                gifs = emptyList()
                adapter.notifyDataSetChanged()
                say(context.getString(R.string.clips_loading))
            }
            try {
                val number = if (next) page + 1 else 1
                val p = withContext(Dispatchers.IO) { Gifs.find(asked, number) }
                if (p.gifs.isEmpty() && !next && asked.isNotEmpty() && asked == guess) {
                    query = "" // Loads those of the moment.
                    return@launch
                }
                page = number
                more = p.more && p.gifs.isNotEmpty()
                gifs = if (next) gifs + p.gifs else p.gifs
                shown = asked
                // Given again, the grid starts at its first row; told of a change, it keeps its place.
                if (next) adapter.notifyDataSetChanged() else grid.adapter = adapter
                say(if (gifs.isEmpty()) context.getString(R.string.gif_none) else null)
            } catch (e: Gifs.Failed) {
                more = false
                if (!next) say(Gifs.error(context, e.code))
            } catch (e: org.json.JSONException) {
                more = false
                if (!next) say(Gifs.error(context, "format"))
            }
        }
    }

    private fun say(text: String?) {
        empty.text = text
        empty.visibility = if (text == null) GONE else VISIBLE
    }

    companion object {
        private const val TOP = 40
        private const val ROW = 104
        /** The search and three rows, in dp. */
        const val FULL_DP = TOP + 3 * ROW + 2

        /** The words KLIPY asks for, in every language. */
        private const val HINT = "Search KLIPY"
    }
}
