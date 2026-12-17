package com.speakingtome.keyboard

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import android.util.AttributeSet
import android.view.View

/** Words per day as bars, the last day on the right, as the Windows statistics page. */
class Bars(context: Context, attrs: AttributeSet? = null) : View(context, attrs) {
    var values: List<Long> = emptyList()
        set(v) { field = v; invalidate() }

    private val bar = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = context.getColor(R.color.accent) }
    private val empty = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = context.getColor(R.color.accent_soft) }
    private val r = RectF()

    override fun onDraw(canvas: Canvas) {
        if (values.isEmpty()) return
        val max = maxOf(1L, values.max())
        val gap = resources.displayMetrics.density * 4
        val w = (width - gap * (values.size - 1)) / values.size
        val radius = resources.displayMetrics.density * 3
        values.forEachIndexed { i, v ->
            val h = if (v == 0L) radius * 2 else maxOf(radius * 2, height * v.toFloat() / max)
            val x = i * (w + gap)
            r.set(x, height - h, x + w, height.toFloat())
            canvas.drawRoundRect(r, radius, radius, if (v == 0L) empty else bar)
        }
    }
}
