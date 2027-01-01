package com.speakingtome.keyboard

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class RippleTest {
    @Test
    fun theVoiceTravelsOutwards() {
        val r = Ripple(20)
        var t = 1_000L
        repeat(30) { r.feed(0f, t); t += 16 }
        assertEquals(0f, r.at(0), 0.001f)
        // A short loud sound: first at the centre…
        repeat(8) { r.feed(0.8f, t); t += 16 }
        assertTrue(r.at(0) > 0.8f)
        assertTrue(r.at(10) < 0.05f)
        // …then, half a second later, further away.
        repeat(31) { r.feed(0f, t); t += 16 }
        assertTrue(r.at(11) > 0.5f)
        assertTrue(r.at(0) < r.at(11))
    }

    @Test
    fun neverOutOfBounds() {
        val r = Ripple(5)
        r.feed(3f, 10)
        r.feed(3f, 60_000)
        for (d in 0..40) assertTrue(r.at(d) in 0f..1f)
        r.clear()
        assertEquals(0f, r.at(3), 0f)
    }
}
