package com.projectfuel.rustydeck

enum class RelayMode { PORT, EVAL }

/**
 * Relay events are encoded as strings: `o` (socket open), `m<frame>` (message), `c` (closed).
 * The same encoding travels over the WebMessagePort and is turned into script for the fallback path.
 */
object RelayCodec {
    fun open() = "o"
    fun close() = "c"
    fun message(frame: String) = "m$frame"

    /** WebMessagePort needs API 23+, the WebView feature, and a page that acknowledged the port. */
    fun chooseMode(sdkInt: Int, featureSupported: Boolean, pageAcked: Boolean): RelayMode =
        if (sdkInt >= 23 && featureSupported && pageAcked) RelayMode.PORT else RelayMode.EVAL

    fun toScript(event: String): String? = when {
        event == "o" -> "window.__rdOpen&&window.__rdOpen()"
        event == "c" -> "window.__rdClose&&window.__rdClose()"
        event.startsWith("m") -> "window.__rdMessage&&window.__rdMessage(" + jsQuote(event.substring(1)) + ")"
        else -> null
    }

    fun jsQuote(s: String): String {
        val b = StringBuilder(s.length + 2).append('"')
        for (c in s) {
            when {
                c == '"' -> b.append("\\\"")
                c == '\\' -> b.append("\\\\")
                c == '\n' -> b.append("\\n")
                c == '\r' -> b.append("\\r")
                c == '<' -> b.append("\\u003c")
                c == '\u2028' -> b.append("\\u2028")
                c == '\u2029' -> b.append("\\u2029")
                c < ' ' -> b.append("\\u%04x".format(c.code))
                else -> b.append(c)
            }
        }
        return b.append('"').toString()
    }
}
