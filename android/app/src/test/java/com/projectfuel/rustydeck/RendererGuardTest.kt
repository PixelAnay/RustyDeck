package com.projectfuel.rustydeck

import org.junit.Assert.*
import org.junit.Test

class RendererGuardTest {
    private var stored: List<Long> = emptyList()
    private var clock = 1_000_000L
    private val guard = RendererGuard({ stored }, { stored = it }, { clock })

    @Test fun oneCrashKeepsHardwareRendering() {
        guard.recordCrash()
        assertFalse(guard.useSoftware())
    }

    @Test fun twoCrashesInWindowSwitchToSoftware() {
        guard.recordCrash()
        clock += 60_000
        guard.recordCrash()
        assertTrue(guard.useSoftware())
    }

    @Test fun oldCrashesExpire() {
        guard.recordCrash()
        clock += RendererGuard.WINDOW_MS + 1
        guard.recordCrash()
        assertFalse(guard.useSoftware())
    }
}
