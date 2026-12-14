package com.projectfuel.rustydeck

import org.junit.Assert.*
import org.junit.Test

class DeepLinkTest {
    private val fp = "ab".repeat(32)
    private val good = "rustydeck://pair?h=192.168.1.5&p=47601&fp=$fp&c=abc123"

    @Test fun acceptsViewWithCode() {
        val l = DeepLink.fromView(DeepLink.ACTION_VIEW, good)!!
        assertEquals(fp, l.fp)
        assertEquals("abc123", l.code)
    }

    @Test fun ignoresOtherActionsSchemesAndCodeless() {
        assertNull(DeepLink.fromView("android.intent.action.MAIN", good))
        assertNull(DeepLink.fromView(null, good))
        assertNull(DeepLink.fromView(DeepLink.ACTION_VIEW, null))
        assertNull(DeepLink.fromView(DeepLink.ACTION_VIEW, "https://x/?u=$good"))
        assertNull(DeepLink.fromView(DeepLink.ACTION_VIEW, "rustydeck://other?h=a&p=1&fp=$fp&c=x"))
        assertNull(DeepLink.fromView(DeepLink.ACTION_VIEW, "rustydeck://pair?h=192.168.1.5&p=47601&fp=$fp"))
        assertNull(DeepLink.fromView(DeepLink.ACTION_VIEW, "rustydeck://pair?h=a&p=47601&fp=short&c=x"))
        assertNull(DeepLink.fromView(DeepLink.ACTION_VIEW, "rustydeck://pair?" + "a=".repeat(3000)))
    }

    @Test fun scanResultUsesTheSameParser() {
        assertNotNull(DeepLink.fromScan("  $good \n"))
        assertNull(DeepLink.fromScan("hello"))
        assertNull(DeepLink.fromScan(null))
    }

    @Test fun displayStripsControlAndCaps() {
        assertEquals("ab", DeepLink.display("a\u0000\n\u202eb"))
        assertEquals(10, DeepLink.display("x".repeat(100), 10).length)
    }

    @Test fun overrideOnlyInDebugBuilds() {
        assertNull(DeepLink.overrideAllowed(false, "ws://evil/ws"))
        assertEquals("ws://h/ws", DeepLink.overrideAllowed(true, "ws://h/ws"))
        assertNull(DeepLink.overrideAllowed(true, "x".repeat(600)))
        assertNull(DeepLink.overrideAllowed(true, null))
    }
}
