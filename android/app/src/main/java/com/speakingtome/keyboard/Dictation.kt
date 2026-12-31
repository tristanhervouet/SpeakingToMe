package com.speakingtome.keyboard

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import com.speakingtome.core.Dictation
import com.speakingtome.core.DictationConfig
import com.speakingtome.core.DictationException
import com.speakingtome.core.categoryOfPackage
import kotlin.math.roundToInt

/** What the keyboard and the bubble share. */

/** The dictation settings, for a field of the app `pkg`. */
fun Prefs.config(pkg: String): DictationConfig {
    sawApp(pkg)
    val category = categoryOf(pkg)
    val (style, level) = styleOf(category)
    return config(category, style, level)
}

/** The kind of app: the user's choice for it, else the one found from its package. */
fun Prefs.categoryOf(pkg: String) = categoryOverride(pkg) ?: categoryOfPackage(pkg)

private fun Prefs.config(category: String, style: String, level: String) = DictationConfig(
    style = style,
    level = level,
    language = language,
    category = category,
    voiceCommands = voiceCommands,
    dictionary = dictionary,
    instructions = instructions,
    offlineDir = Offline.dir(appContext),
    online = Offline.isOnline(appContext),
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
        "E:no_text" -> R.string.e_no_text
        "E:correct_refused" -> R.string.e_correct_refused
        "E:local" -> R.string.e_local
        else -> R.string.e_other
    },
) + " (${code.removePrefix("E:")})"

/** Counts a correction in the statistics, with what it cost. */
fun Context.recordCorrection(prefs: Prefs, c: com.speakingtome.core.Correction, pkg: String, category: String) {
    runCatching {
        History.get(this).addCorrection(category, com.speakingtome.core.ProviderUsage(c.provider, 0u, c.inputTokens, c.outputTokens))
    }.onFailure { android.util.Log.w("SpeakingToMe", "correction not counted", it) }
}

/** What a correction did, for the user: "2 corrections: fautte → faute, …". */
fun Context.correctionText(c: com.speakingtome.core.Correction): String =
    resources.getQuantityString(R.plurals.corrected, c.changes.size, c.changes.size, c.changes.take(3).joinToString(", ")) +
        if (c.changes.size > 3) "…" else ""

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

/**
 * Keeps how long the last dictation took, from the release of the
 * microphone to the text in the field, split as the Windows log does.
 */
fun Prefs.saveTiming(r: Dictation, releasedAt: Long, mic: String) {
    val total = android.os.SystemClock.uptimeMillis() - releasedAt
    val failed = if (r.failures.isEmpty()) "" else "\n✗ " + r.failures.joinToString("\n✗ ") { it.take(120) }
    lastTiming = listOf(r.audioMs, r.sttMs, r.rewriteMs, total).joinToString(",") + "," + r.answered + " · " + mic + failed
    android.util.Log.i("SpeakingToMe", "${r.answered}: ${r.audioMs} ms of speech, stt ${r.sttMs} ms, rewrite ${r.rewriteMs} ms, core ${r.totalMs} ms, $total ms from release to text, failures ${r.failures}")
}

/**
 * Keeps why the last dictation failed, with what was recorded: the line
 * that tells a microphone that gave silence from a network that dropped.
 */
fun Prefs.saveFailure(e: DictationException.Failed, releasedAt: Long, mic: String) {
    val total = android.os.SystemClock.uptimeMillis() - releasedAt
    lastTiming = "!" + total + "," + e.code.removePrefix("E:") + ": " + e.detail.take(160) + " · " + mic
}

/** The microphone of the last recording and how loud it was. */
fun Context.micLine(recorder: Recorder): String =
    micName(recorder.lastDevice) + " · " +
        getString(R.string.sound_levels, recorder.peakDb.roundToInt(), recorder.noiseDb.roundToInt())

/** The microphone a recording went through, for the last dictation's line. */
fun Context.micName(device: android.media.AudioDeviceInfo?): String = when (device?.type) {
    null -> getString(R.string.mic_unknown)
    android.media.AudioDeviceInfo.TYPE_BUILTIN_MIC -> getString(R.string.mic_phone)
    android.media.AudioDeviceInfo.TYPE_BLUETOOTH_SCO, android.media.AudioDeviceInfo.TYPE_BLUETOOTH_A2DP ->
        getString(R.string.mic_bluetooth, device.productName)
    else -> getString(R.string.mic_other, device.productName)
}

/** The timings kept by `saveTiming`, as a sentence; empty before the first dictation. */
fun Context.timingText(saved: String): String {
    if (saved.startsWith("!")) {
        val (ms, why) = saved.drop(1).split(",", limit = 2).let { it[0] to it.getOrElse(1) { "" } }
        val s = String.format(java.util.Locale.getDefault(), "%.1f", (ms.toLongOrNull() ?: 0) / 1000.0)
        return getString(R.string.last_failure, s, why)
    }
    val parts = saved.split(",", limit = 5)
    if (parts.size < 5) return ""
    fun s(ms: String) = String.format(java.util.Locale.getDefault(), "%.1f", (ms.toLongOrNull() ?: 0) / 1000.0)
    return getString(R.string.last_timing, s(parts[0]), s(parts[1]), s(parts[2]), s(parts[3]), parts[4])
}

/** Keeps a dictation that reached a field: in the history if it is on, in the statistics always. */
fun Context.remember(prefs: Prefs, r: Dictation, pkg: String, category: String) {
    runCatching {
        History.get(this).add(r.text.trim(), r.raw, pkg, category, r.language, r.audioMs.toLong(), prefs.historyOn, r.usage)
    }.onFailure { android.util.Log.w("SpeakingToMe", "history not saved", it) }
    // Sent to the other devices a little later, once the user is done.
    Sync.request(this, delayMs = 5_000)
}

/** Adds names to the dictionary (the user said yes), for this device and the others. */
fun Context.addWords(prefs: Prefs, words: List<String>) {
    val lines = prefs.dictionary.lines()
    val added = words.filter { w -> lines.none { it.trim().equals(w, ignoreCase = true) } }
    if (added.isEmpty()) return
    prefs.dictionary = (listOf(prefs.dictionary.trimEnd()).filter { it.isNotEmpty() } + added).joinToString("\n")
    runCatching { History.get(this).setDictionary(prefs.dictionary) }
        .onFailure { android.util.Log.w("SpeakingToMe", "dictionary not saved", it) }
    android.util.Log.i("SpeakingToMe", "learn: ${added.size} word(s) added") // Never the words.
    Sync.request(this, delayMs = 5_000)
}

/** Counts a spoken instruction ("plus court") in the statistics, with what it cost. */
fun Context.recordTransform(t: com.speakingtome.core.Transformed, category: String) {
    runCatching {
        History.get(this).addCorrection(category, com.speakingtome.core.ProviderUsage(t.provider, 0u, t.inputTokens, t.outputTokens))
    }.onFailure { android.util.Log.w("SpeakingToMe", "rewrite not counted", it) }
}
