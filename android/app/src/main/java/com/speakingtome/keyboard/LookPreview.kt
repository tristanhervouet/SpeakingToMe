package com.speakingtome.keyboard

import android.content.Context
import android.graphics.Canvas
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Shader
import android.util.AttributeSet
import android.view.View

/** A small drawing of the keyboard in one of its styles, for the settings. */
class LookPreview(context: Context, attrs: AttributeSet?) : View(context, attrs) {
    var look = Look.LIGHT
        set(v) { field = v; colours = Colours(v); invalidate() }

    private inner class Colours(look: String) {
        private val c = Look.wrap(context, look)
        val ground = Look.color(c, R.attr.kb_ground)
        val key = Look.color(c, R.attr.kb_key)
        val function = Look.color(c, R.attr.kb_function)
        val text = c.getColor(R.color.key_text)
        val accent = c.getColor(R.color.accent)
        val onAccent = c.getColor(R.color.accent_fg)
        val from = c.getColor(R.color.pill_from)
        val to = c.getColor(R.color.logo_to)
    }

    private var colours = Colours(look)
    private val dp = resources.displayMetrics.density
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
    private val pill = Paint(Paint.ANTI_ALIAS_FLAG)
    private val letter = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        textAlign = Paint.Align.CENTER
        typeface = resources.getFont(R.font.jakarta)
    }
    private val line = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE; strokeWidth = dp }
    private val r = RectF()

    override fun onDraw(canvas: Canvas) {
        val w = width.toFloat()
        val h = height.toFloat()
        val c = colours
        r.set(0f, 0f, w, h)
        fill.color = c.ground
        canvas.drawRoundRect(r, 12 * dp, 12 * dp, fill)
        line.color = context.getColor(R.color.muted) and 0xFFFFFF or (0x40 shl 24)
        r.inset(dp / 2, dp / 2)
        canvas.drawRoundRect(r, 12 * dp, 12 * dp, line)

        val edge = 7 * dp
        val gap = 2.5f * dp
        val row = (h - 2 * edge) / 5
        val unit = (w - 2 * edge) / 10
        fun key(x: Float, y: Int, wide: Float, color: Int, text: String = "", on: Int = c.text) {
            r.set(edge + x * unit + gap / 2, edge + y * row + gap / 2, edge + (x + wide) * unit - gap / 2, edge + (y + 1) * row - gap / 2)
            fill.color = color
            canvas.drawRoundRect(r, 3 * dp, 3 * dp, fill)
            letter.color = on
            letter.textSize = row * 0.5f
            canvas.drawText(text, r.centerX(), r.centerY() - (letter.ascent() + letter.descent()) / 2, letter)
        }
        // The bar: the microphone between two buttons.
        key(0f, 0, 1.5f, c.function)
        key(8.5f, 0, 1.5f, c.function)
        r.set(edge + 1.5f * unit + gap, edge + gap / 2, edge + 8.5f * unit - gap, edge + row - gap / 2)
        pill.shader = LinearGradient(r.left, r.top, r.right, r.bottom, c.from, c.to, Shader.TileMode.CLAMP)
        canvas.drawRoundRect(r, row / 2, row / 2, pill)

        "azertyuiop".forEachIndexed { i, l -> key(i.toFloat(), 1, 1f, c.key, l.toString()) }
        "qsdfghjklm".forEachIndexed { i, l -> key(i.toFloat(), 2, 1f, c.key, l.toString()) }
        key(0f, 3, 1.5f, c.function)
        "wxcvbn'".forEachIndexed { i, l -> key(1.5f + i, 3, 1f, c.key, l.toString()) }
        key(8.5f, 3, 1.5f, c.function)
        key(0f, 4, 1.5f, c.function)
        key(1.5f, 4, 1f, c.function, ",")
        key(2.5f, 4, 5f, c.key)
        key(7.5f, 4, 1f, c.function, ".")
        key(8.5f, 4, 1.5f, c.accent, "↵", c.onAccent)
    }
}
