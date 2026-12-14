package com.projectfuel.rustydeck

import org.junit.Assert.*
import org.junit.Test

class PinsTest {
    private val hex = "ab12cd34" + "00".repeat(28)

    @Test fun normalizeAcceptsColonsSpacesAndCase() {
        val colon = hex.uppercase().chunked(2).joinToString(":")
        assertEquals(hex, Pins.normalize(colon))
        assertEquals(hex, Pins.normalize("  $hex "))
    }

    @Test fun normalizeRejectsBadInput() {
        assertNull(Pins.normalize(null))
        assertNull(Pins.normalize(""))
        assertNull(Pins.normalize("abcd"))
        assertNull(Pins.normalize("zz".repeat(32)))
        assertNull(Pins.normalize(hex + "00"))
    }

    @Test fun sha256OfKnownInput() {
        assertEquals("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855", Pins.sha256Hex(ByteArray(0)))
    }

    @Test fun matchesComparesDigest() {
        val der = byteArrayOf(1, 2, 3)
        val pin = Pins.sha256Hex(der)
        assertTrue(Pins.matches(pin.uppercase(), der))
        assertFalse(Pins.matches(pin, byteArrayOf(1, 2, 4)))
        assertFalse(Pins.matches(null, der))
        assertFalse(Pins.matches("nothex", der))
    }

    @Test fun checkCodeFormat() {
        assertEquals("AB12 CD34", Pins.checkCode(hex))
        assertEquals("", Pins.checkCode("bad"))
    }
}
