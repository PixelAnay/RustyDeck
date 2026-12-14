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
        assertNull(PairLink.parse("rustydeck://pair?v=1&fp=$fp&port=47601&hosts=a b"))
        assertNull(PairLink.parse("not a link"))
    }

    @Test fun nameDefaultsToFirstHost() {
        assertEquals("pc.local", PairLink.parse("rustydeck://pair?v=1&fp=$fp&port=1&hosts=pc.local")!!.name)
    }
}
