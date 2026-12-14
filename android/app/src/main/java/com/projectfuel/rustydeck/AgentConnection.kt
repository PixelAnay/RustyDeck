package com.projectfuel.rustydeck

import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import java.util.concurrent.Executors
import java.util.concurrent.ScheduledExecutorService
import java.util.concurrent.TimeUnit

/**
 * Owns the agent WebSocket. The page never opens a network connection (AGENTS.md, Android rules).
 * `connect` takes the candidate routes in order (USB, then paired hosts). A route that fails before it opens is
 * followed immediately by the next one; when a whole cycle fails the page sees a close and its next `connect`
 * waits out the [Failover] backoff. `onRouteUp` reports a route that opened so its host can be remembered.
 */
class AgentConnection(
    private val relay: JsRelay,
    private val onRouteUp: (Route) -> Unit = {},
    private val onState: (Boolean) -> Unit = {}
) {
    /** The link as the panel sees it (`route()` bridge method). */
    @Volatile var info = RouteInfo("idle")
        private set
    @Volatile private var pin: String? = null
    private val trust = PinningTrustManager { pin }
    private val client = OkHttpClient.Builder()
        .pingInterval(15, TimeUnit.SECONDS)
        .connectTimeout(4, TimeUnit.SECONDS)
        .sslSocketFactory(trust.socketFactory(), trust)
        // The pin replaces hostname checks; addresses change between USB, Wi-Fi and Tailscale.
        .hostnameVerifier { _, _ -> true }
        .build()
    private val timer: ScheduledExecutorService = Executors.newSingleThreadScheduledExecutor { r -> Thread(r, "rd-connect").apply { isDaemon = true } }
    private val failover = Failover()
    private var socket: WebSocket? = null
    private var generation = 0

    @Synchronized
    fun connect(candidates: List<Route>, immediate: Boolean = false) {
        socket?.cancel()
        socket = null
        if (immediate) failover.reset()
        info = RouteInfo("connecting", null, null, candidates.size)
        val gen = ++generation
        val wait = failover.begin(candidates)
        if (wait <= 0) attempt(gen) else timer.schedule({ synchronized(this) { attempt(gen) } }, wait, TimeUnit.MILLISECONDS)
    }

    /** Starts the next route of the cycle. Caller holds the lock. */
    private fun attempt(gen: Int) {
        if (gen != generation) return
        val route = failover.next()
        if (route == null) {
            info = RouteInfo("down", null, null, info.candidates)
            onState(false)
            relay.emit(RelayCodec.close())
            return
        }
        pin = route.pin
        info = RouteInfo("connecting", route.kind, route.host, info.candidates)
        val request = try {
            Request.Builder().url(route.url).apply {
                route.deviceKey?.let { header("X-RustyDeck-Key", it) }
                route.token?.let { header("Authorization", "Bearer $it") }
            }.build()
        } catch (e: IllegalArgumentException) {
            attempt(gen)
            return
        }
        var opened = false
        val created = client.newWebSocket(request, object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) {
                synchronized(this@AgentConnection) {
                    if (webSocket !== socket) return
                    opened = true
                    failover.succeeded()
                    info = RouteInfo("up", route.kind, route.host, info.candidates)
                }
                onState(true)
                onRouteUp(route)
                forward(webSocket, RelayCodec.open())
            }
            override fun onMessage(webSocket: WebSocket, text: String) {
                if (text.length <= MAX_FRAME) forward(webSocket, RelayCodec.message(text))
            }
            override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                markDown(webSocket)
                forward(webSocket, RelayCodec.close())
            }
            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                android.util.Log.i("AgentConnection", "socket failed: " + t.javaClass.simpleName)
                synchronized(this@AgentConnection) {
                    if (webSocket !== socket) return
                    if (!opened) { attempt(gen); return }
                }
                markDown(webSocket)
                forward(webSocket, RelayCodec.close())
            }
        })
        socket = created
    }

    @Synchronized
    fun send(json: String) {
        if (json.length <= MAX_FRAME) socket?.send(json)
    }

    @Synchronized
    fun close() {
        socket?.close(1000, null)
    }

    fun shutdown() {
        synchronized(this) { generation++; socket?.cancel(); socket = null }
        timer.shutdownNow()
        client.dispatcher.executorService.shutdown()
    }

    private fun markDown(from: WebSocket) {
        synchronized(this) {
            if (from !== socket) return
            info = RouteInfo("down", null, null, info.candidates)
        }
        onState(false)
    }

    /** Events from a socket that has been replaced are dropped. */
    @Synchronized
    private fun forward(from: WebSocket, event: String) {
        if (from === socket) relay.emit(event)
    }

    companion object { const val MAX_FRAME = 256 * 1024 }
}

