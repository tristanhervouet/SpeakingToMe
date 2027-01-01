package com.speakingtome.keyboard

import android.animation.ArgbEvaluator
import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.RadialGradient
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.Typeface
import android.os.SystemClock
import android.view.MotionEvent
import android.view.View
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.exp
import kotlin.math.hypot
import kotlin.math.min
import kotlin.math.sin
import kotlin.math.sqrt

/**
 * The movement of the voice: what was heard last is at the centre, and what
 * came before travels outwards. Without anything of Android, to be tested.
 */
class Ripple(private val reach: Int) {
    private val past = FloatArray(reach + 2)
    private var now = 0f
    private var pushedAt = -1L
    private var framedAt = -1L

    /** One frame: rises at once with the voice, falls softly after it. */
    fun feed(level: Float, at: Long) {
        if (pushedAt < 0) {
            pushedAt = at
            framedAt = at
        }
        // The same movement whatever the refresh rate of the screen.
        val dt = (at - framedAt).coerceIn(0, 200) / 1000f
        framedAt = at
        val target = min(1f, sqrt(level.coerceIn(0f, 1f)) * 1.15f)
        now += (target - now) * (1 - exp(-dt / if (target > now) 0.035f else 0.16f))
        while (at - pushedAt >= STEP) {
            System.arraycopy(past, 0, past, 1, past.size - 1)
            past[0] = now
            pushedAt += STEP
        }
    }

    /** How loud it was at this distance from the centre, 0 to 1. */
    fun at(distance: Int): Float {
        val part = ((framedAt - pushedAt) / STEP.toFloat()).coerceIn(0f, 1f)
        val older = past[distance.coerceIn(0, reach)]
        val newer = if (distance == 0) now else past[(distance - 1).coerceIn(0, reach)]
        return older + (newer - older) * part
    }

    fun clear() {
        past.fill(0f)
        now = 0f
        pushedAt = -1
        framedAt = -1
    }

    private companion object {
        /** From one bar to the next, in milliseconds. */
        const val STEP = 42L
    }
}

/**
 * Over the whole keyboard while dictating: the logo, whose bars follow the
 * voice and spread to the sides. Touching it ends a hands-free dictation.
 */
@SuppressLint("ViewConstructor")
class VoicePanel(context: Context, private val level: () -> Float, private val onFinish: () -> Unit, private val onCancel: () -> Unit) : View(context) {
    enum class Mode { HOLD, HANDS_FREE, WRITING }

    var mode = Mode.HOLD
        set(v) {
            if (field == v) return
            field = v
            changedAt = SystemClock.uptimeMillis()
            contentDescription = title()
        }
    var language = ""

    private var open = false
    private var startedAt = 0L
    private var changedAt = 0L
    /** The time shown stays still once the dictation is over. */
    private var seconds = 0L

    private val dp = resources.displayMetrics.density
    private val font = resources.getFont(R.font.jakarta)
    private val plain = Typeface.create(font, 500, false)
    private val strong = Typeface.create(font, 700, false)
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
    private val bars = Paint(Paint.ANTI_ALIAS_FLAG)
    private val round = Paint(Paint.ANTI_ALIAS_FLAG)
    private val halo = Paint(Paint.ANTI_ALIAS_FLAG)
    private val line = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
        strokeWidth = 2.6f * dp
    }
    private val text = Paint(Paint.ANTI_ALIAS_FLAG)
    private val box = RectF()

    private val ground = Look.color(context, R.attr.kb_ground)
    private val function = Look.color(context, R.attr.kb_function)
    private val fg = context.getColor(R.color.key_text)
    private val muted = context.getColor(R.color.muted)
    private val waveFrom = context.getColor(R.color.wave_from)
    private val waveTo = context.getColor(R.color.wave_to)
    private val ripple = Ripple(MOST_BARS / 2)
    /** From the logo (0) to the voice (1). */
    private var awake = 0f
    private var writing = 0f
    private var framedAt = 0L

    init {
        visibility = GONE
        isClickable = true
        isHapticFeedbackEnabled = true
    }

    /** Takes the size of the keyboard, and never makes it taller. */
    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val h = if (MeasureSpec.getMode(heightSpec) == MeasureSpec.EXACTLY) MeasureSpec.getSize(heightSpec) else 0
        setMeasuredDimension(MeasureSpec.getSize(widthSpec), h)
    }

    fun open(mode: Mode, language: String) {
        this.mode = mode
        this.language = language
        startedAt = SystemClock.uptimeMillis()
        changedAt = startedAt
        framedAt = startedAt
        seconds = 0
        awake = 0f
        writing = 0f
        ripple.clear()
        open = true
        contentDescription = title()
        animate().cancel()
        if (visibility != VISIBLE) alpha = 0f
        visibility = VISIBLE
        animate().alpha(1f).setDuration(140).start()
        invalidate()
    }

    /** The keys are usable at once, even while it fades away. */
    fun close() {
        if (!open) return
        open = false
        animate().alpha(0f).setDuration(180).withEndAction { if (!open) visibility = GONE }.start()
    }

    // --- Where things are --------------------------------------------------------

    private val buttonsY get() = height - 38 * dp
    private val titleY get() = height - 88 * dp
    private val waveTop get() = 34 * dp
    private val waveBottom get() = titleY - 20 * dp
    private val finishR get() = 27 * dp
    private val cancelR get() = 21 * dp
    /** On the left: the thumb that ends the dictation does not cancel it by mistake. */
    private val cancelX get() = width / 2f - 92 * dp

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        if (w == 0 || h == 0) return
        // Across the whole wave, as across the logo.
        bars.shader = LinearGradient(w * 0.15f, waveTop, w * 0.85f, waveBottom, waveFrom, waveTo, Shader.TileMode.CLAMP)
        round.shader = LinearGradient(
            w / 2f - finishR, buttonsY - finishR, w / 2f + finishR, buttonsY + finishR,
            context.getColor(R.color.logo_from), context.getColor(R.color.logo_to), Shader.TileMode.CLAMP,
        )
        halo.shader = RadialGradient(
            0f, 0f, 1f,
            intArrayOf(waveFrom and 0xFFFFFF or (0x59 shl 24), waveFrom and 0xFFFFFF or (0x1F shl 24), waveFrom and 0xFFFFFF),
            floatArrayOf(0f, 0.5f, 1f), Shader.TileMode.CLAMP,
        )
    }

    // --- Drawing -----------------------------------------------------------------

    private fun title() = context.getString(if (mode == Mode.WRITING) R.string.processing else R.string.listening)

    override fun onDraw(canvas: Canvas) {
        if (width == 0 || height == 0) return
        val now = SystemClock.uptimeMillis()
        val dt = (now - framedAt).coerceIn(0, 200) / 1000f
        framedAt = now
        canvas.drawColor(ground)

        val loud = if (mode == Mode.WRITING) 0f else level()
        ripple.feed(loud, now)
        // Awake as soon as a voice is heard; asleep a second after the last one.
        awake += ((if (loud > 0.02f) 1f else 0f) - awake) * (1 - exp(-dt / if (loud > 0.02f) 0.08f else 0.7f))
        writing += ((if (mode == Mode.WRITING) 1f else 0f) - writing) * (1 - exp(-dt / 0.12f))

        val cx = width / 2f
        val cy = (waveTop + waveBottom) / 2
        drawHalo(canvas, cx, cy)
        drawWave(canvas, cx, cy, now)
        drawTop(canvas, now)
        drawBottom(canvas, now)
        if (visibility == VISIBLE) postInvalidateOnAnimation()
    }

    private fun drawHalo(canvas: Canvas, cx: Float, cy: Float) {
        val r = min(width * 0.52f, 230 * dp) * (0.72f + 0.28f * ripple.at(1))
        canvas.save()
        canvas.translate(cx, cy)
        canvas.scale(r, r * 0.62f)
        halo.alpha = (110 + 145 * ripple.at(0)).toInt().coerceIn(0, 255)
        canvas.drawCircle(0f, 0f, 1f, halo)
        canvas.restore()
    }

    private fun drawWave(canvas: Canvas, cx: Float, cy: Float, now: Long) {
        val w = BAR * dp
        val pitch = PITCH * dp
        val tall = waveBottom - waveTop
        val side = (((width / 2f - 16 * dp) / pitch).toInt()).coerceIn(2, MOST_BARS / 2)
        val t = now / 1000.0
        // While writing, a wave goes from one side to the other.
        val sweep = (((now - changedAt) % SWEEP) / SWEEP.toFloat() * 2.4f - 1.2f) * (side * 0.62f)
        for (i in -side..side) {
            val d = abs(i)
            val far = d / (side + 1f)
            // At rest, the five bars of the logo breathe, between two lines of dots.
            val logo = LOGO.getOrNull(i + 2) ?: 0f
            val breath = 0.9f + 0.1f * sin(t * 2.2 + i * 0.5).toFloat()
            val rest = logo * 0.5f * breath
            // The voice: full height at the centre, smaller and smaller outwards, never quite the same on both sides.
            val uneven = 0.78f + 0.22f * sin(t * 7.5 + i * 1.9).toFloat()
            val voice = ripple.at(d) * (1 - far * far * 0.8f) * uneven * (if (d <= 2) 0.55f + 0.45f * logo else 0.86f)
            val gap = (i - sweep) / 2.6f
            val wave = exp(-gap * gap) * 0.42f * (1 - far * 0.5f)
            val spoken = maxOf(voice, rest * (1 - awake * 0.6f))
            val h = maxOf(w, tall * (spoken + (wave - spoken) * writing))
            val x = cx + i * pitch
            // The logo fades towards its sides; so does the wave, and the dots are barely there.
            val shade = if (d <= 2) LOGO_ALPHA[i + 2] else 0.92f - 0.5f * far
            val seen = if (h <= w * 1.5f) 0.28f + 0.72f * (h / w - 1) * 2 * shade else shade
            bars.alpha = (255 * seen.coerceIn(0.2f, 1f) * (1 - far * far * 0.35f)).toInt()
            box.set(x - w / 2, cy - h / 2, x + w / 2, cy + h / 2)
            canvas.drawRoundRect(box, w / 2, w / 2, bars)
        }
    }

    private fun drawTop(canvas: Canvas, now: Long) {
        val y = 20 * dp
        text.typeface = strong
        text.textSize = 12.5f * dp
        text.textAlign = Paint.Align.LEFT
        text.color = muted
        canvas.drawText(language, 16 * dp, middle(y), text)
        if (mode != Mode.WRITING) seconds = (now - startedAt) / 1000
        val time = "%d:%02d".format(seconds / 60, seconds % 60)
        text.textAlign = Paint.Align.RIGHT
        text.fontFeatureSettings = "tnum"
        canvas.drawText(time, width - 16 * dp, middle(y), text)
        val left = width - 16 * dp - text.measureText(time) - 11 * dp
        text.fontFeatureSettings = null
        if (mode != Mode.WRITING) {
            fill.color = context.getColor(R.color.mic_active)
            fill.alpha = (255 * (1 - 0.65 * sin((now % 1200) / 1200.0 * PI))).toInt()
            canvas.drawCircle(left, y, 3.5f * dp, fill)
        }
    }

    private fun drawBottom(canvas: Canvas, now: Long) {
        val cx = width / 2f
        text.textAlign = Paint.Align.CENTER
        text.typeface = strong
        text.textSize = 16 * dp
        text.color = fg
        canvas.drawText(title(), cx, middle(titleY), text)

        // The buttons come in softly when the finger leaves the microphone.
        val seen = ((now - changedAt) / 160f).coerceIn(0f, 1f)
        if (mode == Mode.HOLD) {
            text.typeface = plain
            text.textSize = 13.5f * dp
            text.color = muted
            canvas.drawText(context.getString(R.string.voice_release), cx, middle(buttonsY - 12 * dp), text)
            return
        }
        fill.color = ArgbEvaluator().evaluate(seen, ground, function) as Int
        canvas.drawCircle(cancelX, buttonsY, cancelR, fill)
        line.color = fg
        line.alpha = (255 * seen).toInt()
        line.strokeWidth = 2.2f * dp
        val c = 6 * dp
        canvas.drawLine(cancelX - c, buttonsY - c, cancelX + c, buttonsY + c, line)
        canvas.drawLine(cancelX - c, buttonsY + c, cancelX + c, buttonsY - c, line)
        if (mode == Mode.HANDS_FREE) {
            round.alpha = (255 * seen).toInt()
            canvas.drawCircle(cx, buttonsY, finishR * (0.85f + 0.15f * seen), round)
            line.color = 0xFFFFFFFF.toInt()
            line.alpha = (255 * seen).toInt()
            line.strokeWidth = 3 * dp
            canvas.drawLine(cx - 9 * dp, buttonsY + 0.5f * dp, cx - 2.5f * dp, buttonsY + 7 * dp, line)
            canvas.drawLine(cx - 2.5f * dp, buttonsY + 7 * dp, cx + 9.5f * dp, buttonsY - 6 * dp, line)
        }
    }

    private fun middle(y: Float) = y - (text.ascent() + text.descent()) / 2

    // --- Touch -------------------------------------------------------------------

    private var touchX = 0f
    private var touchY = 0f

    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(e: MotionEvent): Boolean {
        if (!open) return false // Fading away: for the keys below.
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                touchX = e.x
                touchY = e.y
            }
            MotionEvent.ACTION_UP -> if (hypot(e.x - touchX, e.y - touchY) < 30 * dp) {
                val cancel = hypot(e.x - cancelX, e.y - buttonsY) < cancelR + 12 * dp
                when {
                    mode == Mode.HOLD -> {}
                    cancel -> onCancel()
                    mode == Mode.HANDS_FREE -> performClick()
                }
            }
        }
        return true
    }

    override fun performClick(): Boolean {
        super.performClick()
        if (open && mode == Mode.HANDS_FREE) onFinish()
        return true
    }

    private companion object {
        /** The bars of the logo: their heights next to the middle one, and how white they are. */
        val LOGO = floatArrayOf(0.29f, 0.64f, 1f, 0.57f, 0.21f)
        val LOGO_ALPHA = floatArrayOf(0.75f, 0.9f, 1f, 0.9f, 0.75f)
        const val BAR = 5f
        const val PITCH = 9.4f
        const val MOST_BARS = 61
        const val SWEEP = 1_500L
    }
}
