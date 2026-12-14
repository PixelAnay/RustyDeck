package com.projectfuel.rustydeck

import org.junit.Assert.*
import org.junit.Test

class PcListTest {
    private val fp1 = "ab".repeat(32)
    private val fp2 = "cd".repeat(32)
    private val a = Pc(PcList.idFor(fp1), "A", fp1, 47601, listOf("1.1.1.1", "2.2.2.2"))
    private val b = Pc(PcList.idFor(fp2), "B", fp2, 47601, listOf("3.3.3.3"))

    @Test fun encodeParseRoundTrip() {
        val all = listOf(a.copy(lastGood = "2.2.2.2"), b)
        assertEquals(all, PcList.parse(PcList.encode(all)))
    }

    @Test fun parseToleratesGarbage() {
        assertTrue(PcList.parse("nope").isEmpty())
        assertTrue(PcList.parse(null).isEmpty())
        assertTrue(PcList.parse("[{\"id\":\"x\",\"fp\":\"short\",\"hosts\":[]}]").isEmpty())
    }

    @Test fun upsertReplacesSameId() {
        val out = PcList.upsert(listOf(a, b), a.copy(name = "A2"))
        assertEquals(listOf("B", "A2"), out.map { it.name })
    }

    @Test fun withHostPutsItFirstWithoutDuplicates() {
        val p = PcList.withHost(a, "2.2.2.2", 5000)
        assertEquals(listOf("2.2.2.2", "1.1.1.1"), p.hosts)
        assertEquals(5000, p.port)
        assertEquals(PcList.MAX_HOSTS, PcList.withHost(a.copy(hosts = (1..8).map { "h$it" }), "new").hosts.size)
    }

    @Test fun lastGoodIsTriedFirst() {
        assertEquals(listOf("2.2.2.2", "1.1.1.1"), PcList.tryOrder(PcList.withLastGood(a, "2.2.2.2")))
        assertEquals(a.hosts, PcList.tryOrder(PcList.withLastGood(a, "9.9.9.9")))
    }

    @Test fun removingActiveMovesToNext() {
        assertEquals(b.id, PcList.activeAfterRemove(a.id, a.id, listOf(b)))
        assertNull(PcList.activeAfterRemove(a.id, a.id, emptyList()))
        assertEquals(b.id, PcList.activeAfterRemove(b.id, a.id, listOf(b)))
    }
}
