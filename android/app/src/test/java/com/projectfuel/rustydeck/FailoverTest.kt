package com.projectfuel.rustydeck

import org.junit.Assert.*
import org.junit.Test

class FailoverTest {
    private val fp = "cd".repeat(32)
    private val pc = Pc("id", "Desk", fp, 47601, listOf("10.0.0.1", "10.0.0.2"), lastGood = "10.0.0.2")

    @Test fun candidatesOrderUsbThenLastGoodThenRest() {
        val c = Routes.candidates(null, "ab".repeat(32), pc, "dk", "tok")
        assertEquals(listOf(Routes.USB_URL, "wss://10.0.0.2:47601/ws", "wss://10.0.0.1:47601/ws"), c.map { it.url })
        assertEquals("dk", c[0].deviceKey)
        assertNull(c[0].token)
        assertEquals("tok", c[1].token)
        assertEquals("10.0.0.2", c[1].host)
    }

    @Test fun overrideNeverCarriesToken() {
        val c = Routes.candidates("ws://x/ws", null, pc, "dk", "tok")
        assertEquals(1, c.size)
        assertNull(c[0].token)
    }

    @Test fun routeToStringHidesToken() {
        assertFalse(Routes.candidates(null, null, pc, null, "SECRETTOKEN")[0].toString().contains("SECRETTOKEN"))
    }

    @Test fun cycleWalksCandidatesThenBacksOff() {
        val f = Failover()
        val c = Routes.candidates(null, null, pc, null, "t")
        assertEquals(0L, f.begin(c))
        assertEquals(c[0], f.next()); assertEquals(c[1], f.next()); assertNull(f.next())
        assertEquals(1_000L, f.begin(c))
        f.next(); f.next(); assertNull(f.next())
        assertEquals(2_000L, f.begin(c))
    }

    @Test fun backoffCapsAndResetsOnSuccess() {
        val f = Failover()
        val c = listOf(Route("wss://h/ws", fp))
        var wait = 0L
        repeat(12) { wait = f.begin(c); f.next(); f.next() }
        assertEquals(30_000L, f.begin(c))
        f.next(); f.succeeded()
        assertEquals(0L, f.begin(c))
    }
}
