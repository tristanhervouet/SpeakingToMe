package com.speakingtome.keyboard

import org.junit.Assert.assertEquals
import org.junit.Test

class LookTest {
    @Test
    fun `follows the phone unless told otherwise`() {
        assertEquals("light", Look.choose("auto", "black", false))
        assertEquals("black", Look.choose("auto", "black", true))
        assertEquals("light", Look.choose("light", "black", true))
        assertEquals("grey", Look.choose("dark", "grey", false))
        assertEquals("grey", Look.choose("dark", "unknown", false))
    }
}
