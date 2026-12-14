package com.projectfuel.rustydeck

import android.net.Uri
import android.os.Build
import android.webkit.WebView
import androidx.webkit.WebMessageCompat
import androidx.webkit.WebMessagePortCompat
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature

/**
 * Delivers agent events to the page. Uses a WebMessagePort once the page has answered on it,
 * otherwise evaluateJavascript (the page contract in web/apps/panel/src/lib/native.ts).
 * Events produced while the page is not ready are queued, bounded.
 */
class JsRelay(private val view: WebView) {
    private val queue = FrameQueue()
    @Volatile private var ready = false
    @Volatile private var pageAcked = false
    private var port: WebMessagePortCompat? = null

    val mode: RelayMode get() = RelayCodec.chooseMode(Build.VERSION.SDK_INT, portSupported(), pageAcked)

    /** The page installed its handlers and is about to connect. Older queued events belong to a dead socket. */
    fun pageReady() {
        queue.clear()
        ready = true
    }

    fun pageGone() {
        ready = false
        pageAcked = false
        mainHandler.post { closePort() }
    }

    fun emit(event: String) {
        if (!ready) {
            queue.offer(event)
            return
        }
        mainHandler.post { deliver(event) }
    }

    /** Offers a message channel to the page. Pages that do not know it keep using the script path. */
    fun offerPort(origin: String) {
        if (Build.VERSION.SDK_INT < 23 || !portSupported()) return
        closePort()
        try {
            val channel = WebViewCompat.createWebMessageChannel(view)
            channel[0].setWebMessageCallback(object : WebMessagePortCompat.WebMessageCallbackCompat() {
                override fun onMessage(port: WebMessagePortCompat, message: WebMessageCompat?) {
                    pageAcked = true
                }
            })
            port = channel[0]
            WebViewCompat.postWebMessage(view, WebMessageCompat("rd-port", arrayOf(channel[1])), Uri.parse(origin))
        } catch (e: RuntimeException) {
            android.util.Log.w(TAG, "message port unavailable, using script relay", e)
            closePort()
        }
    }

    private fun deliver(event: String) {
        val p = port
        if (mode == RelayMode.PORT && p != null) {
            try {
                p.postMessage(WebMessageCompat(event))
                return
            } catch (e: RuntimeException) {
                android.util.Log.w(TAG, "port post failed, falling back", e)
                pageAcked = false
            }
        }
        val script = RelayCodec.toScript(event) ?: return
        view.evaluateJavascript(script, null)
    }

    private fun closePort() {
        try { port?.close() } catch (e: RuntimeException) { android.util.Log.w(TAG, "port close failed", e) }
        port = null
    }

    private fun portSupported(): Boolean = try {
        WebViewFeature.isFeatureSupported(WebViewFeature.CREATE_WEB_MESSAGE_CHANNEL) &&
            WebViewFeature.isFeatureSupported(WebViewFeature.POST_WEB_MESSAGE) &&
            WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_PORT_POST_MESSAGE) &&
            WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_PORT_SET_MESSAGE_CALLBACK)
    } catch (e: RuntimeException) {
        false
    }

    private companion object { const val TAG = "JsRelay" }
}
