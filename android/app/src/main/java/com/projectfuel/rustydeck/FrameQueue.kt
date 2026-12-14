package com.projectfuel.rustydeck

/**
 * Bounded buffer for relay events produced while the page cannot take them (before it connects,
 * during a reload or after a renderer crash). Oldest entries are dropped first.
 */
class FrameQueue(private val maxFrames: Int = 256, private val maxBytes: Int = 1 shl 20) {
    private val items = ArrayDeque<String>()
    private var bytes = 0

    val size: Int @Synchronized get() = items.size

    /** Returns false if the single frame is larger than the whole budget and was refused. */
    @Synchronized
    fun offer(frame: String): Boolean {
        if (frame.length > maxBytes) return false
        items.addLast(frame)
        bytes += frame.length
        while (items.size > maxFrames || bytes > maxBytes) bytes -= items.removeFirst().length
        return true
    }

    @Synchronized
    fun drain(): List<String> {
        val out = items.toList()
        items.clear()
        bytes = 0
        return out
    }

    @Synchronized
    fun clear() {
        items.clear()
        bytes = 0
    }
}
