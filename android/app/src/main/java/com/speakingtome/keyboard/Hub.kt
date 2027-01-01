package com.speakingtome.keyboard

import android.content.Context
import android.graphics.Typeface
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView

/** A part of the settings, opened on its own from the list of its page. */
class Section(
    val nav: Int,
    /** Its cards, hidden until it is opened. */
    val id: Int,
    val icon: Int,
    val title: Int,
    /** What it is for, behind the "i" beside its title. */
    val about: Int = 0,
    /** Other words people may search for. */
    val tags: Int = 0,
    /** How it is set now, and whether something is missing. */
    val state: () -> Pair<String, Boolean>,
)

/** The line of a section in the list: its icon, its name and how it is set. */
class SectionRow(context: Context, val section: Section, open: () -> Unit) : LinearLayout(context) {
    private fun px(v: Int) = (v * resources.displayMetrics.density).toInt()
    private val state = TextView(context)

    init {
        gravity = Gravity.CENTER_VERTICAL
        minimumHeight = px(64)
        setPadding(0, px(8), 0, px(8))
        setBackgroundResource(R.drawable.btn_ghost)
        addView(ImageView(context).apply {
            setImageResource(section.icon)
            setColorFilter(context.getColor(R.color.accent))
            setBackgroundResource(R.drawable.icon_box_small)
            setPadding(px(9), px(9), px(9), px(9))
        }, LayoutParams(px(40), px(40)))
        val words = LinearLayout(context).apply { orientation = VERTICAL }
        words.addView(TextView(context).apply {
            setText(section.title)
            textSize = 15f
            typeface = Typeface.create(resources.getFont(R.font.jakarta), 600, false)
            setTextColor(context.getColor(R.color.fg))
        })
        words.addView(state.apply {
            textSize = 12.5f
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
        })
        addView(words, LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f).apply { marginStart = px(12); marginEnd = px(8) })
        addView(ImageView(context).apply {
            setImageResource(R.drawable.ic_chevron)
            setColorFilter(context.getColor(R.color.muted))
        }, LayoutParams(px(20), px(20)))
        setOnClickListener { open() }
        refresh()
    }

    fun refresh() {
        val (text, missing) = section.state()
        state.text = text
        state.setTextColor(context.getColor(if (missing) R.color.error else R.color.muted))
        state.visibility = if (text.isEmpty()) View.GONE else View.VISIBLE
    }
}
