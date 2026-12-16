package com.speakingtome.keyboard

import android.annotation.SuppressLint
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import java.io.ByteArrayOutputStream
import kotlin.math.abs

/**
 * Microphone capture: 16 kHz mono 16-bit, what the voice services want, so
 * the core neither downmixes nor resamples. Audio stays in memory only.
 */
class Recorder {
    private var record: AudioRecord? = null
    private var thread: Thread? = null
    private var pcm = ByteArrayOutputStream()

    /** Peak of the last buffer, from 0 to 1, for the level ring. */
    @Volatile
    var level = 0f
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
        pcm = ByteArrayOutputStream(RATE * 2 * 10)
        r.startRecording()
        record = r
        val out = pcm
        thread = Thread({
            val buf = ByteArray(RATE / 25 * 2) // 40 ms
            while (!Thread.currentThread().isInterrupted) {
                val n = r.read(buf, 0, buf.size)
                if (n <= 0) break
                synchronized(out) { out.write(buf, 0, n) }
                var peak = 0
                var i = 0
                while (i + 1 < n) {
                    val s = (buf[i].toInt() and 0xff) or (buf[i + 1].toInt() shl 8)
                    peak = maxOf(peak, abs(s.toShort().toInt()))
                    i += 2
                }
                level = peak / 32768f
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
