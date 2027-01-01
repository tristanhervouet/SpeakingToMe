package com.speakingtome.keyboard

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.drawable.Drawable
import android.os.SystemClock
import android.util.SparseArray
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import kotlin.math.abs

enum class Shift { OFF, ON, LOCKED }

/**
 * The keys, drawn in one view: lighter and faster than one view per key, and
 * a touch between two keys always finds the nearest one.
 */
@SuppressLint("ViewConstructor")
class KeysView(context: Context, private val overlay: KeyOverlay) : View(context) {
    interface Listener {
        fun onText(text: String)
        fun onKey(code: KeyCode)
        /** Backspace held down: `count` grows with each repeat. */
        fun onBackspace(count: Int)
        /** The finger slides left from backspace: this many words are chosen; `onErased` when it leaves. */
        fun onErase(words: Int)
        fun onErased()
        /** Enter was held: the keys on one side of the screen, or back. */
        fun onEnterHeld()
        /** The finger slides on the space bar: one step left (-1) or right (1). */
        fun onCursor(step: Int)
        fun onSpaceHeld()
        /** A swipe along the space bar: the previous arrangement (-1) or the next (1). */
        fun onArrangement(step: Int)
        /** Shift was held while typing, as on a computer: back to small letters. */
        fun onShiftReleased()
    }

    private val keyColor = Look.color(context, R.attr.kb_key)
    private val functionColor = Look.color(context, R.attr.kb_function)

    var listener: Listener? = null
    var vibrate = true

    var layout: Layout = Layouts.letters("qwerty", true)
        set(v) {
            if (field == v) return
            field = v
            release()
            place()
            requestLayout()
            invalidate()
        }
    var shift = Shift.OFF
        set(v) {
            if (field == v) return
            field = v
            invalidate()
        }
    /** The icon of the Enter key, which tells what it does in this field. */
    var enterIcon = R.drawable.ic_key_enter
        set(v) { field = v; invalidate() }
    var spaceLabel = ""
        set(v) { field = v; invalidate() }
    /** The arrangements before and after this one, when the space bar changes them; else a slide moves the cursor. */
    var neighbours: Pair<String, String>? = null
        set(v) { field = v; invalidate() }
    /** Height of all the rows together, in dp: the same for every layout, so the keyboard never jumps. */
    var heightDp = 228
        set(v) { if (field != v) { field = v; requestLayout() } }

    private class Placed(val key: Key, /** Touched here. */ val area: RectF, /** Drawn here. */ val box: RectF)

    private class Touch(var key: Placed, var x: Float, val downX: Float) {
        var repeat = 0
        /** Backspace, just touched: a slide may follow, so nothing is erased yet. */
        var pending = false
        /** The words chosen by a slide from backspace. */
        var words = 0
        var popup = false
        /** Sliding on the space bar moves the cursor: nothing is written on release. */
        var sliding = false
        /** The space bar was held long enough: a slide moves the cursor. */
        var cursor = false
        /** How far the space bar is swiped, towards another arrangement. */
        var swipe = 0f
        val since = SystemClock.uptimeMillis()
        var done = false
        var task: Runnable? = null
    }

    private var placed = emptyList<Placed>()
    private val touches = SparseArray<Touch>()
    private var shiftHeld = false
    private var typedWithShift = false

    private val dp = resources.displayMetrics.density
    private val sp = dp * resources.configuration.fontScale.coerceAtMost(1.2f)
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
    private val label = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        textAlign = Paint.Align.CENTER
        typeface = resources.getFont(R.font.jakarta)
    }
    private val icons = HashMap<Int, Drawable>()

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val h = layout.rows.sumOf { rowHeight(it).toDouble() }.let(Math::round)
        setMeasuredDimension(MeasureSpec.getSize(widthSpec), h.toInt())
    }

    private fun weight(r: Row) = if (r.short) SHORT else 1f

    private fun rowHeight(r: Row) = heightDp * dp * weight(r) / layout.rows.map(::weight).sum()

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) = place()

    private fun place() {
        if (width == 0) return
        val unit = width / layout.units
        val gapX = 2.5f * dp
        val gapY = 3.5f * dp
        val out = mutableListOf<Placed>()
        var top = 0f
        for (row in layout.rows) {
            val h = rowHeight(row)
            val used = row.keys.sumOf { it.width.toDouble() }.toFloat()
            var x = (layout.units - used) / 2 * unit
            row.keys.forEachIndexed { i, k ->
                val right = x + k.width * unit
                // The keys at the ends also take the margin beside them.
                val area = RectF(if (i == 0) 0f else x, top, if (i == row.keys.lastIndex) width.toFloat() else right, top + h)
                out += Placed(k, area, RectF(x + gapX, top + gapY, right - gapX, top + h - gapY))
                x = right
            }
            top += h
        }
        placed = out
    }

    // --- Drawing ----------------------------------------------------------------

    private fun shown(k: Key) = if (k.code == KeyCode.TEXT) cased(k.text) else k.text

    private fun cased(s: String): String =
        if (shift != Shift.OFF && s.length == 1 && s[0].isLetter() && s != "ß") s.uppercase() else s

    override fun onDraw(canvas: Canvas) {
        val radius = 8 * dp
        for (p in placed) {
            val k = p.key
            val pressed = (0 until touches.size()).any { touches.valueAt(it).let { t -> t.key === p && !t.done } }
            val enter = k.code == KeyCode.ENTER
            fill.color = if (k.function) functionColor else keyColor
            // The gradient of the microphone.
            if (enter) fill.shader = LinearGradient(p.box.left, p.box.top, p.box.right, p.box.bottom,
                context.getColor(R.color.pill_from), context.getColor(R.color.logo_to), Shader.TileMode.CLAMP)
            canvas.drawRoundRect(p.box, radius, radius, fill)
            fill.shader = null
            if (pressed) {
                fill.color = context.getColor(R.color.key_pressed)
                canvas.drawRoundRect(p.box, radius, radius, fill)
            }
            val color = if (enter) Color.WHITE else context.getColor(R.color.key_text)
            val icon = when (k.code) {
                KeyCode.SHIFT -> when (shift) {
                    Shift.OFF -> R.drawable.ic_key_shift
                    Shift.ON -> R.drawable.ic_key_shift_on
                    Shift.LOCKED -> R.drawable.ic_key_shift_lock
                }
                KeyCode.BACKSPACE -> R.drawable.ic_key_backspace
                KeyCode.ENTER -> enterIcon
                KeyCode.EMOJI -> R.drawable.ic_key_emoji
                else -> 0
            }
            if (icon != 0) {
                val d = icons.getOrPut(icon) { context.getDrawable(icon)!!.mutate() }
                val s = 11 * dp
                d.setTint(color)
                d.setBounds((p.box.centerX() - s).toInt(), (p.box.centerY() - s).toInt(), (p.box.centerX() + s).toInt(), (p.box.centerY() + s).toInt())
                d.draw(canvas)
                continue
            }
            if (k.code == KeyCode.SPACE && neighbours != null) {
                drawArrangements(canvas, p)
                continue
            }
            val text = if (k.code == KeyCode.SPACE) spaceLabel else shown(k)
            label.textSize = sp * when {
                k.code == KeyCode.SPACE -> 13f
                text.length > 1 -> 15f
                text[0].isDigit() -> 19f
                else -> 22f
            }
            label.color = if (k.code == KeyCode.SPACE) context.getColor(R.color.muted) else color
            canvas.drawText(text, p.box.centerX(), p.box.centerY() - (label.ascent() + label.descent()) / 2, label)
            // What a long press gives.
            k.hint?.let {
                label.textSize = 10 * sp
                label.color = context.getColor(R.color.muted)
                canvas.drawText(cased(it), p.box.right - 7 * dp, p.box.top + 12 * dp, label)
            }
        }
    }

    /** The name of the arrangement, which follows the finger and brings in the next one. */
    private fun drawArrangements(canvas: Canvas, p: Placed) {
        val (before, after) = neighbours ?: return
        val t = (0 until touches.size()).map { touches.valueAt(it) }.firstOrNull { it.key === p && !it.done }
        val dx = t?.swipe ?: 0f
        val y = p.box.centerY()
        label.textSize = 13 * sp
        val base = y - (label.ascent() + label.descent()) / 2
        val muted = context.getColor(R.color.muted)
        canvas.save()
        canvas.clipRect(p.box)
        label.color = muted
        if (t?.cursor == true) {
            canvas.drawText("◂  ▸", p.box.centerX(), base, label)
        } else {
            val far = p.box.width() * 0.62f
            val chosen = abs(dx) >= SWIPE * dp
            canvas.drawText(spaceLabel, p.box.centerX() + dx, base, label)
            if (dx == 0f) {
                canvas.drawText("‹", p.box.left + 12 * dp, base, label)
                canvas.drawText("›", p.box.right - 12 * dp, base, label)
            } else {
                label.color = if (chosen) context.getColor(R.color.accent) else muted
                canvas.drawText(if (dx < 0) after else before, p.box.centerX() + dx + if (dx < 0) far else -far, base, label)
            }
        }
        canvas.restore()
    }

    // --- Touch --------------------------------------------------------------------

    private fun at(x: Float, y: Float): Placed? {
        val cy = y.coerceIn(0f, (height - 1).toFloat())
        val cx = x.coerceIn(0f, (width - 1).toFloat())
        return placed.firstOrNull { it.area.contains(cx, cy) }
    }

    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(e: MotionEvent): Boolean {
        val i = e.actionIndex
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN -> {
                // Fast typing: the next finger lands before the last one leaves.
                // A copy: a key that changes the layout empties the list.
                (0 until touches.size()).map { touches.valueAt(it) }.forEach {
                    if (it.key.key.code == KeyCode.TEXT || it.key.key.code == KeyCode.SPACE) up(it)
                    if (it.pending) strike(it)
                }
                at(e.getX(i), e.getY(i))?.let { down(e.getPointerId(i), it, e.getX(i)) }
            }
            MotionEvent.ACTION_MOVE -> for (n in 0 until e.pointerCount) {
                touches.get(e.getPointerId(n))?.let { move(it, e.getX(n), e.getY(n)) }
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP -> {
                val id = e.getPointerId(i)
                touches.get(id)?.let { up(it) }
                touches.remove(id)
            }
            MotionEvent.ACTION_CANCEL -> release()
        }
        invalidate()
        return true
    }

    private fun down(id: Int, p: Placed, x: Float) {
        val t = Touch(p, x, x)
        touches.put(id, t)
        if (vibrate) performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
        when (p.key.code) {
            KeyCode.SHIFT -> {
                shiftHeld = true
                typedWithShift = false
                listener?.onKey(KeyCode.SHIFT)
            }
            KeyCode.BACKSPACE -> {
                t.pending = true
                t.task = object : Runnable {
                    override fun run() {
                        if (t.repeat == 0) {
                            if (t.pending) strike(t)
                            t.repeat = 1
                            postDelayed(this, 230)
                            return
                        }
                        t.repeat++
                        listener?.onBackspace(t.repeat)
                        // From the point where words go one by one, slower.
                        postDelayed(this, if (t.repeat >= WORDS_AFTER) 160L else 50L)
                    }
                }.also { postDelayed(it, 170) }
            }
            KeyCode.ENTER -> t.task = Runnable {
                t.done = true
                if (vibrate) performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
                listener?.onEnterHeld()
            }.also { postDelayed(it, 600) }
            KeyCode.TEXT, KeyCode.SPACE -> hold(t)
            else -> {}
        }
    }

    private fun strike(t: Touch) {
        t.pending = false
        listener?.onBackspace(0)
    }

    /** Sliding left from backspace chooses words; back to the key, none. */
    private fun erase(t: Touch, x: Float) {
        val far = t.downX - x - SLIDE * dp
        if (!t.sliding) {
            if (far < 0 || t.repeat > 1) return
            t.sliding = true
            t.pending = false
            t.task?.let(::removeCallbacks)
            t.task = null
        }
        val words = if (far < 0) 0 else (far / (WORD * dp)).toInt() + 1
        if (words == t.words) return
        t.words = words
        if (vibrate) performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
        listener?.onErase(words)
    }

    private fun hold(t: Touch) {
        val k = t.key.key
        if (k.code == KeyCode.TEXT) overlay.preview(onOverlay(t.key.box), shown(k))
        t.task?.let(::removeCallbacks)
        t.task = null
        val action: (() -> Unit)? = when {
            k.code == KeyCode.SPACE -> ({ t.cursor = true })
            k.alternates.isNotEmpty() -> ({
                t.popup = true
                overlay.alternates(onOverlay(t.key.box), k.alternates.map(::cased), t.x + shiftX())
            })
            else -> null
        }
        if (action != null) {
            t.task = Runnable {
                if (vibrate) performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
                action()
                invalidate()
            }.also { postDelayed(it, 320L) }
        }
    }

    private val here = IntArray(2)
    private val there = IntArray(2)

    /** From this view to the overlay, which covers the whole keyboard. */
    private fun shiftX(): Float {
        getLocationInWindow(here)
        overlay.getLocationInWindow(there)
        return (here[0] - there[0]).toFloat()
    }

    private fun onOverlay(r: RectF): RectF {
        val dx = shiftX()
        return RectF(r).apply { offset(dx, (here[1] - there[1]).toFloat()) }
    }

    private fun move(t: Touch, x: Float, y: Float) {
        if (t.done) return
        if (t.popup) {
            overlay.pick(x + shiftX())
            return
        }
        val k = t.key.key
        if (k.code == KeyCode.BACKSPACE) return erase(t, x)
        if (k.code == KeyCode.SPACE) {
            if (!t.sliding && abs(x - t.downX) > 14 * dp) {
                t.sliding = true
                if (neighbours == null) t.cursor = true
                t.x = x
                t.task?.let(::removeCallbacks)
            }
            if (t.sliding && !t.cursor) {
                val was = abs(t.swipe) >= SWIPE * dp
                t.swipe = x - t.downX
                if (vibrate && !was && abs(t.swipe) >= SWIPE * dp) performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
            } else if (t.sliding) {
                val step = 9 * dp
                while (abs(x - t.x) >= step) {
                    val dir = if (x > t.x) 1 else -1
                    t.x += dir * step
                    listener?.onCursor(dir)
                }
            }
            return
        }
        t.x = x
        if (k.code != KeyCode.TEXT) return
        // Landed on the wrong key: sliding to the right one fixes it.
        val margin = 8 * dp
        val a = t.key.area
        if (x < a.left - margin || x > a.right + margin || y < a.top - margin || y > a.bottom + margin) {
            val other = at(x, y) ?: return
            if (other !== t.key && other.key.code == KeyCode.TEXT) {
                t.key = other
                hold(t)
            }
        }
    }

    private fun up(t: Touch) {
        t.task?.let(::removeCallbacks)
        t.task = null
        if (t.done) return
        t.done = true
        val k = t.key.key
        when (k.code) {
            KeyCode.TEXT -> {
                val text = if (t.popup) overlay.picked() else shown(k)
                overlay.clear()
                if (shiftHeld) typedWithShift = true
                if (text != null) listener?.onText(text)
            }
            KeyCode.SPACE -> when {
                abs(t.swipe) >= SWIPE * dp -> listener?.onArrangement(if (t.swipe < 0) 1 else -1)
                t.cursor && t.sliding -> {}
                // Held without moving: the choice of the keyboard.
                t.cursor && SystemClock.uptimeMillis() - t.since >= PICKER_MS -> listener?.onSpaceHeld()
                // A short slip of the thumb is still a space.
                else -> listener?.onKey(KeyCode.SPACE)
            }
            KeyCode.SHIFT -> {
                shiftHeld = false
                if (typedWithShift) listener?.onShiftReleased()
            }
            KeyCode.BACKSPACE -> if (t.sliding) listener?.onErased() else if (t.pending) strike(t)
            else -> listener?.onKey(k.code)
        }
    }

    /** Whether Shift is being held: its state then stays until it is released. */
    fun shiftIsHeld() = shiftHeld

    /** Forgets the fingers on the keys, without writing anything. */
    fun release() {
        val all = (0 until touches.size()).map { touches.valueAt(it) }
        touches.clear()
        for (t in all) {
            t.task?.let(::removeCallbacks)
            if (!t.done && t.sliding && t.key.key.code == KeyCode.BACKSPACE) {
                listener?.onErase(0)
                listener?.onErased()
            }
            t.done = true
        }
        shiftHeld = false
        overlay.clear()
        invalidate()
    }

    override fun onDetachedFromWindow() {
        release()
        super.onDetachedFromWindow()
    }

    companion object {
        /** Repeats of a held backspace after which it deletes word by word. */
        const val WORDS_AFTER = 18
        /** A slide from backspace begins this far, in dp, then takes one more word at each step. */
        private const val SLIDE = 20
        private const val WORD = 26
        /** The row of digits, next to an ordinary one. */
        const val SHORT = 0.82f
        /** A swipe this long on the space bar, in dp, changes the arrangement. */
        private const val SWIPE = 40
        private const val PICKER_MS = 700L
    }
}

/** Drawn over the whole keyboard: the letter being pressed, and the variants of a long press. */
class KeyOverlay(context: Context) : View(context) {
    private val popupColor = Look.color(context, R.attr.kb_popup)
    private val dp = resources.displayMetrics.density
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
    private val label = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        textAlign = Paint.Align.CENTER
        typeface = resources.getFont(R.font.jakarta)
    }
    private var box: RectF? = null
    private var items = emptyList<String>()
    private var chosen = 0
    private var popup = false

    /** Takes the size of the keyboard, and never makes it taller. */
    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val h = if (MeasureSpec.getMode(heightSpec) == MeasureSpec.EXACTLY) MeasureSpec.getSize(heightSpec) else 0
        setMeasuredDimension(MeasureSpec.getSize(widthSpec), h)
    }

    fun preview(key: RectF, text: String) {
        val w = maxOf(key.width(), 44 * dp)
        items = listOf(text)
        popup = false
        box = place(key, w)
        invalidate()
    }

    fun alternates(key: RectF, texts: List<String>, x: Float) {
        items = texts
        popup = true
        box = place(key, minOf(44 * dp, width / texts.size.toFloat()) * texts.size, anchorStart = true)
        chosen = 0
        startX = x
        invalidate()
    }

    private var startX = 0f

    private fun place(key: RectF, w: Float, anchorStart: Boolean = false): RectF {
        val h = 54 * dp
        val left = (if (anchorStart) key.left else key.centerX() - w / 2).coerceIn(0f, maxOf(0f, width - w))
        val top = (key.top - h - 4 * dp).coerceAtLeast(0f)
        return RectF(left, top, left + w, top + h)
    }

    /** The finger slides: the first variant stays chosen until it really moves. */
    fun pick(x: Float) {
        val b = box ?: return
        val moved = abs(x - startX) > 10 * dp
        val n = if (moved) ((x - b.left) / (b.width() / items.size)).toInt().coerceIn(0, items.lastIndex) else 0
        if (n != chosen) {
            chosen = n
            invalidate()
        }
    }

    fun picked(): String? = items.getOrNull(chosen)

    fun clear() {
        if (box == null) return
        box = null
        popup = false
        invalidate()
    }

    override fun onDraw(canvas: Canvas) {
        val b = box ?: return
        val r = 10 * dp
        fill.setShadowLayer(6 * dp, 0f, 2 * dp, 0x40000000)
        fill.color = popupColor
        canvas.drawRoundRect(b, r, r, fill)
        fill.clearShadowLayer()
        val w = b.width() / items.size
        items.forEachIndexed { i, s ->
            val cx = b.left + w * (i + 0.5f)
            val on = popup && i == chosen
            if (on) {
                fill.color = context.getColor(R.color.accent)
                canvas.drawRoundRect(RectF(cx - w / 2 + 3 * dp, b.top + 4 * dp, cx + w / 2 - 3 * dp, b.bottom - 4 * dp), r * 0.8f, r * 0.8f, fill)
            }
            label.textSize = dp * if (s.length > 1) 14f else if (popup) 22f else 28f
            label.color = context.getColor(if (on) R.color.accent_fg else R.color.key_text)
            canvas.drawText(s, cx, b.centerY() - (label.ascent() + label.descent()) / 2, label)
        }
    }
}
