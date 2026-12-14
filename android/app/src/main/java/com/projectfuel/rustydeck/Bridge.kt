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
    fun pair(link: PairLink)
    fun startQrScan(): Boolean
    fun forgetPc(id: String): Boolean
    fun route(): JSONObject
    fun vibrate(pattern: String): Boolean
    fun wake()
    fun careSettings(): JSONObject
    fun setCareSettings(json: String): Boolean
    fun careState(): JSONObject
    fun setPcLocked(on: Boolean)
    fun setStartOnBoot(on: Boolean)
}

/**
 * The `RustyDeckNative` object the panel sees. Every public method here must be listed in
 * web/packages/sdk/src/bridge.ts (tools/check-bridge.mjs enforces it). Callbacks into the page are
 * `__rdOpen`, `__rdMessage`, `__rdClose` (relay, see native.ts) and the members of `window.rustydeck`\n * (`onLifecycle`, `onKey`, `onBack`, `onSensor`, `onUpdate`, `onPair`, `onCare`, `onBatteryCare`).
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

    // Paired computers. Results of pairing arrive through window.rustydeck.onPair(state, detail).
    @JavascriptInterface
    fun pcs(): String {
        val active = host.pairing.active()?.id
        val arr = JSONArray()
        for (p in host.pairing.list()) {
            arr.put(JSONObject().put("id", p.id).put("name", p.name).put("checkCode", Pins.checkCode(p.fp))
                .put("hosts", JSONArray(p.hosts)).put("current", p.id == active))
        }
        return arr.toString()
    }

    @JavascriptInterface
    fun selectPc(id: String): Boolean {
        val ok = host.pairing.setActive(id)
        if (ok) host.connectAgent()
        return ok
    }

    /** Parses the link and starts the claim in the background. False means the link is unusable (no claim started). */
    @JavascriptInterface
    fun pairFromLink(link: String): Boolean {
        val parsed = PairLink.parse(link)?.takeIf { it.code.isNotEmpty() } ?: return false
        host.pair(parsed)
        return true
    }

    /** Opens an installed QR scanner app. False when none is installed: the panel offers paste instead. */
    @JavascriptInterface fun startQrScan(): Boolean = host.startQrScan()

    /** Manual host entry for a paired PC (a name, an IPv4 or IPv6 address). The pin still has to match. */
    @JavascriptInterface
    fun addPcHost(id: String, hostName: String): Boolean {
        val h = hostName.trim()
        if (!PairLink.isHost(h)) return false
        if (host.pairing.find(id) == null) return false
        host.pairing.update(id) { PcList.withHost(it, h) }
        return true
    }

    @JavascriptInterface fun forgetPc(id: String): Boolean = host.forgetPc(id)

    // Connection display, notifications, phone care. Results of care changes arrive through window.rustydeck.onCare.
    @JavascriptInterface fun route(): String = host.route().toString()
    @JavascriptInterface fun vibrate(pattern: String): Boolean = host.vibrate(pattern)
    @JavascriptInterface fun wake() = host.wake()
    @JavascriptInterface fun careSettings(): String = host.careSettings().toString()
    @JavascriptInterface fun setCareSettings(json: String): Boolean = host.setCareSettings(json)
    @JavascriptInterface fun careState(): String = host.careState().toString()
    @JavascriptInterface fun setPcLocked(on: Boolean) = host.setPcLocked(on)
    @JavascriptInterface fun setStartOnBoot(on: Boolean) = host.setStartOnBoot(on)

    // Not implemented yet; they report false so the panel can hide the control.
    @JavascriptInterface fun wakePc(id: String): Boolean = false
    @JavascriptInterface fun updateApp(): Boolean = false
}

