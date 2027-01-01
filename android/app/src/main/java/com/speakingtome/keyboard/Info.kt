package com.speakingtome.keyboard

import android.annotation.SuppressLint
import android.content.Context
import android.util.AttributeSet
import android.view.Gravity
import android.view.ViewGroup
import android.widget.ImageView
import android.widget.PopupWindow
import android.widget.ScrollView
import android.widget.TextView

/** The small "i" beside a setting: a tap shows its explanation in a bubble, which any tap puts away. */
@SuppressLint("AppCompatCustomView")
class Info(context: Context, attrs: AttributeSet? = null) : ImageView(context, attrs) {
    /** Nothing to explain: the "i" is not there. */
    var about: CharSequence = ""
        set(v) {
            field = v
            visibility = if (v.isEmpty()) GONE else VISIBLE
        }

    private fun px(v: Int) = (v * resources.displayMetrics.density).toInt()

    init {
        val a = context.obtainStyledAttributes(attrs, R.styleable.Info)
        about = a.getText(R.styleable.Info_about) ?: ""
        a.recycle()
        setImageResource(R.drawable.ic_info)
        setColorFilter(context.getColor(R.color.muted))
        scaleType = ScaleType.CENTER_INSIDE
        setPadding(px(8), px(8), px(8), px(8))
        setBackgroundResource(R.drawable.btn_ghost)
        contentDescription = context.getString(R.string.more_about)
        setOnClickListener { open() }
    }

    private fun open() {
        val text = TextView(context).apply {
            text = about
            textSize = 14f
            setLineSpacing(0f, 1.2f)
            setTextColor(context.getColor(R.color.fg))
            setPadding(px(16), px(14), px(16), px(14))
        }
        val width = minOf(px(320), rootView.width - px(28))
        PopupWindow(ScrollView(context).apply { addView(text) }, width, ViewGroup.LayoutParams.WRAP_CONTENT, true).apply {
            setBackgroundDrawable(context.getDrawable(R.drawable.popup_bg))
            elevation = px(10).toFloat()
            isOutsideTouchable = true
            showAsDropDown(this@Info, 0, 0, Gravity.END)
        }
    }
}
