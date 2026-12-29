package com.speakingtome.keyboard

import android.animation.Animator
import android.animation.AnimatorListenerAdapter
import android.animation.ObjectAnimator
import android.content.Context
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.view.Gravity
import android.view.View
import android.view.animation.LinearInterpolator
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.TextView

/**
 * The names fixed by hand after a dictation, offered for the dictionary, as
 * on Windows: ✓ adds them, ✕ or the end of the bar (10 s) adds nothing.
 * `answer` is called once, with true only for ✓.
 */
class WordsOffer(context: Context, words: List<String>, private val answer: (Boolean) -> Unit) : FrameLayout(context) {
    private var answered = false
    private val bar = View(context)
    private val timer: ObjectAnimator

    init {
        val font = runCatching { resources.getFont(R.font.jakarta) }.getOrDefault(Typeface.DEFAULT)
        background = GradientDrawable().apply {
            setColor(0xF0111620.toInt())
            cornerRadius = dp(16f)
            setStroke(dp(1f).toInt(), 0x24FFFFFF)
        }
        clipToOutline = true
        elevation = dp(8f)
        val title = TextView(context).apply {
            text = context.getString(R.string.suggest_words)
            setTextColor(TEAL)
            textSize = 11f
            typeface = Typeface.create(font, Typeface.BOLD)
            isAllCaps = true
            letterSpacing = 0.05f
        }
        val names = TextView(context).apply {
            text = words.joinToString(", ")
            setTextColor(0xFFF1F5F9.toInt())
            textSize = 15f
            typeface = Typeface.create(font, Typeface.BOLD)
            maxLines = 2
            ellipsize = android.text.TextUtils.TruncateAt.END
        }
        val texts = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            addView(title)
            addView(names)
        }
        val no = round("✕", filled = false, R.string.words_offer_no) { finish(false) }
        val yes = round("✓", filled = true, R.string.words_offer_yes) { finish(true) }
        val row = LinearLayout(context).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(14f).toInt(), dp(9f).toInt(), dp(10f).toInt(), dp(12f).toInt())
            addView(texts, LinearLayout.LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
            addView(no, LinearLayout.LayoutParams(dp(38f).toInt(), dp(38f).toInt()).apply { marginStart = dp(8f).toInt() })
            addView(yes, LinearLayout.LayoutParams(dp(38f).toInt(), dp(38f).toInt()).apply { marginStart = dp(8f).toInt() })
        }
        addView(row, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))
        // Shrinks while the offer lasts: without an answer, nothing is added.
        bar.setBackgroundColor(TEAL)
        bar.pivotX = 0f
        addView(bar, LayoutParams(LayoutParams.MATCH_PARENT, dp(3f).toInt(), Gravity.BOTTOM))
        timer = ObjectAnimator.ofFloat(bar, "scaleX", 1f, 0f).apply {
            duration = TIMEOUT_MS
            interpolator = LinearInterpolator()
            addListener(object : AnimatorListenerAdapter() {
                override fun onAnimationEnd(animation: Animator) = finish(false)
            })
        }
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        bar.post { bar.pivotX = 0f; timer.start() }
    }

    /** Closed from outside (a new dictation, the field left): nothing is added. */
    fun dismiss() = finish(false)

    private fun finish(add: Boolean) {
        if (answered) return
        answered = true
        timer.removeAllListeners()
        timer.cancel()
        answer(add)
    }

    private fun round(label: String, filled: Boolean, description: Int, click: () -> Unit) = TextView(context).apply {
        text = label
        gravity = Gravity.CENTER
        textSize = 16f
        typeface = Typeface.DEFAULT_BOLD
        contentDescription = context.getString(description)
        setTextColor(if (filled) 0xFF0B1220.toInt() else 0xFFCBD5E1.toInt())
        background = GradientDrawable().apply {
            shape = GradientDrawable.OVAL
            if (filled) setColor(TEAL) else setStroke(dp(1f).toInt(), 0x55FFFFFF)
        }
        setOnClickListener { click() }
    }

    private fun dp(v: Float) = v * resources.displayMetrics.density

    companion object {
        /** As WORDS_TIMEOUT in the Windows app. */
        const val TIMEOUT_MS = 10_000L
        private const val TEAL = 0xFF5EEAD4.toInt()
    }
}
