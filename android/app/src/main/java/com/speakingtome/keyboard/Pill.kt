package com.speakingtome.keyboard

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Typeface
import android.os.SystemClock
import android.view.View
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.min
import kotlin.math.sin
import kotlin.math.sqrt

/**
 * The small dark pill of the Windows app, beside the bubble: a blinking red
 * dot, the waveform of the voice, "Listening" and the dictation language
 * while recording; three bouncing dots and "Writing…" after.
 */
class Pill(context: Context, private val level: () -> Float) : View(context) {
    enum class Mode { LISTENING, HANDS_FREE, WRITING }

    var mode = Mode.LISTENING
        set(value) {
            field = value
            requestLayout()
            invalidate()
        }

    /** "AUTO", "FR"… */
    var language = "AUTO"
        set(value) {
            field = value
            requestLayout()
            invalidate()
        }

    private val density = resources.displayMetrics.density
    private fun dp(v: Float) = v * density

    private val font = runCatching { resources.getFont(R.font.jakarta) }.getOrDefault(Typeface.DEFAULT)
    private val bg = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = 0xE6111620.toInt() }
    private val border = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = 0x24FFFFFF
        style = Paint.Style.STROKE
        strokeWidth = dp(1f)
    }
    private val red = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = 0xFFF87171.toInt() }
    private val teal = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = 0xFF5EEAD4.toInt() }
    private val label = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = 0xFFF1F5F9.toInt()
        textSize = dp(13f)
        typeface = Typeface.create(font, Typeface.BOLD)
    }
    private val chip = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = 0xFF0F766E.toInt() }
    private val chipLine = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = 0x4DFFFFFF
        style = Paint.Style.STROKE
        strokeWidth = dp(1f)
    }
    private val chipText = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = 0xFFFFFFFF.toInt()
        textSize = dp(10f)
        typeface = Typeface.create(font, Typeface.BOLD)
        letterSpacing = 0.02f
    }

    private val box = RectF()
    private var loud = 0f

    private val text: String
        get() = context.getString(
            when (mode) {
                Mode.LISTENING -> R.string.listening
                Mode.HANDS_FREE -> R.string.listening_free
                Mode.WRITING -> R.string.processing
            },
        )

    private val pad get() = dp(14f)
    private val gap get() = dp(9f)
    private val dot get() = dp(8f)
    private val barsWidth get() = BARS * dp(3f) + (BARS - 1) * dp(3f)
    private val dotsWidth get() = 3 * dp(6f) + 2 * dp(4f)
    private fun chipWidth() = maxOf(dp(24f), chipText.measureText(language) + dp(10f))

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val lead = if (mode == Mode.WRITING) dotsWidth else dot + gap + barsWidth
        val tail = if (mode == Mode.WRITING) 0f else gap + chipWidth()
        val w = pad + lead + gap + label.measureText(text) + tail + pad
        setMeasuredDimension(w.toInt() + 1, dp(40f).toInt())
    }

    override fun onDraw(canvas: Canvas) {
        val h = height.toFloat()
        val mid = h / 2
        box.set(dp(0.5f), dp(0.5f), width - dp(0.5f), h - dp(0.5f))
        canvas.drawRoundRect(box, mid, mid, bg)
        canvas.drawRoundRect(box, mid, mid, border)
        val now = SystemClock.uptimeMillis()
        var x = pad

        if (mode == Mode.WRITING) {
            for (i in 0 until 3) {
                // Each dot rises in turn, as on Windows.
                val t = ((now + 1000 - i * 150) % 900) / 900.0
                val up = sin(t * PI).toFloat()
                teal.alpha = (153 + 102 * up).toInt()
                canvas.drawCircle(x + dp(3f), mid - dp(4f) * up, dp(3f), teal)
                x += dp(6f) + dp(4f)
            }
            teal.alpha = 255
            x += gap - dp(4f)
        } else {
            // The red dot blinks every 1.2 s.
            val blink = (now % 1200) / 1200.0
            red.alpha = (255 * (1 - 0.65 * sin(blink * PI))).toInt()
            canvas.drawCircle(x + dot / 2, mid, dot / 2, red)
            x += dot + gap

            // The bars follow the voice; those further from the centre move less.
            loud += (min(1f, sqrt(level().coerceIn(0f, 1f)) * 1.6f) - loud) * 0.35f
            val tick = now / 70.0
            for (i in 0 until BARS) {
                val shape = 1f - abs(i - (BARS - 1) / 2f) / BARS
                val wobble = 0.75f + 0.25f * sin(tick * 0.9 + i * 1.7).toFloat()
                val bh = dp(4f) + dp(22f) * loud * shape * wobble
                box.set(x, mid - bh / 2, x + dp(3f), mid + bh / 2)
                canvas.drawRoundRect(box, dp(1.5f), dp(1.5f), teal)
                x += dp(6f)
            }
            x += gap - dp(3f)
        }

        val fm = label.fontMetrics
        canvas.drawText(text, x, mid - (fm.ascent + fm.descent) / 2, label)
        x += label.measureText(text)

        if (mode != Mode.WRITING) {
            x += gap
            val cw = chipWidth()
            box.set(x, mid - dp(8.5f), x + cw, mid + dp(8.5f))
            canvas.drawRoundRect(box, dp(8.5f), dp(8.5f), chip)
            canvas.drawRoundRect(box, dp(8.5f), dp(8.5f), chipLine)
            val cm = chipText.fontMetrics
            canvas.drawText(language, x + (cw - chipText.measureText(language)) / 2, mid - (cm.ascent + cm.descent) / 2, chipText)
        }
        postInvalidateOnAnimation()
    }

    private companion object {
        const val BARS = 9
    }
}
