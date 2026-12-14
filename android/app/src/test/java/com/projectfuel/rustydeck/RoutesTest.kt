package com.projectfuel.rustydeck

import org.junit.Assert.*
import org.junit.Test

class RoutesTest {
    private val fp = "cd".repeat(32)
    private val pc = Pc("id", "Desk", fp, 47601, listOf("192.168.1.5"))

    @Test fun overrideWins() {
        assertEquals(Route("ws://x/ws", fp), Routes.resolve("ws://x/ws", null, pc))
    }

    @Test fun usbBeatsPairedPc() {
        assertEquals(Route(Routes.USB_URL, "ab".repeat(32)), Routes.resolve(null, "ab".repeat(32), pc))
    }

    @Test fun pairedPcUsesFirstHostAndPin() {
        assertEquals(Route("wss://192.168.1.5:47601/ws", fp, host = "192.168.1.5"), Routes.resolve(null, null, pc))
    }

    @Test fun ipv6HostIsBracketed() {
        val v6 = pc.copy(hosts = listOf("fe80::1"))
        assertEquals("wss://[fe80::1]:47601/ws", Routes.resolve(null, null, v6).url)
    }

    @Test fun fallsBackToDevDefaultWithoutPin() {
        assertEquals(Route(Routes.DEV_DEFAULT, null), Routes.resolve("", null, null))
    }
}

