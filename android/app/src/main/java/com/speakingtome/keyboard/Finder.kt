package com.speakingtome.keyboard

import android.annotation.SuppressLint
import android.content.Context
import android.text.SpannableStringBuilder
import android.text.TextUtils
import android.text.style.ForegroundColorSpan
import android.view.Gravity
import android.widget.FrameLayout
import android.widget.TextView

/** A panel that can be searched: it then stands above the keys, which write in its query. */
interface Finder {
    var query: String
    var searching: Boolean
    /** Its height above the keys, in dp. */
    val above: Int
}

/** What looks like a search field: a keyboard cannot have a real one. */
@SuppressLint("ViewConstructor")
class FindField(context: Context, private val hint: String, onOpen: () -> Unit, onClear: () -> Unit) : FrameLayout(context) {
    private val dp = resources.displayMetrics.density
    private fun px(v: Int) = (v * dp).toInt()
    private val fg = context.getColor(R.color.key_text)
    private val muted = context.getColor(R.color.muted)
    private val field = TextView(context)
    private val clear = TextView(context)

    init {
        setBackgroundResource(R.drawable.key_bg)
        setOnClickListener { onOpen() }
        addView(field.apply {
            textSize = 14f
            typeface = resources.getFont(R.font.jakarta)
            gravity = Gravity.CENTER_VERTICAL
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.START
            setPadding(px(10), 0, px(4), 0)
            compoundDrawablePadding = px(8)
            val icon = context.getDrawable(R.drawable.ic_key_search)!!.mutate().apply { setTint(muted); setBounds(0, 0, px(20), px(20)) }
            setCompoundDrawablesRelative(icon, null, null, null)
        }, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT))
        addView(clear.apply {
            text = "✕"
            textSize = 15f
            setTextColor(muted)
            gravity = Gravity.CENTER
            contentDescription = context.getString(R.string.find_clear)
            setOnClickListener { onClear() }
        }, LayoutParams(px(44), LayoutParams.MATCH_PARENT, Gravity.END))
        show("", false)
    }

    fun show(query: String, searching: Boolean) {
        field.text = when {
            searching -> SpannableStringBuilder(query).append("|").apply {
                setSpan(ForegroundColorSpan(context.getColor(R.color.accent)), length - 1, length, 0)
                // What is looked for, until something is typed.
                if (query.isEmpty()) append(" $hint").setSpan(ForegroundColorSpan(muted), 1, length, 0)
            }
            query.isNotEmpty() -> query
            else -> hint
        }
        field.setTextColor(if (searching || query.isNotEmpty()) fg else muted)
        val filled = searching || query.isNotEmpty()
        clear.visibility = if (filled) VISIBLE else GONE
        field.setPadding(px(10), 0, px(if (filled) 44 else 4), 0)
    }
}
