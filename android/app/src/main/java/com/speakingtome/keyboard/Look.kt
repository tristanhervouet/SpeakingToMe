package com.speakingtome.keyboard

import android.content.Context
import android.content.res.Configuration
import android.view.ContextThemeWrapper

/**
 * The style of the keyboard: light, grey or black, whatever the theme of the
 * phone. Its views are made with the context of `wrap`, which answers with the
 * right colours to all of them.
 */
object Look {
    const val LIGHT = "light"
    val DARK = listOf("grey", "black")
    val MODES = listOf("auto", "light", "dark")

    /** `night`: the phone is in its dark theme. */
    fun choose(mode: String, dark: String, night: Boolean) = when {
        mode == "light" || (mode == "auto" && !night) -> LIGHT
        dark in DARK -> dark
        else -> DARK[0]
    }

    fun of(context: Context, prefs: Prefs): String {
        val night = context.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
        return choose(prefs.keyTheme, prefs.keyDark, night)
    }

    fun wrap(context: Context, look: String): Context {
        val style = when (look) {
            LIGHT -> R.style.Look_Light
            "black" -> R.style.Look_Black
            else -> R.style.Look_Grey
        }
        return ContextThemeWrapper(context, style).apply {
            applyOverrideConfiguration(Configuration().apply {
                uiMode = if (look == LIGHT) Configuration.UI_MODE_NIGHT_NO else Configuration.UI_MODE_NIGHT_YES
            })
        }
    }

    /** One of the colours that change with the style. */
    fun color(context: Context, attr: Int): Int {
        val a = context.obtainStyledAttributes(intArrayOf(attr))
        return a.getColor(0, 0).also { a.recycle() }
    }
}
