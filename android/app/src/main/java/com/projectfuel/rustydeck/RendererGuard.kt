package com.projectfuel.rustydeck

import android.os.Handler
import android.os.Looper

/** Records renderer crashes; after repeated crashes in a short window the page falls back to software rendering. */
class RendererGuard(private val load: () -> List<Long>, private val save: (List<Long>) -> Unit,
                    private val now: () -> Long = System::currentTimeMillis) {
    fun recordCrash() {
        val t = now()
        save((load() + t).filter { t - it <= WINDOW_MS }.takeLast(10))
    }

    fun useSoftware(): Boolean {
        val t = now()
        return load().count { t - it <= WINDOW_MS } >= THRESHOLD
    }

    companion object {
        const val WINDOW_MS = 10 * 60 * 1000L
        const val THRESHOLD = 2
    }
}

internal val mainHandler by lazy { Handler(Looper.getMainLooper()) }
