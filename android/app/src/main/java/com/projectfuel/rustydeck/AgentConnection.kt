package com.projectfuel.rustydeck

import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import java.util.concurrent.TimeUnit

/** Owns the agent WebSocket. The page never opens a network connection (AGENTS.md, Android rules). */
class AgentConnection(private val relay: JsRelay) {
    @Volatile private var pin: String? = null
    private val trust = PinningTrustManager { pin }
    private val client = OkHttpClient.Builder()
        .pingInterval(15, TimeUnit.SECONDS)
        .sslSocketFactory(trust.socketFactory(), trust)
        // The pin replaces hostname checks; addresses change between USB, Wi-Fi and Tailscale.
        .hostnameVerifier { _, _ -> true }
        .build()
    private var socket: WebSocket? = null

    @Synchronized
    fun connect(route: Route) {
        socket?.cancel()
        pin = route.pin
        val request = try { Request.Builder().url(route.url).apply { route.deviceKey?.let { header("X-RustyDeck-Key", it) } }.build() } catch (e: IllegalArgumentException) {
            relay.emit(RelayCodec.close())
            return
        }
        val created = client.newWebSocket(request, object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) = forward(webSocket, RelayCodec.open())
            override fun onMessage(webSocket: WebSocket, text: String) {
                if (text.length <= MAX_FRAME) forward(webSocket, RelayCodec.message(text))
            }
            override fun onClosed(webSocket: WebSocket, code: Int, reason: String) = forward(webSocket, RelayCodec.close())
            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                android.util.Log.i("AgentConnection", "socket failed: " + t.javaClass.simpleName)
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
        synchronized(this) { socket?.cancel(); socket = null }
        client.dispatcher.executorService.shutdown()
    }

    /** Events from a socket that has been replaced are dropped. */
    @Synchronized
    private fun forward(from: WebSocket, event: String) {
        if (from === socket) relay.emit(event)
    }

    companion object { const val MAX_FRAME = 256 * 1024 }
}

