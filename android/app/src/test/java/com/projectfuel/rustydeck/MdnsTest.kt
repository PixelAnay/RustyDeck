package com.projectfuel.rustydeck

import org.junit.Assert.*
import org.junit.Test

class MdnsTest {
    private val fp = "ab".repeat(32)
    private val pc = Pc("id", "A", fp, 47601, listOf("1.1.1.1"))

    @Test fun matchesOnFingerprintPrefix() {
        assertEquals(pc, Mdns.match(listOf(pc), Found("192.168.1.9", 47601, fp.take(16))))
        assertEquals(pc, Mdns.match(listOf(pc), Found("192.168.1.9", 47601, fp.uppercase())))
    }

    @Test fun ignoresUnknownOrMissingFingerprint() {
        assertNull(Mdns.match(listOf(pc), Found("192.168.1.9", 47601, null)))
        assertNull(Mdns.match(listOf(pc), Found("192.168.1.9", 47601, "cd".repeat(8))))
        assertNull(Mdns.match(listOf(pc), Found("192.168.1.9", 47601, "ab")))
        assertNull(Mdns.match(listOf(pc), Found("192.168.1.9", 0, fp)))
        assertNull(Mdns.match(listOf(pc), Found("bad host", 47601, fp)))
    }

    @Test fun cleansScopeId() {
        assertEquals("fe80::1", Mdns.cleanHost("fe80::1%wlan0"))
        assertEquals("10.0.0.5", Mdns.cleanHost("/10.0.0.5"))
        assertNull(Mdns.cleanHost(null))
    }
}
