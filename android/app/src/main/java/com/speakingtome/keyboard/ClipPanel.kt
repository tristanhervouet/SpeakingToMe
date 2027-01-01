package com.speakingtome.keyboard

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Typeface
import android.text.SpannableStringBuilder
import android.text.TextUtils
import android.text.style.ForegroundColorSpan
import android.text.style.StyleSpan
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.widget.AbsListView
import android.widget.BaseAdapter
import android.widget.GridView
import android.widget.FrameLayout
import android.widget.HorizontalScrollView
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import com.speakingtome.core.ClipBook
import com.speakingtome.core.ClipLine

/**
 * The history of WinPaste in place of the keys: recent, pinned, folders, in
 * blocks. A tap writes the text or the image in the field; each block can also be opened
 * in full, and has a menu with the actions of the Windows app.
 * While searching, it stands above the keys, which then write in its query.
 */
@SuppressLint("ViewConstructor", "ClickableViewAccessibility")
class ClipPanel(
    context: Context,
    private val onPick: (ClipLine) -> Unit,
    /** Fetches an image: small for a block, or large (`asked`). Nothing when it cannot be had. */
    private val onImage: (c: ClipLine, asked: Boolean, show: (Bitmap?) -> Unit) -> Unit,
    private val onAction: (Do, ClipLine) -> Unit,
    private val onFile: (ClipLine, String?) -> Unit,
    private val onSearch: (Boolean) -> Unit,
    onLetters: () -> Unit,
    onBackspace: (View, MotionEvent) -> Unit,
) : LinearLayout(context), Finder {
    /** What is done outside the panel. */
    enum class Do { COPY, SHARE, PIN, EDIT, DELETE }

    private val dp = resources.displayMetrics.density
    private fun px(v: Int) = (v * dp).toInt()

    private var book: ClipBook? = null
    private var scope = "recent"
    private var lines = emptyList<ClipLine>()

    override val above = 176
    override var query = ""
        set(v) {
            if (field == v) return
            field = v
            update()
        }
    /** Above the keys, with only the query and what it finds. */
    override var searching = false
        set(v) {
            field = v
            page(null)
            // While the keys are there, this puts them away: what was found stays.
            letters.text = if (v) "" else "ABC"
            letters.foreground = if (v) context.getDrawable(R.drawable.ic_keys_down)!!.mutate().apply { setTint(fg) } else null
            letters.contentDescription = context.getString(if (v) R.string.clips_see else R.string.gif_letters)
            erase.visibility = if (v) GONE else VISIBLE
            update()
        }

    private val fg = context.getColor(R.color.key_text)
    private val muted = context.getColor(R.color.muted)
    private val font = resources.getFont(R.font.jakarta)
    private val tabs = LinearLayout(context)
    private val tabsBox = HorizontalScrollView(context).apply { isHorizontalScrollBarEnabled = false }
    private val note = label(12.5f, muted).apply { setPadding(px(12), px(2), px(12), px(4)); visibility = GONE }
    private val empty = label(14f, muted).apply { gravity = Gravity.CENTER; setPadding(px(24), 0, px(24), 0) }
    private val list = GridView(context)
    private val middle = FrameLayout(context)
    private val bar = LinearLayout(context)
    /** A text in full, its menu or the folders, in place of the blocks. */
    private val page = LinearLayout(context).apply { orientation = VERTICAL; visibility = GONE }
    private val find = FindField(context, context.getString(R.string.clips_search), { if (!searching) onSearch(true) }, {
        if (query.isEmpty()) onSearch(false) else query = ""
    })
    private val letters = label(15f, fg)
    private val erase = ImageView(context)

    private fun label(size: Float, color: Int) = TextView(context).apply {
        textSize = size
        setTextColor(color)
        typeface = font
    }

    private val wide get() = resources.configuration.screenWidthDp > 560

    /** A block: the beginning of the text, and on its right the menu and the way to read it all. */
    private inner class Block : FrameLayout(context) {
        private var line: ClipLine? = null
        private val words = label(13f, fg).apply { ellipsize = TextUtils.TruncateAt.END; setPadding(px(10), px(7), 0, px(7)) }
        private val image = ImageView(context).apply { scaleType = ImageView.ScaleType.CENTER_CROP }

        init {
            setPadding(px(3), px(3), px(3), px(3))
            addView(FrameLayout(context).apply {
                setBackgroundResource(R.drawable.key_bg)
                clipToOutline = true
                addView(image, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT).apply { marginEnd = px(32) })
                addView(words, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT).apply { marginEnd = px(32) })
                addView(icon(R.drawable.ic_more, R.string.clips_menu) { menu(it) }, LayoutParams(px(34), LayoutParams.MATCH_PARENT, Gravity.END).apply { bottomMargin = px(if (searching) 28 else 42) })
                addView(icon(R.drawable.ic_expand, R.string.clips_open) { read(it) }, LayoutParams(px(34), px(if (searching) 28 else 42), Gravity.END or Gravity.BOTTOM))
            }, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT))
        }

        private fun icon(image: Int, name: Int, what: (ClipLine) -> Unit) = ImageView(context).apply {
            setImageResource(image)
            setColorFilter(muted)
            scaleType = ImageView.ScaleType.CENTER
            contentDescription = context.getString(name)
            setOnClickListener { line?.let(what) }
            // Otherwise the grid no longer sees the taps on the rest of the block.
            isFocusable = false
        }

        fun show(c: ClipLine, height: Int) {
            val same = line?.id == c.id
            line = c
            if (!same || c.image == null) image.setImageDrawable(null)
            if (c.image != null && image.drawable == null) onImage(c, false) { b ->
                if (line?.id == c.id && b != null) {
                    image.setImageBitmap(b)
                    caption(c, height, true)
                }
            }
            caption(c, height, image.drawable != null)
        }

        /** Over an image, only its title, and the pin. */
        private fun caption(c: ClipLine, height: Int, drawn: Boolean) {
            contentDescription = if (c.image != null) name(c) else null
            val over = drawn && (c.title.isNotEmpty() || (c.pinned && scope != "pinned"))
            words.visibility = if (drawn && !over) INVISIBLE else VISIBLE
            words.setBackgroundColor(if (over) 0x99000000.toInt() else 0)
            words.setTextColor(if (over) 0xFFFFFFFF.toInt() else fg)
            words.layoutParams = (words.layoutParams as LayoutParams).apply { this.height = if (over) LayoutParams.WRAP_CONTENT else LayoutParams.MATCH_PARENT; gravity = Gravity.BOTTOM }
            words.maxLines = if (over) 1 else ((height - px(20)) / words.lineHeight).coerceAtLeast(1)
            words.text = SpannableStringBuilder().apply {
                if (c.pinned && scope != "pinned") append("📌 ")
                if (c.title.isNotEmpty()) {
                    val from = length
                    append(c.title)
                    setSpan(StyleSpan(Typeface.BOLD), from, length, 0)
                    if (drawn) return@apply
                    append("\n")
                }
                if (drawn) return@apply
                val from = length
                append(brief(c))
                if (c.title.isNotEmpty()) setSpan(ForegroundColorSpan(muted), from, length, 0)
            }
        }
    }

    /** One line after the other, without the blank ones. */
    private fun brief(c: ClipLine) = if (c.image != null) context.getString(R.string.clips_image, c.size) else c.start.lines().map { it.trim() }.filter { it.isNotEmpty() }.joinToString("\n")

    private val adapter = object : BaseAdapter() {
        override fun getCount() = lines.size
        override fun getItem(i: Int) = lines[i]
        override fun getItemId(i: Int) = i.toLong()
        // Less high above the keys, where there is little room.
        override fun getItemViewType(i: Int) = if (searching) 1 else 0
        override fun getViewTypeCount() = 2
        override fun getView(i: Int, old: View?, parent: ViewGroup): View {
            val height = px(if (searching) 64 else 92)
            return (old as? Block ?: Block().apply { layoutParams = AbsListView.LayoutParams(AbsListView.LayoutParams.MATCH_PARENT, height) }).apply { show(lines[i], height) }
        }
    }

    init {
        orientation = VERTICAL
        // The same bar as that of the GIFs.
        bar.setPadding(px(3), px(3), px(3), px(3))
        bar.addView(letters.apply {
            text = "ABC"
            gravity = Gravity.CENTER
            foregroundGravity = Gravity.CENTER
            contentDescription = context.getString(R.string.gif_letters)
            setBackgroundResource(R.drawable.bar_button)
            setOnClickListener { if (searching) onSearch(false) else onLetters() }
        }, LayoutParams(px(52), LayoutParams.MATCH_PARENT))
        bar.addView(find, LayoutParams(0, LayoutParams.MATCH_PARENT, 1f).apply { marginStart = px(4); marginEnd = px(4) })
        bar.addView(erase.apply {
            setImageResource(R.drawable.ic_key_backspace)
            setColorFilter(fg)
            scaleType = ImageView.ScaleType.CENTER
            contentDescription = context.getString(R.string.key_backspace)
            setBackgroundResource(R.drawable.bar_button)
            setOnTouchListener { v, e -> onBackspace(v, e); true }
        }, LayoutParams(px(52), LayoutParams.MATCH_PARENT))
        addView(bar, LayoutParams(LayoutParams.MATCH_PARENT, px(40)))
        tabs.setPadding(px(3), px(4), px(3), px(4))
        tabsBox.addView(tabs)
        addView(tabsBox, LayoutParams(LayoutParams.MATCH_PARENT, px(42)))
        addView(note, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))
        list.adapter = adapter
        list.numColumns = if (wide) 3 else 2
        list.selector = android.graphics.drawable.ColorDrawable(0)
        list.setOnItemClickListener { _, _, i, _ -> lines.getOrNull(i)?.let(onPick) }
        list.setOnItemLongClickListener { _, _, i, _ -> lines.getOrNull(i)?.let(::read); true }
        middle.apply {
            addView(list, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT))
            addView(empty, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT))
        }
        addView(middle, LayoutParams(LayoutParams.MATCH_PARENT, 0, 1f))

        addView(page, LayoutParams(LayoutParams.MATCH_PARENT, 0, 1f))
    }

    // --- In place of the blocks ------------------------------------------------

    /** Shows a page with its title and a way back, or the blocks again (null). */
    private fun page(title: String?, content: View? = null, vararg buttons: View) {
        page.removeAllViews()
        val on = title != null
        page.visibility = if (on) VISIBLE else GONE
        for (v in listOf(middle, bar)) v.visibility = if (on) GONE else VISIBLE
        tabsBox.visibility = if (on || searching) GONE else VISIBLE
        note.visibility = if (on || note.text.isNullOrEmpty()) GONE else VISIBLE
        if (title == null) return
        val head = LinearLayout(context).apply { setPadding(px(3), px(4), px(3), px(4)) }
        head.addView(button("‹", 20f) { page(null) }.apply { contentDescription = context.getString(R.string.clips_back) }, LayoutParams(px(46), LayoutParams.MATCH_PARENT))
        head.addView(label(14f, fg).apply {
            text = title
            typeface = Typeface.create(font, 600, false)
            gravity = Gravity.CENTER_VERTICAL
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
            setPadding(px(10), 0, px(8), 0)
        }, LayoutParams(0, LayoutParams.MATCH_PARENT, 1f))
        for (b in buttons) head.addView(b, LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.MATCH_PARENT).apply { marginStart = px(6) })
        page.addView(head, LayoutParams(LayoutParams.MATCH_PARENT, px(46)))
        page.addView(ScrollView(context).apply { addView(content) }, LayoutParams(LayoutParams.MATCH_PARENT, 0, 1f))
    }

    private fun button(text: String, size: Float = 14f, strong: Boolean = false, what: () -> Unit) = label(size, if (strong) context.getColor(R.color.accent_fg) else fg).apply {
        this.text = text
        gravity = Gravity.CENTER
        minWidth = px(44)
        setPadding(px(12), 0, px(12), 0)
        setBackgroundResource(if (strong) R.drawable.tab_on else R.drawable.bar_button)
        setOnClickListener { what() }
    }

    /** Above the keys there is no room for a page: the panel takes their place first, with what was found. */
    private fun makeRoom() {
        if (searching) onSearch(false)
    }

    private fun name(c: ClipLine) = c.title.ifEmpty { brief(c).lineSequence().firstOrNull().orEmpty() }

    /** The text in full. */
    private fun read(c: ClipLine) {
        makeRoom()
        if (c.image != null) return look(c)
        val text = book?.text(c.id) ?: return
        val view = label(15f, fg).apply {
            setPadding(px(12), px(8), px(12), px(12))
            setBackgroundResource(R.drawable.key_bg)
            this.text = if (text.length > READ_MAX) text.take(READ_MAX) + "…" else text
        }
        page(c.title.ifEmpty { context.resources.getQuantityString(R.plurals.clips_letters, text.length, text.length) }, view,
            button("⋮", 18f) { menu(c) }.apply { contentDescription = context.getString(R.string.clips_menu) },
            button(context.getString(R.string.clips_paste), strong = true) { onPick(c) })
    }

    /** The image in full. */
    private fun look(c: ClipLine) {
        val box = FrameLayout(context)
        val wait = label(14f, muted).apply { setPadding(px(12), px(12), px(12), 0); setText(R.string.clips_loading) }
        box.addView(wait)
        page(name(c), box,
            button("⋮", 18f) { menu(c) }.apply { contentDescription = context.getString(R.string.clips_menu) },
            button(context.getString(R.string.clips_paste), strong = true) { onPick(c) })
        onImage(c, true) { b ->
            if (b == null) return@onImage wait.setText(R.string.clips_e_no_image)
            box.removeAllViews()
            box.addView(ImageView(context).apply {
                setImageBitmap(b)
                adjustViewBounds = true
                contentDescription = name(c)
            }, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.WRAP_CONTENT))
        }
    }

    private fun menu(c: ClipLine) {
        makeRoom()
        val done = { what: Do -> { page(null); onAction(what, c) } }
        rows(name(c), listOf(
            context.getString(R.string.clips_open) to { read(c) },
            context.getString(R.string.clips_copy) to done(Do.COPY),
            context.getString(R.string.clips_share) to done(Do.SHARE),
            context.getString(if (c.pinned) R.string.clips_unpin else R.string.clips_pin) to done(Do.PIN),
            context.getString(R.string.clips_file) to { folders(c) },
            context.getString(R.string.clips_edit) to done(Do.EDIT),
            context.getString(R.string.clips_delete) to done(Do.DELETE),
        ), danger = 6)
    }

    private fun folders(c: ClipLine) {
        val all = book?.allFolders().orEmpty()
        val out = if (c.filed) listOf(context.getString(R.string.clips_unfile) to { page(null); onFile(c, null) }) else emptyList()
        val rows = out + all.map { f -> (if (f.inside) "↳ " else "") + f.name to { page(null); onFile(c, f.id) } }
        if (rows.isEmpty()) return page(context.getString(R.string.clips_file), label(14f, muted).apply { text = context.getString(R.string.clips_no_folder); setPadding(px(12), px(12), px(12), 0) })
        rows(context.getString(R.string.clips_file), rows)
    }

    /** Large buttons, two by two. */
    private fun rows(title: String, actions: List<Pair<String, () -> Unit>>, danger: Int = -1) {
        val columns = if (wide) 3 else 2
        val box = LinearLayout(context).apply { orientation = VERTICAL }
        for (row in actions.withIndex().chunked(columns)) {
            val line = LinearLayout(context)
            for ((i, a) in row) {
                line.addView(label(14f, if (i == danger) context.getColor(R.color.error) else fg).apply {
                    text = a.first
                    maxLines = 1
                    ellipsize = TextUtils.TruncateAt.END
                    gravity = Gravity.CENTER_VERTICAL
                    setPadding(px(14), 0, px(10), 0)
                    setBackgroundResource(R.drawable.key_bg)
                    setOnClickListener { a.second() }
                }, LayoutParams(0, px(46), 1f).apply { setMargins(px(3), px(3), px(3), px(3)) })
            }
            repeat(columns - row.size) { line.addView(View(context), LayoutParams(0, px(46), 1f).apply { setMargins(px(3), px(3), px(3), px(3)) }) }
            box.addView(line)
        }
        page(title, box)
    }

    /** Opens on the recent ones, whatever was looked at before. */
    fun open() {
        scope = "recent"
        query = ""
        page(null)
        note(null)
        update()
        list.setSelection(0)
        tabsBox.scrollTo(0, 0)
    }

    fun show(b: ClipBook?) {
        if (b === book && b != null) return
        book = b
        // A folder removed on the computer meanwhile.
        if (scope.startsWith("folder:") && b?.folders().orEmpty().none { "folder:" + it.id == scope }) scope = "recent"
        update()
    }

    /** What the refresh is doing, or why it failed. */
    fun note(text: String?, undo: (() -> Unit)? = null) {
        note.text = text
        note.visibility = if (text.isNullOrEmpty() || page.visibility == VISIBLE) GONE else VISIBLE
        note.setOnClickListener(undo?.let { u -> OnClickListener { u() } })
        note.isClickable = undo != null
        note.setTextColor(if (undo != null) context.getColor(R.color.accent) else muted)
        note.setPadding(px(12), px(if (undo != null) 8 else 2), px(12), px(if (undo != null) 8 else 4))
    }

    /** Takes this message away, unless another has replaced it. */
    fun endNote(text: String) {
        if (note.text.toString() == text) note(null)
    }

    fun toBlocks() = page(null)

    /** Back to the first ones, where what was just copied is. */
    fun toTop() {
        scope = "recent"
        query = ""
        update()
        list.setSelection(0)
    }

    private companion object {
        /** Showing more at once would freeze the keyboard. */
        const val READ_MAX = 20_000
    }

    private fun update() {
        val b = book
        tabs.removeAllViews()
        tab("recent", context.getString(R.string.clips_recent))
        tab("pinned", context.getString(R.string.clips_pinned))
        b?.folders()?.forEach { tab("folder:" + it.id, it.name) }
        // A search looks everywhere.
        lines = b?.list(query, if (searching || query.isNotBlank()) "recent" else scope, 200u).orEmpty()
        adapter.notifyDataSetChanged()
        empty.visibility = if (lines.isEmpty()) VISIBLE else GONE
        empty.setText(if (b == null) R.string.clips_loading else if (query.isNotBlank()) R.string.clips_no_match else R.string.clips_empty)
        find.show(query, searching)
    }

    private fun tab(id: String, name: String) {
        val on = id == scope && query.isBlank()
        tabs.addView(label(13.5f, context.getColor(if (on) R.color.accent_fg else R.color.key_text)).apply {
            text = name
            gravity = Gravity.CENTER
            maxLines = 1
            maxWidth = px(160)
            ellipsize = TextUtils.TruncateAt.END
            setPadding(px(14), 0, px(14), 0)
            setBackgroundResource(if (on) R.drawable.tab_on else R.drawable.bar_button)
            setOnClickListener {
                scope = id
                query = ""
                update()
                list.setSelection(0)
            }
        }, LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.MATCH_PARENT).apply { marginEnd = px(6) })
    }
}
