package com.projectfuel.rustydeck

import android.webkit.JavascriptInterface
import android.webkit.WebView
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import org.json.JSONObject
import java.util.concurrent.TimeUnit

/**
 * Owns the agent WebSocket. The WebView only sees messages through this bridge and
 * never opens a network connection itself.
 */
class Bridge(private val webView: WebView, private val agentUrl: String) {
    private val client = OkHttpClient.Builder()
        .pingInterval(15, TimeUnit.SECONDS)
        .build()
    private var socket: WebSocket? = null

    @JavascriptInterface
    @Synchronized
    fun connect() {
        socket?.cancel()
        val request = Request.Builder().url(agentUrl).build()
        val self = arrayOfNulls<WebSocket>(1)
        self[0] = client.newWebSocket(request, object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) = js("__rdOpen()", webSocket)
            override fun onMessage(webSocket: WebSocket, text: String) {
                if (text.length <= MAX_FRAME) js("__rdMessage(" + JSONObject.quote(text) + ")", webSocket)
            }
            override fun onClosed(webSocket: WebSocket, code: Int, reason: String) = js("__rdClose()", webSocket)
            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) = js("__rdClose()", webSocket)
        })
        socket = self[0]
    }

    @JavascriptInterface
    @Synchronized
    fun send(json: String) {
        socket?.send(json)
    }

    @JavascriptInterface
    @Synchronized
    fun close() {
        socket?.close(1000, null)
    }

    fun shutdown() {
        socket?.cancel()
        client.dispatcher.executorService.shutdown()
    }

    /** Ignore callbacks from a socket that has already been replaced. */
    private fun js(call: String, from: WebSocket) {
        if (from !== socket && socket != null) return
        webView.post { webView.evaluateJavascript("window.$call", null) }
    }

    companion object {
        const val MAX_FRAME = 256 * 1024
    }
}
