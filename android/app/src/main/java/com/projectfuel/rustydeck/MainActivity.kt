package com.projectfuel.rustydeck

import android.annotation.SuppressLint
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.net.Uri
import android.os.BatteryManager
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.view.HapticFeedbackConstants
import android.view.KeyEvent
import android.view.View
import android.view.WindowManager
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.TextView
import androidx.webkit.WebViewAssetLoader
import org.json.JSONObject
import java.io.ByteArrayInputStream

/** Single Activity: hosts the panel in a WebView and owns the agent connection. */
class MainActivity : Activity(), BridgeHost {
    private var webView: WebView? = null
    private var relay: JsRelay? = null
    private var connection: AgentConnection? = null
    private lateinit var settings: android.content.SharedPreferences
    private lateinit var guard: RendererGuard
    override lateinit var pairing: PairingStore
    private lateinit var pins: PinStore
    private lateinit var tokens: TokenStore
    private var discovery: Discovery? = null
    private val worker = java.util.concurrent.Executors.newSingleThreadExecutor { r -> Thread(r, "rd-pair").apply { isDaemon = true } }
    private var pendingLink: PairLink? = null
    private var pageIsReady = false
    private var night = false
    private var brightness = -1
    private var volumePaging = false
    private var sensorManager: SensorManager? = null
    private var lightListener: SensorEventListener? = null

    @SuppressLint("SetJavaScriptEnabled", "AddJavascriptInterface")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        settings = getSharedPreferences("shell", Context.MODE_PRIVATE)
        pairing = PairingStore(this)
        pins = PinStore(this)
        tokens = TokenStore(this)
        guard = RendererGuard(
            load = { (settings.getString("crashes", "") ?: "").split(',').mapNotNull { it.toLongOrNull() } },
            save = { settings.edit().putString("crashes", it.joinToString(",")).apply() }
        )
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        registerReceiver(screenReceiver, android.content.IntentFilter().apply {
            addAction(Intent.ACTION_SCREEN_OFF)
            addAction(Intent.ACTION_SCREEN_ON)
        })
        Orientation.parse(settings.getString("orientation", "auto"))?.let { requestedOrientation = it }
        volumePaging = settings.getBoolean("volumePaging", false)

        val view = try {
            WebView(this)
        } catch (e: RuntimeException) {
            // Some old builds have no usable WebView (or it is being updated).
            android.util.Log.e(TAG, "WebView unavailable", e)
            setContentView(TextView(this).apply {
                setTextColor(Color.WHITE)
                setPadding(48, 48, 48, 48)
                text = "RustyDeck needs Android System WebView. Install or update it from the app store, then reopen RustyDeck."
            })
            return
        }
        view.setBackgroundColor(Color.parseColor("#111214"))
        if (guard.useSoftware()) view.setLayerType(View.LAYER_TYPE_SOFTWARE, null)

        val assets = WebViewAssetLoader.Builder()
            .setDomain(HOST)
            .addPathHandler("/panel/", panelHandler())
            .build()
        val s = view.settings
        s.javaScriptEnabled = true
        s.allowFileAccess = false
        s.allowContentAccess = false
        s.domStorageEnabled = true
        view.webViewClient = object : WebViewClient() {
            override fun shouldInterceptRequest(v: WebView, request: WebResourceRequest): WebResourceResponse? =
                assets.shouldInterceptRequest(request.url) ?: blocked()

            @Deprecated("Deprecated in Java")
            override fun shouldOverrideUrlLoading(v: WebView, url: String): Boolean = !url.startsWith(ORIGIN)

            override fun onPageFinished(v: WebView, url: String) {
                relay?.offerPort(ORIGIN)
            }

            // A crashed renderer leaves the WebView unusable: remember it and rebuild the activity.
            override fun onRenderProcessGone(v: WebView, detail: RenderProcessGoneDetail): Boolean {
                pageIsReady = false
                guard.recordCrash()
                relay?.pageGone()
                webView = null
                v.destroy()
                recreate()
                return true
            }
        }
        val rel = JsRelay(view)
        val conn = AgentConnection(rel, ::rememberGoodHost)
        relay = rel
        connection = conn
        view.addJavascriptInterface(Bridge(this), "RustyDeckNative")
        webView = view
        setContentView(view)
        view.loadUrl("$ORIGIN/panel/index.html")
        takeDeepLink(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        takeDeepLink(intent)
        if (pageIsReady) ui { offerPending() }
    }

    /** Remembers a `rustydeck://pair` link from a VIEW intent and strips it so a recreate does not replay it. */
    private fun takeDeepLink(i: Intent?) {
        if (i == null || (i.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0) return
        val link = DeepLink.fromView(i.action, i.dataString)
        if (i.data != null) { i.data = null; i.action = null }
        if (link != null) pendingLink = link
    }

    /** A link from outside the app is confirmed by the user first: a web page can open one without them knowing. */
    private fun offerPending() {
        val link = pendingLink ?: return
        pendingLink = null
        if (isFinishing) return
        val msg = "Pair with " + DeepLink.display(link.name) + " (" + DeepLink.display(link.hosts.joinToString(", "), 120) + ")?\nOnly continue if you started this on your own PC."
        android.app.AlertDialog.Builder(this)
            .setTitle("Pair with this PC")
            .setMessage(msg)
            .setPositiveButton("Pair") { _, _ -> pair(link) }
            .setNegativeButton("Cancel", null)
            .show()
    }

    private fun panelHandler() = WebViewAssetLoader.PathHandler { path ->
        // Only files under assets/panel are reachable, and never outside it.
        if (path.contains("..")) null else WebViewAssetLoader.AssetsPathHandler(this).handle("panel/$path")
    }

    private fun blocked() = WebResourceResponse("text/plain", "utf-8", 403, "Blocked", emptyMap(), ByteArrayInputStream(ByteArray(0)))

    // BridgeHost: connection.
    override fun connectAgent() {
        // Debug builds only: any app can send this extra, and the route it names is not pinned.
        val debuggable = (applicationInfo.flags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE) != 0
        val intentUrl = DeepLink.overrideAllowed(debuggable, intent?.getStringExtra("agent"))
        val active = pairing.active()
        val token = active?.let { tokens.get(it.id) }
        connection?.connect(Routes.candidates(intentUrl, pins.usbPin(), active, pins.deviceKey(), token))
        if (active != null) ui { discovery().start() }
    }

    private fun discovery(): Discovery = discovery ?: Discovery(this) { f ->
        val pc = Mdns.match(pairing.list(), f) ?: return@Discovery
        val h = f.host
        if (pc.hosts.firstOrNull() != h || pc.port != f.port) pairing.update(pc.id) { PcList.withHost(it, h, f.port) }
    }.also { discovery = it }

    private fun rememberGoodHost(route: Route) {
        val host = route.host ?: return
        val pc = pairing.list().firstOrNull { it.fp == route.pin } ?: return
        if (pc.lastGood != host) pairing.update(pc.id) { PcList.withLastGood(it, host) }
    }

    // BridgeHost: pairing.
    override fun pair(link: PairLink) {
        runJs("window.rustydeck&&window.rustydeck.onPair&&window.rustydeck.onPair('pairing','')")
        val client = PairClient(Build.MODEL, Build.VERSION.SDK_INT, "0.1.0")
        worker.execute {
            val result = try { claimAndStore(client, link) } catch (e: RuntimeException) {
                android.util.Log.w(TAG, "pairing failed: " + e.javaClass.simpleName)
                PairResult.Failed(PairFailure.UNREACHABLE)
            }
            when (result) {
                is PairResult.Paired -> {
                    runJs("window.rustydeck&&window.rustydeck.onPair&&window.rustydeck.onPair('paired','${result.pcId}')")
                    connectAgent()
                }
                is PairResult.Failed -> runJs("window.rustydeck&&window.rustydeck.onPair&&window.rustydeck.onPair('failed','${result.why.name}')")
            }
        }
    }

    private fun claimAndStore(client: PairClient, link: PairLink): PairResult {
        val granted = when (val o = client.claim(link)) {
            is ClaimOutcome.Fail -> return PairResult.Failed(o.why)
            is ClaimOutcome.Ok -> o
        }
        // The agent echoing a different certificate pin than the QR code means this is not the PC we scanned.
        val echoed = granted.granted.pin
        if (echoed != null && echoed != link.fp) return PairResult.Failed(PairFailure.CERT_MISMATCH)
        val id = PcList.idFor(link.fp)
        if (!tokens.put(id, granted.granted.token)) return PairResult.Failed(PairFailure.STORAGE)
        pairing.add(link)
        pairing.update(id) { PcList.withLastGood(it, granted.host) }
        pairing.setActive(id)
        return PairResult.Paired(id, granted.host)
    }

    override fun forgetPc(id: String): Boolean {
        if (!pairing.remove(id)) return false
        tokens.remove(id)
        connectAgent()
        return true
    }

    /** Hands off to an installed scanner (ZXing-compatible `SCAN` intent). No camera permission is needed here. */
    override fun startQrScan(): Boolean {
        val scan = Intent(SCAN_ACTION).putExtra("SCAN_MODE", "QR_CODE_MODE").putExtra("SAVE_HISTORY", false)
        if (packageManager.resolveActivity(scan, 0) == null) return false
        ui {
            try { startActivityForResult(scan, REQ_QR) }
            catch (e: android.content.ActivityNotFoundException) { android.util.Log.i(TAG, "scanner vanished") }
        }
        return true
    }

    @Deprecated("Deprecated in Java")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode != REQ_QR || resultCode != RESULT_OK) return
        val link = DeepLink.fromScan(data?.getStringExtra("SCAN_RESULT"))
        if (link == null) runJs("window.rustydeck&&window.rustydeck.onPair&&window.rustydeck.onPair('failed','BAD_LINK')") else pair(link)
    }

    override fun send(json: String) { connection?.send(json) }
    override fun closeAgent() { connection?.close() }
    override fun pageReady() {
        relay?.pageReady()
        ui { pageIsReady = true; offerPending() }
    }
    override fun ui(block: () -> Unit) = runOnUiThread(block)

    // BridgeHost: device.
    override fun battery(): JSONObject {
        val i = registerReceiver(null, android.content.IntentFilter(Intent.ACTION_BATTERY_CHANGED))
        val level = i?.getIntExtra(BatteryManager.EXTRA_LEVEL, -1) ?: -1
        val scale = i?.getIntExtra(BatteryManager.EXTRA_SCALE, -1) ?: -1
        val status = i?.getIntExtra(BatteryManager.EXTRA_STATUS, -1) ?: -1
        val o = JSONObject()
        o.put("level", if (level >= 0 && scale > 0) level * 100 / scale else JSONObject.NULL)
        o.put("charging", if (status < 0) JSONObject.NULL else status == BatteryManager.BATTERY_STATUS_CHARGING || status == BatteryManager.BATTERY_STATUS_FULL)
        return o
    }

    override fun haptic(kind: String) = ui {
        val c = if (kind == "heavy") HapticFeedbackConstants.LONG_PRESS else HapticFeedbackConstants.KEYBOARD_TAP
        webView?.performHapticFeedback(c)
    }

    override fun setBrightness(level: Int) { brightness = level; ui { applyBrightness() } }

    override fun setNight(on: Boolean) { night = on; ui { applyBrightness() } }

    private fun applyBrightness() {
        val lp = window.attributes
        lp.screenBrightness = when {
            night -> 0.02f
            brightness in 0..100 -> brightness / 100f
            else -> WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_NONE
        }
        window.attributes = lp
    }

    override fun setKeepOn(on: Boolean) = ui {
        if (on) window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        else window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    }

    override fun setOrientation(mode: String): Boolean {
        val o = Orientation.parse(mode) ?: return false
        settings.edit().putString("orientation", mode).apply()
        ui { requestedOrientation = o }
        return true
    }

    override fun setPinned(on: Boolean) = ui {
        try {
            if (on) startLockTask() else stopLockTask()
        } catch (e: RuntimeException) {
            android.util.Log.w(TAG, "screen pinning refused", e)
        }
    }

    /** Stored only; the launcher alias and boot start are not implemented yet. */
    override fun setHomeApp(on: Boolean) { settings.edit().putBoolean("homeApp", on).apply() }

    override fun setVolumeKeysPaging(on: Boolean) {
        volumePaging = on
        settings.edit().putBoolean("volumePaging", on).apply()
    }

    override fun setSensors(on: Boolean): Boolean {
        val mgr = sensorManager ?: (getSystemService(Context.SENSOR_SERVICE) as SensorManager).also { sensorManager = it }
        val light = mgr.getDefaultSensor(Sensor.TYPE_LIGHT) ?: return false
        if (!on) { stopSensors(); return true }
        if (lightListener != null) return true
        val l = object : SensorEventListener {
            private var last = -1f
            override fun onSensorChanged(e: SensorEvent) {
                val v = e.values[0]
                if (last < 0 || Math.abs(v - last) >= maxOf(5f, last * 0.2f)) {
                    last = v
                    runJs("window.rustydeck&&window.rustydeck.onSensor&&window.rustydeck.onSensor('light',$v)")
                }
            }
            override fun onAccuracyChanged(sensor: Sensor, accuracy: Int) {}
        }
        lightListener = l
        mgr.registerListener(l, light, SensorManager.SENSOR_DELAY_NORMAL)
        return true
    }

    private fun stopSensors() {
        lightListener?.let { sensorManager?.unregisterListener(it) }
        lightListener = null
    }

    override fun deviceInfo(): JSONObject = JSONObject()
        .put("model", Build.MODEL).put("androidSdk", Build.VERSION.SDK_INT).put("webview", webViewVersion())
        .put("app", "0.1.0").put("relay", relay?.mode?.name?.lowercase() ?: "eval")

    override fun openSystemSettings(kind: String): Boolean {
        val intent = when (kind) {
            "display" -> Intent(Settings.ACTION_DISPLAY_SETTINGS)
            "wifi" -> Intent(Settings.ACTION_WIFI_SETTINGS)
            "battery" -> Intent(Intent.ACTION_POWER_USAGE_SUMMARY)
            "developer" -> Intent(Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS)
            "webview" -> Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", "com.google.android.webview", null))
            "app" -> Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", packageName, null))
            else -> return false
        }
        ui {
            try { startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
            catch (e: android.content.ActivityNotFoundException) { android.util.Log.w(TAG, "no settings screen for $kind") }
        }
        return true
    }

    private fun webViewVersion(): String =
        try { if (Build.VERSION.SDK_INT >= 26) android.webkit.WebView.getCurrentWebViewPackage()?.versionName ?: "" else "" }
        catch (e: RuntimeException) { "" }

    private val screenReceiver = object : android.content.BroadcastReceiver() {
        override fun onReceive(c: Context, i: Intent) {
            val state = if (i.action == Intent.ACTION_SCREEN_OFF) "screen-off" else "screen-on"
            runJs("window.rustydeck&&window.rustydeck.onLifecycle&&window.rustydeck.onLifecycle('$state')")
        }
    }

    private fun runJs(script: String) = ui { webView?.evaluateJavascript(script, null) }

    // Lifecycle, keys, immersive mode.
    override fun onResume() {
        super.onResume()
        runJs("window.rustydeck&&window.rustydeck.onLifecycle&&window.rustydeck.onLifecycle('resumed')")
    }

    override fun onPause() {
        discovery?.stop()
        runJs("window.rustydeck&&window.rustydeck.onLifecycle&&window.rustydeck.onLifecycle('paused')")
        super.onPause()
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        if (volumePaging && (keyCode == KeyEvent.KEYCODE_VOLUME_UP || keyCode == KeyEvent.KEYCODE_VOLUME_DOWN)) {
            val key = if (keyCode == KeyEvent.KEYCODE_VOLUME_UP) "volume-up" else "volume-down"
            runJs("window.rustydeck&&window.rustydeck.onKey&&window.rustydeck.onKey('$key')")
            return true
        }
        return super.onKeyDown(keyCode, event)
    }

    override fun onKeyUp(keyCode: Int, event: KeyEvent): Boolean {
        if (volumePaging && (keyCode == KeyEvent.KEYCODE_VOLUME_UP || keyCode == KeyEvent.KEYCODE_VOLUME_DOWN)) return true
        return super.onKeyUp(keyCode, event)
    }

    @Deprecated("Deprecated in Java")
    override fun onBackPressed() {
        // The panel decides what back means; it is a wall panel, so the app does not exit.
        runJs("window.rustydeck&&window.rustydeck.onBack&&window.rustydeck.onBack()")
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) {
            @Suppress("DEPRECATION")
            window.decorView.systemUiVisibility = View.SYSTEM_UI_FLAG_LAYOUT_STABLE or
                View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION or View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN or
                View.SYSTEM_UI_FLAG_HIDE_NAVIGATION or View.SYSTEM_UI_FLAG_FULLSCREEN or
                View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
        }
    }

    override fun onDestroy() {
        try { unregisterReceiver(screenReceiver) } catch (e: IllegalArgumentException) { /* never registered */ }
        stopSensors()
        relay?.pageGone()
        connection?.shutdown()
        discovery?.stop()
        worker.shutdownNow()
        webView?.destroy()
        super.onDestroy()
    }

    private companion object {
        const val TAG = "MainActivity"
        const val SCAN_ACTION = "com.google.zxing.client.android.SCAN"
        const val REQ_QR = 41
        const val HOST = "appassets.androidplatform.net"
        const val ORIGIN = "https://$HOST"
    }
}



