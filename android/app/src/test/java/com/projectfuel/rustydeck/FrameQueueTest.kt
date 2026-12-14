package com.projectfuel.rustydeck

import org.junit.Assert.*
import org.junit.Test

class FrameQueueTest {
    @Test fun keepsOrderAndDrains() {
        val q = FrameQueue()
        q.offer("a"); q.offer("b")
        assertEquals(listOf("a", "b"), q.drain())
        assertEquals(0, q.size)
    }

    @Test fun dropsOldestWhenFrameCountExceeded() {
        val q = FrameQueue(maxFrames = 2, maxBytes = 100)
        q.offer("1"); q.offer("2"); q.offer("3")
        assertEquals(listOf("2", "3"), q.drain())
    }

    @Test fun dropsOldestWhenBytesExceeded() {
        val q = FrameQueue(maxFrames = 10, maxBytes = 10)
        q.offer("aaaaaa"); q.offer("bbbbbb")
        assertEquals(listOf("bbbbbb"), q.drain())
    }

    @Test fun refusesOversizedFrame() {
        val q = FrameQueue(maxFrames = 10, maxBytes = 4)
        assertFalse(q.offer("12345"))
        assertEquals(0, q.size)
    }

    @Test fun clearEmpties() {
        val q = FrameQueue()
        q.offer("x"); q.clear()
        assertTrue(q.drain().isEmpty())
    }
}
