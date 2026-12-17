package com.speakingtome.keyboard

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.PixelFormat
import android.graphics.RectF
import android.media.AudioAttributes
import android.media.SoundPool
import android.os.Build
import android.os.Bundle
import android.view.Gravity
import android.view.View
import android.view.WindowManager
import android.view.accessibility.AccessibilityNodeInfo

/** The two sounds of the Windows app: rising when listening starts, falling at the end. */
class Sounds(context: Context) {
    private val pool = SoundPool.Builder()
        .setMaxStreams(2)
        .setAudioAttributes(
            AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_ASSISTANCE_SONIFICATION)
                .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                .build(),
        )
        .build()
    private val start = pool.load(context, R.raw.dictation_start, 1)
    private val end = pool.load(context, R.raw.dictation_end, 1)

    fun start() = play(start)
    fun end() = play(end)

    private fun play(id: Int) {
        pool.play(id, 0.6f, 0.6f, 1, 0, 1f)
    }

    fun release() = pool.release()
}

/**
 * A short glow over the text just written in a field, as on Windows: teal
 * for a dictation, green for a correction. Needs the app to tell where its
 * characters are; most text fields do, and nothing shows when one does not.
 */
object Glow {
    /** Most characters asked for: a long dictation glows on its first lines. */
    private const val MAX_CHARS = 600
    private const val LIFE_MS = 900L

    fun show(context: Context, wm: WindowManager, node: AccessibilityNodeInfo, start: Int, end: Int, corrected: Boolean) {
        val length = minOf(end - start, MAX_CHARS)
        if (length <= 0) return
        val rects = runCatching { characterRects(node, start, length) }.getOrNull()?.takeIf { it.isNotEmpty() } ?: return
        val lines = lines(rects)
        val area = RectF(lines.first())
        lines.forEach { area.union(it) }
        val pad = context.resources.displayMetrics.density * 4
        area.inset(-pad, -pad)
        val color = context.getColor(if (corrected) R.color.glow_correct else R.color.accent)
        val view = object : View(context) {
            private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { this.color = color; alpha = 70 }
            private val r = RectF()
            override fun onDraw(canvas: Canvas) {
                val radius = pad * 1.2f
                for (l in lines) {
                    r.set(l.left - area.left - pad / 2, l.top - area.top - pad / 3, l.right - area.left + pad / 2, l.bottom - area.top + pad / 3)
                    r.offset(pad, pad)
                    canvas.drawRoundRect(r, radius, radius, paint)
                }
            }
        }
        val params = WindowManager.LayoutParams(
            area.width().toInt(), area.height().toInt(),
            WindowManager.LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE or
                WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN or WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS,
            PixelFormat.TRANSLUCENT,
        ).apply {
            gravity = Gravity.TOP or Gravity.START
            x = area.left.toInt()
            y = area.top.toInt()
        }
        view.alpha = 0f
        if (runCatching { wm.addView(view, params) }.isFailure) return
        view.animate().alpha(1f).setDuration(LIFE_MS / 4).withEndAction {
            view.animate().alpha(0f).setStartDelay(LIFE_MS / 4).setDuration(LIFE_MS / 2).withEndAction {
                runCatching { wm.removeView(view) }
            }.start()
        }.start()
    }

    /** Where each character is on the screen, as the app reports it. */
    @Suppress("DEPRECATION")
    private fun characterRects(node: AccessibilityNodeInfo, start: Int, length: Int): List<RectF> {
        val key = AccessibilityNodeInfo.EXTRA_DATA_TEXT_CHARACTER_LOCATION_KEY
        if (!node.availableExtraData.contains(key)) return emptyList()
        val args = Bundle().apply {
            putInt(AccessibilityNodeInfo.EXTRA_DATA_TEXT_CHARACTER_LOCATION_ARG_START_INDEX, start)
            putInt(AccessibilityNodeInfo.EXTRA_DATA_TEXT_CHARACTER_LOCATION_ARG_LENGTH, length)
        }
        if (!node.refreshWithExtraData(key, args)) return emptyList()
        val found = if (Build.VERSION.SDK_INT >= 33) node.extras.getParcelableArray(key, RectF::class.java)
        else node.extras.getParcelableArray(key)?.map { it as? RectF }?.toTypedArray()
        // Characters off screen, or spaces, come back empty or null.
        return found.orEmpty().filterNotNull().filter { it.width() > 0 && it.height() > 0 }
    }

    /** The characters joined line by line. */
    private fun lines(rects: List<RectF>): List<RectF> {
        val out = mutableListOf<RectF>()
        for (r in rects) {
            val line = out.lastOrNull()?.takeIf { kotlin.math.abs(it.centerY() - r.centerY()) < r.height() / 2 }
            if (line != null) line.union(r) else out += RectF(r)
        }
        return out
    }
}
