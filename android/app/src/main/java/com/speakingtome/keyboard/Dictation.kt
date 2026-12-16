package com.speakingtome.keyboard

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import com.speakingtome.core.DictationConfig
import com.speakingtome.core.categoryOfPackage

/** What the keyboard and the bubble share. */

/** The dictation settings, for a field of the app `pkg`. */
fun Prefs.config(pkg: String) = DictationConfig(
    style = style,
    level = level,
    language = language,
    category = categoryOfPackage(pkg),
    voiceCommands = voiceCommands,
    dictionary = dictionary,
    instructions = instructions,
)

/** The message for an error code of the core, with the code to help find the cause. */
fun Context.dictationError(code: String) = getString(
    when (code) {
        "E:no_key" -> R.string.e_no_key
        "E:no_engine" -> R.string.e_no_engine
        "E:silence" -> R.string.e_silence
        "E:network" -> R.string.e_network
        "E:timeout" -> R.string.e_timeout
        "E:bad_key" -> R.string.e_bad_key
        "E:quota" -> R.string.e_quota
        "E:service" -> R.string.e_service
        else -> R.string.e_other
    },
) + " (${code.removePrefix("E:")})"

/** What is playing pauses while the user speaks, and plays again after. */
class AudioFocus(context: Context) {
    private val audio = context.getSystemService(AudioManager::class.java)
    private var request: AudioFocusRequest? = null

    fun request() {
        val req = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT_EXCLUSIVE)
            .setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_ASSISTANT)
                    .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
                    .build(),
            )
            .build()
        audio.requestAudioFocus(req)
        request = req
    }

    fun abandon() {
        request?.let { audio.abandonAudioFocusRequest(it) }
        request = null
    }
}
