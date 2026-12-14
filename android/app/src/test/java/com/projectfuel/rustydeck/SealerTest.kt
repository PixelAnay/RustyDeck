package com.projectfuel.rustydeck

import org.junit.Assert.*
import org.junit.Test
import javax.crypto.KeyGenerator

class SealerTest {
    private val key = KeyGenerator.getInstance("AES").apply { init(256) }.generateKey()
    private val sealer = AesGcmSealer { key }

    @Test fun roundTrips() {
        val s = sealer.seal("tok-123456789012345678", "pc1")
        assertFalse(s.contains("tok-"))
        assertEquals("tok-123456789012345678", sealer.open(s, "pc1"))
    }

    @Test fun sealingTwiceGivesDifferentText() {
        assertNotEquals(sealer.seal("a-token-value-1234", "pc1"), sealer.seal("a-token-value-1234", "pc1"))
    }

    @Test fun wrongOwnerOrTamperingFails() {
        val s = sealer.seal("a-token-value-1234", "pc1")
        assertNull(sealer.open(s, "pc2"))
        val flipped = s.dropLast(1) + (if (s.last() == '0') '1' else '0')
        assertNull(sealer.open(flipped, "pc1"))
        assertNull(sealer.open("zz", "pc1"))
        assertNull(sealer.open("", "pc1"))
    }

    @Test fun plainSealerIsIdentity() {
        assertEquals("x", PlainSealer.open(PlainSealer.seal("x", "a"), "a"))
    }
}
