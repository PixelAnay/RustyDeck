package com.projectfuel.rustydeck

/**
 * Where the native socket connects and which fingerprint it pins. A null pin means plain `ws://` (dev only).
 * `host` names the paired host this route uses, so a success can be remembered. `token` is the device token
 * sent as a bearer header on paired Wi-Fi routes. It is excluded from toString so it cannot reach a log.
 */
data class Route(
    val url: String,
    val pin: String?,
    val deviceKey: String? = null,
    val token: String? = null,
    val host: String? = null
) {
    override fun toString() = "Route(url=$url)"

    /** `usb` (adb reverse), `wifi` (a host of a paired PC) or `dev` (override or default, unpinned). */
    val kind: String get() = when {
        url == Routes.USB_URL -> "usb"
        host != null -> "wifi"
        else -> "dev"
    }
}

/** What the panel shows about the link: `state` is idle, connecting, up or down. The host is null for USB and dev routes. */
data class RouteInfo(val state: String, val kind: String? = null, val host: String? = null, val candidates: Int = 0) {
    fun toJson(): org.json.JSONObject = org.json.JSONObject()
        .put("state", state)
        .put("kind", kind ?: org.json.JSONObject.NULL)
        .put("host", host ?: org.json.JSONObject.NULL)
        .put("candidates", candidates)
}

object Routes {
    const val DEV_DEFAULT = "ws://127.0.0.1:47600/ws"
    const val USB_URL = "wss://127.0.0.1:47600/ws"

    fun hostRoute(pc: Pc, host: String, token: String?): Route {
        val h = if (host.contains(':') && !host.startsWith("[")) "[$host]" else host
        return Route("wss://$h:${pc.port}/ws", pc.fp, token = token, host = host)
    }

    /**
     * Routes to try, best first: explicit override, USB (pinned, through adb reverse), then each host of the
     * active paired PC (last good first), then the dev default when nothing else exists.
     */
    fun candidates(override: String?, usbPin: String?, active: Pc?, deviceKey: String? = null, token: String? = null): List<Route> {
        if (!override.isNullOrBlank()) return listOf(Route(override, usbPin ?: active?.fp)) // never carries the device token: the override comes from an intent extra
        val out = ArrayList<Route>()
        if (usbPin != null) out.add(Route(USB_URL, usbPin, deviceKey))
        if (active != null) for (h in PcList.tryOrder(active)) out.add(hostRoute(active, h, token))
        if (out.isEmpty()) out.add(Route(DEV_DEFAULT, null))
        return out
    }

    fun resolve(override: String?, usbPin: String?, active: Pc?, deviceKey: String? = null, token: String? = null): Route =
        candidates(override, usbPin, active, deviceKey, token).first()
}

/**
 * Failover over a candidate list. Within a cycle every candidate is tried once with no delay. When a whole cycle
 * fails the next cycle waits 1 s, 2 s, 4 s ... up to 30 s. A success resets the wait.
 * Not thread safe; the owner serialises calls.
 */
class Failover(private val baseMs: Long = 1_000, private val maxMs: Long = 30_000) {
    private var routes: List<Route> = emptyList()
    private var index = 0
    private var failedCycles = 0

    /** Starts a cycle and returns how long to wait before the first attempt. */
    fun begin(candidates: List<Route>): Long {
        routes = candidates
        index = 0
        return if (failedCycles == 0) 0 else minOf(maxMs, baseMs shl minOf(failedCycles - 1, 20))
    }

    /** The next route of this cycle, or null when the cycle is used up (which counts as a failed cycle). */
    fun next(): Route? {
        if (index < routes.size) return routes[index++]
        failedCycles++
        return null
    }

    fun succeeded() { failedCycles = 0 }

    /** Forget the backoff: a new address was found, so the next connect should start at once. */
    fun reset() { failedCycles = 0 }
}

