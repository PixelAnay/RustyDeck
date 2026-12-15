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
    /** The route that is open right now; assets are only fetched while it is set. */
    @Volatile private var upRoute: Route? = null
    private val assetTrust = PinningTrustManager { upRoute?.pin }
    private val assetClient: OkHttpClient by lazy {
        client.newBuilder()
            .pingInterval(0, TimeUnit.SECONDS)
            .readTimeout(10, TimeUnit.SECONDS)
            .callTimeout(15, TimeUnit.SECONDS)
            .followRedirects(false)
            .followSslRedirects(false)
            .sslSocketFactory(assetTrust.socketFactory(), assetTrust)
            .build()
    }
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
        upRoute = null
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
                    upRoute = route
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

    /**
     * GET of an already validated asset path ([AssetPolicy.validPath]) over the open route, with the same pin and
     * credentials as the socket. Fails closed: 404 when no route is up, 502 on any network or policy failure,
     * 415 when the content type is not on the allow-list, 413 when the body is over the cap. Blocks; call off the main thread.
     */
    fun fetchAsset(path: String): AssetResult {
        val route = upRoute ?: return AssetResult.fail(404)
        if (AssetPolicy.validPath(path) != path) return AssetResult.fail(404)
        val base = when {
            route.url.startsWith("wss://") -> "https://" + route.url.removePrefix("wss://")
            route.url.startsWith("ws://") -> "http://" + route.url.removePrefix("ws://")
            else -> return AssetResult.fail(502)
        }.substringBefore("/ws").trimEnd('/')
        return try {
            val req = Request.Builder().url(base + path).get().apply {
                route.deviceKey?.let { header("X-RustyDeck-Key", it) }
                route.token?.let { header("Authorization", "Bearer $it") }
            }.build()
            assetClient.newCall(req).execute().use { resp ->
                val status = AssetPolicy.statusFor(resp.code)
                if (status != 200) return AssetResult.fail(status)
                val mime = AssetPolicy.allowedType(resp.header("Content-Type")) ?: return AssetResult.fail(415)
                val declared = resp.body?.contentLength() ?: -1L
                if (declared > AssetPolicy.MAX_BYTES) return AssetResult.fail(413)
                val source = resp.body?.source() ?: return AssetResult.fail(502)
                val buf = okio.Buffer()
                var total = 0L
                while (true) {
                    val n = source.read(buf, 8192)
                    if (n < 0) break
                    total += n
                    if (total > AssetPolicy.MAX_BYTES) return AssetResult.fail(413)
                }
                AssetResult(200, mime, buf.readByteArray())
            }
        } catch (e: java.io.IOException) {
            android.util.Log.i("AgentConnection", "asset fetch failed: " + e.javaClass.simpleName)
            AssetResult.fail(502)
        } catch (e: RuntimeException) {
            AssetResult.fail(502)
        }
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
            upRoute = null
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


