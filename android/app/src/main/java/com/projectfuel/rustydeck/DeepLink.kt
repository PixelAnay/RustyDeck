package com.projectfuel.rustydeck

/** Pure helpers for pairing links that arrive as intents (deep link or QR scanner result). */
object DeepLink {
    const val ACTION_VIEW = "android.intent.action.VIEW"

    /** The pairing link of a VIEW intent, or null for anything else. Only `rustydeck://pair` with a code qualifies. */
    fun fromView(action: String?, dataString: String?): PairLink? {
        if (action != ACTION_VIEW || dataString == null) return null
        if (!dataString.startsWith("rustydeck://pair")) return null
        return PairLink.parse(dataString)?.takeIf { it.code.isNotEmpty() }
    }

    /** The link in a QR scanner's SCAN_RESULT text, or null. */
    fun fromScan(text: String?): PairLink? = PairLink.parse(text)?.takeIf { it.code.isNotEmpty() }

    /** Text safe to show in a confirmation dialog: control characters removed, length capped. */
    fun display(s: String, max: Int = 64): String =
        s.filter { !it.isISOControl() && it != '\u2028' && it != '\u2029' && it != '\u202e' }.take(max)

    /** Whether the `agent` intent extra (an unpinned override route) may be honored. Debuggable builds only. */
    fun overrideAllowed(debuggable: Boolean, extra: String?): String? =
        if (debuggable) extra?.takeIf { it.length <= 512 } else null
}
