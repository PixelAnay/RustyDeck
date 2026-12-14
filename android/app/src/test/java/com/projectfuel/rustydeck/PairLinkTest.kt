package com.projectfuel.rustydeck

import org.junit.Assert.*
import org.junit.Test

class PairLinkTest {
    private val fp = "ab".repeat(32)

    @Test fun parsesFullLink() {
        val l = PairLink.parse("rustydeck://pair?v=1&name=Desk%20PC&fp=$fp&port=47601&hosts=192.168.1.5,100.64.0.2&code=abc123")!!
        assertEquals("Desk PC", l.name)
        assertEquals(fp, l.fp)
        assertEquals(47601, l.port)
        assertEquals(listOf("192.168.1.5", "100.64.0.2"), l.hosts)
        assertEquals("abc123", l.code)
    }

    @Test fun rejectsWrongSchemeVersionOrFields() {
        assertNull(PairLink.parse(null))
        assertNull(PairLink.parse("https://pair?v=1&fp=$fp&port=1&hosts=a"))
        assertNull(PairLink.parse("rustydeck://pair?v=2&fp=$fp&port=47601&hosts=a"))
        assertNull(PairLink.parse("rustydeck://pair?v=1&fp=short&port=47601&hosts=a"))
        assertNull(PairLink.parse("rustydeck://pair?v=1&fp=$fp&port=70000&hosts=a"))
        assertNull(PairLink.parse("rustydeck://pair?v=1&fp=$fp&port=47601&hosts="))
        assertNull(PairLink.parse("rustydeck://pair?v=1&fp=$fp&port=47601&hosts=a%20b"))
        assertNull(PairLink.parse("not a link"))
    }

    @Test fun nameDefaultsToFirstHost() {
        assertEquals("pc.local", PairLink.parse("rustydeck://pair?v=1&fp=$fp&port=1&hosts=pc.local")!!.name)
    }

    @Test fun parsesShortForm() {
        val l = PairLink.parse("rustydeck://pair?h=10.0.0.2,pc.local&p=47601&fp=$fp&c=ABCD2345")!!
        assertEquals(listOf("10.0.0.2", "pc.local"), l.hosts)
        assertEquals(47601, l.port)
        assertEquals("ABCD2345", l.code)
        assertEquals("10.0.0.2", l.name)
    }

    @Test fun findsLinkInsidePastedText() {
        val l = PairLink.parse("Open this:\n  rustydeck://pair?h=a&p=1&fp=$fp&c=X1  \nthanks")!!
        assertEquals("X1", l.code)
        assertEquals(listOf("a"), l.hosts)
    }

    @Test fun rejectsOversizedAndWrongHost() {
        assertNull(PairLink.parse("rustydeck://other?h=a&p=1&fp=$fp&c=x"))
        assertNull(PairLink.parse("x".repeat(5000)))
        assertNull(PairLink.parse("rustydeck://pair?h=a&p=1&fp=$fp&c=" + "x".repeat(65)))
    }

    @Test fun toStringHidesTheCode() {
        assertFalse(PairLink.parse("rustydeck://pair?h=a&p=1&fp=$fp&c=SECRET99")!!.toString().contains("SECRET99"))
    }
}