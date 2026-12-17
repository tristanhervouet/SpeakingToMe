package com.speakingtome.keyboard

import android.annotation.SuppressLint
import android.content.Context
import android.media.AudioDeviceInfo
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioRecord
import android.media.MediaRecorder
import java.io.ByteArrayOutputStream
import kotlin.math.log10
import kotlin.math.sqrt

/**
 * Microphone capture: 16 kHz mono 16-bit, what the voice services want, so
 * the core neither downmixes nor resamples. Audio stays in memory only.
 *
 * Always the phone's own microphone: with a car or a headset connected by
 * Bluetooth, Android may record through it, which takes a second or two to
 * open (the first words are lost) and sometimes gives silence.
 */
class Recorder(context: Context) {
    private val audio = context.applicationContext.getSystemService(AudioManager::class.java)
    private var record: AudioRecord? = null
    private var thread: Thread? = null
    private var pcm = ByteArrayOutputStream()

    /** The microphone of the last recording, read just before it stopped. */
    @Volatile
    var lastDevice: AudioDeviceInfo? = null
        private set

    /**
     * How loud the voice is, from 0 to 1, for the ring and the bars: 0 for
     * silence and steady noise (a car, a fan), as on Windows.
     */
    @Volatile
    var level = 0f
        private set

    /** The loudest moment and the noise of the last recording, in dB (0 = the loudest possible). */
    @Volatile
    var peakDb = -120.0
        private set
    @Volatile
    var noiseDb = -120.0
        private set

    /** Starts recording; false if the microphone could not be opened. */
    @SuppressLint("MissingPermission") // Checked by the caller.
    fun start(): Boolean {
        stopThread()
        val min = AudioRecord.getMinBufferSize(RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT)
        val r = try {
            AudioRecord(
                MediaRecorder.AudioSource.VOICE_RECOGNITION,
                RATE,
                AudioFormat.CHANNEL_IN_MONO,
                AudioFormat.ENCODING_PCM_16BIT,
                maxOf(min, RATE / 5 * 2),
            )
        } catch (e: Exception) {
            return false
        }
        if (r.state != AudioRecord.STATE_INITIALIZED) {
            r.release()
            return false
        }
        audio.getDevices(AudioManager.GET_DEVICES_INPUTS)
            .firstOrNull { it.type == AudioDeviceInfo.TYPE_BUILTIN_MIC }
            ?.let { r.preferredDevice = it }
        pcm = ByteArrayOutputStream(RATE * 2 * 10)
        peakDb = -120.0
        noiseDb = -120.0
        r.startRecording()
        record = r
        val out = pcm
        thread = Thread({
            val buf = ByteArray(RATE / 25 * 2) // 40 ms
            var floor = Double.NaN // The noise level, in dB: falls at once, rises within a second or so.
            while (!Thread.currentThread().isInterrupted) {
                val n = r.read(buf, 0, buf.size)
                if (n <= 0) break
                synchronized(out) { out.write(buf, 0, n) }
                var sum = 0.0
                var i = 0
                while (i + 1 < n) {
                    val s = ((buf[i].toInt() and 0xff) or (buf[i + 1].toInt() shl 8)).toShort().toDouble()
                    sum += s * s
                    i += 2
                }
                val db = 20 * log10(maxOf(sqrt(sum / maxOf(1, n / 2)), 1.0) / 32768.0)
                if (floor.isNaN()) { if (db > -85) floor = db else continue } // The first buffers may be empty.
                floor = if (db < floor) db else floor + (db - floor) * 0.03
                if (db > peakDb) peakDb = db
                noiseDb = floor
                // Voice is well above the noise: 10 dB over it starts the wave, 40 dB fills it.
                level = ((db - maxOf(floor, -70.0) - 10) / 30).coerceIn(0.0, 1.0).toFloat()
            }
        }, "stm-recorder").apply { start() }
        return true
    }

    /** Stops and returns what was recorded (little-endian PCM). */
    fun stop(): ByteArray {
        stopThread()
        return synchronized(pcm) { pcm.toByteArray() }.also { pcm = ByteArrayOutputStream() }
    }

    fun cancel() {
        stopThread()
        pcm = ByteArrayOutputStream()
    }

    private fun stopThread() {
        record?.let {
            lastDevice = runCatching { it.routedDevice }.getOrNull()
            runCatching { it.stop() }
            thread?.interrupt()
            thread?.join(500)
            it.release()
        }
        record = null
        thread = null
        level = 0f
    }

    companion object {
        const val RATE = 16_000
    }
}
