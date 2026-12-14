package com.projectfuel.rustydeck

/** Where the native socket connects and which fingerprint it pins. A null pin means plain `ws://` (dev only). */
data class Route(val url: String, val pin: String?)

object Routes {
    const val DEV_DEFAULT = "ws://127.0.0.1:7878/ws"
    const val USB_URL = "wss://127.0.0.1:47600/ws"

    /** Order: explicit override, USB (pinned, through adb reverse), active paired PC, dev default. */
    fun resolve(override: String?, usbPin: String?, active: Pc?): Route {
        if (!override.isNullOrBlank()) return Route(override, usbPin ?: active?.fp)
        if (usbPin != null) return Route(USB_URL, usbPin)
        if (active != null && active.hosts.isNotEmpty()) {
            val host = active.hosts[0]
            val h = if (host.contains(':') && !host.startsWith("[")) "[$host]" else host
            return Route("wss://$h:${active.port}/ws", active.fp)
        }
        return Route(DEV_DEFAULT, null)
    }
}
