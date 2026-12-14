package com.projectfuel.rustydeck

import android.webkit.JavascriptInterface
import org.json.JSONArray
import org.json.JSONObject

/** What the bridge needs from the activity. All calls arrive on a WebView binder thread. */
interface BridgeHost {
    fun connectAgent()
    fun send(json: String)
    fun closeAgent()
    fun pageReady()
    fun ui(block: () -> Unit)
    fun battery(): JSONObject
    fun haptic(kind: String)
    fun setBrightness(level: Int)
    fun setKeepOn(on: Boolean)
    fun setOrientation(mode: String): Boolean
    fun setNight(on: Boolean)
    fun setPinned(on: Boolean)
    fun setHomeApp(on: Boolean)
    fun setVolumeKeysPaging(on: Boolean)
    fun setSensors(on: Boolean): Boolean
    fun deviceInfo(): JSONObject
    fun openSystemSettings(kind: String): Boolean
    val pairing: PairingStore
}

/**
 * The `RustyDeckNative` object the panel sees. Every public method here must be listed in
 * web/packages/sdk/src/bridge.ts (tools/check-bridge.mjs enforces it). Callbacks into the page are
 * `__rdOpen`, `__rdMessage`, `__rdClose` (relay, see native.ts) and the members of `window.rustydeck`\n * (`onLifecycle`, `onKey`, `onBack`, `onSensor`, `onUpdate`).
 */
class Bridge(private val host: BridgeHost) {
    // Agent connection (page contract in web/apps/panel/src/lib/native.ts).
    @JavascriptInterface fun connect() { host.pageReady(); host.connectAgent() }
    @JavascriptInterface fun send(json: String) = host.send(json)
    @JavascriptInterface fun close() = host.closeAgent()

    // Device.
    @JavascriptInterface fun battery(): String = host.battery().toString()
    @JavascriptInterface fun haptic(kind: String) = host.haptic(kind)
    @JavascriptInterface fun setBrightness(level: Int) = host.setBrightness(level)
    @JavascriptInterface fun setKeepOn(on: Boolean) = host.setKeepOn(on)
    @JavascriptInterface fun setOrientation(mode: String): Boolean = host.setOrientation(mode)
    @JavascriptInterface fun setNight(on: Boolean) = host.setNight(on)
    @JavascriptInterface fun setPinned(on: Boolean) = host.setPinned(on)
    @JavascriptInterface fun setHomeApp(on: Boolean) = host.setHomeApp(on)
    @JavascriptInterface fun setVolumeKeysPaging(on: Boolean) = host.setVolumeKeysPaging(on)
    @JavascriptInterface fun sensors(subscribe: Boolean): Boolean = host.setSensors(subscribe)
    @JavascriptInterface fun deviceInfo(): String = host.deviceInfo().toString()
    @JavascriptInterface fun openSystemSettings(kind: String): Boolean = host.openSystemSettings(kind)

    // Paired computers.
    @JavascriptInterface
    fun pcs(): String {
        val active = host.pairing.active()?.id
        val arr = JSONArray()
        for (p in host.pairing.list()) {
            arr.put(JSONObject().put("id", p.id).put("name", p.name).put("checkCode", Pins.checkCode(p.fp))
                .put("current", p.id == active))
        }
        return arr.toString()
    }

    @JavascriptInterface
    fun selectPc(id: String): Boolean {
        val ok = host.pairing.setActive(id)
        if (ok) host.connectAgent()
        return ok
    }

    /** Stores the PC and its pin. The pairing-code claim over HTTPS is not implemented yet. */
    @JavascriptInterface
    fun pairFromLink(link: String): Boolean {
        val parsed = PairLink.parse(link) ?: return false
        val pc = host.pairing.add(parsed)
        host.pairing.setActive(pc.id)
        return true
    }

    // Not implemented yet; they report false so the panel can hide the control.
    @JavascriptInterface fun startQrScan(): Boolean = false
    @JavascriptInterface fun wakePc(id: String): Boolean = false
    @JavascriptInterface fun updateApp(): Boolean = false
}


