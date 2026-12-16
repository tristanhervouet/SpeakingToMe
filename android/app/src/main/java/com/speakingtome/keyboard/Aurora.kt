package com.speakingtome.keyboard

import android.content.Context
import android.graphics.Canvas
import android.graphics.ColorFilter
import android.graphics.Paint
import android.graphics.PixelFormat
import android.graphics.RadialGradient
import android.graphics.Shader
import android.graphics.drawable.Drawable

/** The background of the Windows app: peach, mint and sky halos on a pale (or night) base. */
class Aurora(context: Context) : Drawable() {
    private val base = context.getColor(R.color.base)
    private val halos = listOf(
        // Colour, centre (fractions of the width and height), radius (fraction of the width).
        Triple(context.getColor(R.color.halo_1), 0.05f to 0.18f, 0.75f),
        Triple(context.getColor(R.color.halo_2), 1.0f to 0.08f, 0.8f),
        Triple(context.getColor(R.color.halo_3), 0.9f to 0.85f, 0.85f),
    )
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)

    override fun draw(canvas: Canvas) {
        val b = bounds
        canvas.drawColor(base)
        for ((color, centre, radius) in halos) {
            val x = b.left + b.width() * centre.first
            val y = b.top + b.height() * centre.second
            val r = b.width() * radius
            paint.shader = RadialGradient(x, y, r, intArrayOf(color and 0x00FFFFFF or (0xB0 shl 24), color and 0x00FFFFFF), null, Shader.TileMode.CLAMP)
            canvas.drawCircle(x, y, r, paint)
        }
    }

    override fun setAlpha(alpha: Int) {}
    override fun setColorFilter(colorFilter: ColorFilter?) {}
    @Deprecated("Deprecated in Java")
    override fun getOpacity() = PixelFormat.OPAQUE
}
