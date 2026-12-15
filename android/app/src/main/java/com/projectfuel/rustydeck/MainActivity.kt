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
import android.view.Gravity
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.ViewGroup
import android.view.View
import android.view.WindowManager
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import android.widget.TextClock
import android.widget.TextView
import android.content.ComponentName
import android.content.pm.PackageManager
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import android.os.Vibrator
import android.os.VibrationEffect
import androidx.webkit.WebViewAssetLoader
import org.json.JSONObject
import java.io.ByteArrayInputStream

/** Single Activity: hosts the panel in a WebView and owns the agent connection. */
class MainActivity : Activity(), BridgeHost, CareSink {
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
    private lateinit var care: CareController
    private var stage: FrameLayout? = null
    private var clockView: View? = null
    private var careBrightness = -1
    private var panelKeepOn = true
    private var careKeepOn = true
    private var swallowing = false
    private var pinApplied = false
    private val mainHandler = Handler(Looper.getMainLooper())
    private var careLight: SensorEventListener? = null
    private val careTick = object : Runnable {
        override fun run() {
            care.tick()
            if (care.config.needsTick) mainHandler.postDelayed(this, TICK_MS)
        }
    }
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
        care = CareController(settings, this, SystemClock::elapsedRealtime, ::minuteOfDay)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        registerReceiver(powerReceiver, android.content.IntentFilter().apply {
            addAction(Intent.ACTION_POWER_CONNECTED)
            addAction(Intent.ACTION_POWER_DISCONNECTED)
        })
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
                assetRoute(request) ?: assets.shouldInterceptRequest(request.url) ?: blocked()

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
        val conn = AgentConnection(rel, ::rememberGoodHost, ::agentState)
        relay = rel
        connection = conn
        view.addJavascriptInterface(Bridge(this), "RustyDeckNative")
        webView = view
        val st = FrameLayout(this)
        st.addView(view, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        val clock = TextClock(this).apply {
            setBackgroundColor(Color.BLACK)
            setTextColor(Color.parseColor("#8A8D93"))
            gravity = Gravity.CENTER
            textSize = 72f
            typeface = android.graphics.Typeface.create("sans-serif-light", android.graphics.Typeface.NORMAL)
            visibility = View.GONE
            isClickable = true
        }
        st.addView(clock, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        stage = st
        clockView = clock
        setContentView(st)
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

    /** Fonts and artwork: native fetches them over the pinned link. Null means the request is not an asset request. */
    private fun assetRoute(request: WebResourceRequest): WebResourceResponse? {
        val url = request.url
        if (url.scheme != "https" || url.host != HOST || url.encodedPath?.startsWith("/asset/") != true) return null
        val path = AssetPolicy.validPath(url.encodedPath)
        val result = if (request.method != "GET" || path == null) AssetResult.fail(404)
            else connection?.fetchAsset(path) ?: AssetResult.fail(404)
        val headers = HashMap<String, String>()
        headers["X-Content-Type-Options"] = "nosniff"
        headers["Cache-Control"] = if (result.status == 200) AssetPolicy.CACHE_CONTROL else "no-store"
        val reason = when (result.status) { 200 -> "OK"; 404 -> "Not Found"; 413 -> "Too Large"; 415 -> "Unsupported Media Type"; else -> "Bad Gateway" }
        return WebResourceResponse(result.mime ?: "text/plain", null, result.status, reason, headers, ByteArrayInputStream(result.bytes))
    }

    private fun blocked() = WebResourceResponse("text/plain", "utf-8", 403, "Blocked", emptyMap(), ByteArrayInputStream(ByteArray(0)))

    // BridgeHost: connection.
    override fun connectAgent() = connectNow(false)

    /** `immediate` skips the failover backoff: used when discovery found a new address while the link is down. */
    private fun connectNow(immediate: Boolean) {
        // Debug builds only: any app can send this extra, and the route it names is not pinned.
        val debuggable = (applicationInfo.flags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE) != 0
        val intentUrl = DeepLink.overrideAllowed(debuggable, intent?.getStringExtra("agent"))
        val active = pairing.active()
        val token = active?.let { tokens.get(it.id) }
        connection?.connect(Routes.candidates(intentUrl, pins.usbPin(), active, pins.deviceKey(), token), immediate)
        if (active != null) ui { discovery().start() }
    }

    private fun discovery(): Discovery = discovery ?: Discovery(this) { f ->
        val pc = Mdns.match(pairing.list(), f) ?: return@Discovery
        val h = f.host
        if (pc.hosts.firstOrNull() != h || pc.port != f.port) {
            pairing.update(pc.id) { PcList.withHost(it, h, f.port) }
            // A moved PC while the link is down: try the new address now instead of waiting out the backoff.
            if (!care.agentUp && pc.id == pairing.active()?.id) connectNow(true)
        }
    }.also { discovery = it }

    private fun agentState(up: Boolean) {
        val was = care.agentUp
        care.agentUp = up
        ui { if (up && !was && care.config.standby) care.wake() else care.tick() }
    }

    private fun minuteOfDay(): Int {
        val c = java.util.Calendar.getInstance()
        return c.get(java.util.Calendar.HOUR_OF_DAY) * 60 + c.get(java.util.Calendar.MINUTE)
    }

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

    override fun setBrightness(level: Int) { brightness = BrightnessPolicy.clamp(level); ui { applyBrightness() } }

    override fun setNight(on: Boolean) { care.manualNight = on; ui { care.tick() } }

    private fun applyBrightness() {
        val lp = window.attributes
        lp.screenBrightness = when {
            careBrightness in 1..100 -> careBrightness / 100f
            brightness in 0..100 -> brightness / 100f
            else -> WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_NONE
        }
        window.attributes = lp
    }

    override fun setKeepOn(on: Boolean) = ui { panelKeepOn = on; applyKeepOn() }

    private fun applyKeepOn() {
        if (panelKeepOn && careKeepOn) window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        else window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    }

    override fun setOrientation(mode: String): Boolean {
        val o = Orientation.parse(mode) ?: return false
        settings.edit().putString("orientation", mode).apply()
        ui { requestedOrientation = o }
        return true
    }

    override fun setPinned(on: Boolean) = ui {
        settings.edit().putBoolean("pinned", on).apply()
        try {
            if (on) startLockTask() else stopLockTask()
        } catch (e: RuntimeException) {
            android.util.Log.w(TAG, "screen pinning refused", e)
        }
    }

    /**
     * Turns the launcher alias on or off. Once on, Android offers RustyDeck as a home app; the user picks it
     * (openSystemSettings("home")). Without a choice by the user nothing changes.
     */
    override fun setHomeApp(on: Boolean) {
        settings.edit().putBoolean("homeApp", on).apply()
        try {
            packageManager.setComponentEnabledSetting(
                ComponentName(packageName, "$packageName.HomeAlias"),
                if (on) PackageManager.COMPONENT_ENABLED_STATE_ENABLED else PackageManager.COMPONENT_ENABLED_STATE_DISABLED,
                PackageManager.DONT_KILL_APP
            )
        } catch (e: RuntimeException) {
            android.util.Log.w(TAG, "home alias not changed", e)
        }
    }

    override fun setStartOnBoot(on: Boolean) { BootReceiver.set(settings, on) }

    // BridgeHost: connection display, notifications, phone care.
    override fun route(): JSONObject = (connection?.info ?: RouteInfo("idle")).toJson()

    override fun vibrate(pattern: String): Boolean {
        val p = Vibes.parse(pattern) ?: return false
        val v = getSystemService(Context.VIBRATOR_SERVICE) as? Vibrator ?: return false
        if (!v.hasVibrator()) return false
        try {
            if (Build.VERSION.SDK_INT >= 26) v.vibrate(VibrationEffect.createWaveform(p, -1))
            else @Suppress("DEPRECATION") v.vibrate(p, -1)
        } catch (e: RuntimeException) {
            android.util.Log.w(TAG, "vibrate refused", e)
            return false
        }
        return true
    }

    override fun wake() { ui { care.wake() } }

    override fun careSettings(): JSONObject = care.config.toJson()

    override fun setCareSettings(json: String): Boolean {
        val c = CareConfig.fromJson(json, care.config) ?: return false
        ui { care.update(c); syncCareLight(); scheduleCare() }
        return true
    }

    override fun careState(): JSONObject = care.decision.toJson()

    override fun setPcLocked(on: Boolean) { care.pcLocked = on; ui { care.tick() } }

    private fun scheduleCare() {
        mainHandler.removeCallbacks(careTick)
        if (care.config.needsTick) mainHandler.postDelayed(careTick, TICK_MS)
    }

    /** The care light sensor is separate from the panel one (`sensors`): it only stores the last lux for the night rule. */
    private fun syncCareLight() {
        val mgr = sensorManager ?: (getSystemService(Context.SENSOR_SERVICE) as SensorManager).also { sensorManager = it }
        if (!care.wantsLight) { stopCareLight(); care.lux = null; return }
        if (careLight != null) return
        val sensor = mgr.getDefaultSensor(Sensor.TYPE_LIGHT) ?: return
        val l = object : SensorEventListener {
            override fun onSensorChanged(e: SensorEvent) { care.lux = e.values[0] }
            override fun onAccuracyChanged(sensor: Sensor, accuracy: Int) {}
        }
        careLight = l
        mgr.registerListener(l, sensor, SensorManager.SENSOR_DELAY_NORMAL)
    }

    private fun stopCareLight() {
        careLight?.let { sensorManager?.unregisterListener(it) }
        careLight = null
    }

    // CareSink.
    override fun applyCare(brightnessPercent: Int, keepOn: Boolean, clock: Boolean) {
        careBrightness = brightnessPercent
        careKeepOn = keepOn
        applyBrightness()
        applyKeepOn()
        clockView?.visibility = if (clock) View.VISIBLE else View.GONE
    }

    override fun applyBurnIn(dx: Int, dy: Int) {
        stage?.translationX = dx.toFloat()
        stage?.translationY = dy.toFloat()
    }

    override fun emitCare(json: String) =
        runJs("window.rustydeck&&window.rustydeck.onCare&&window.rustydeck.onCare($json)")

    override fun emitBatteryCare() =
        runJs("window.rustydeck&&window.rustydeck.onBatteryCare&&window.rustydeck.onBatteryCare()")

    /** Lights the screen for a few seconds; the keep-on flag then holds it. Needs the WAKE_LOCK permission. */
    @Suppress("DEPRECATION") // SCREEN_BRIGHT_WAKE_LOCK with ACQUIRE_CAUSES_WAKEUP is the only way to wake the screen on API 21 to 26.
    override fun wakeScreen() {
        try {
            val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
            val lock = pm.newWakeLock(
                PowerManager.SCREEN_BRIGHT_WAKE_LOCK or PowerManager.ACQUIRE_CAUSES_WAKEUP or PowerManager.ON_AFTER_RELEASE,
                "rustydeck:wake"
            )
            lock.acquire(3_000)
        } catch (e: RuntimeException) {
            android.util.Log.w(TAG, "wake refused", e)
        }
    }

    /** Level and whether the phone is on power (any source). "Plugged" is used, not the charging status: some phones report not-charging at a battery-protection limit. */
    override fun batteryState(): Pair<Int?, Boolean?> {
        val i = registerReceiver(null, android.content.IntentFilter(Intent.ACTION_BATTERY_CHANGED)) ?: return null to null
        val level = i.getIntExtra(BatteryManager.EXTRA_LEVEL, -1)
        val scale = i.getIntExtra(BatteryManager.EXTRA_SCALE, -1)
        val plugged = i.getIntExtra(BatteryManager.EXTRA_PLUGGED, -1)
        return (if (level >= 0 && scale > 0) level * 100 / scale else null) to (if (plugged < 0) null else plugged != 0)
    }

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
            "home" -> Intent(Settings.ACTION_HOME_SETTINGS)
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

    private val powerReceiver = object : android.content.BroadcastReceiver() {
        override fun onReceive(c: Context, i: Intent) {
            // Docking the phone wakes it from standby; pulling the cable lets the standby timer start.
            if (i.action == Intent.ACTION_POWER_CONNECTED && care.config.standby) care.wake() else care.tick()
        }
    }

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
        care.touch()
        syncCareLight()
        scheduleCare()
        if (!pinApplied && settings.getBoolean("pinned", false)) {
            pinApplied = true
            try { startLockTask() } catch (e: RuntimeException) { android.util.Log.w(TAG, "screen pinning refused", e) }
        }
        runJs("window.rustydeck&&window.rustydeck.onLifecycle&&window.rustydeck.onLifecycle('resumed')")
    }

    override fun onPause() {
        discovery?.stop()
        mainHandler.removeCallbacks(careTick)
        stopCareLight()
        runJs("window.rustydeck&&window.rustydeck.onLifecycle&&window.rustydeck.onLifecycle('paused')")
        super.onPause()
    }

    override fun dispatchTouchEvent(ev: MotionEvent): Boolean {
        val action = ev.actionMasked
        if (action == MotionEvent.ACTION_DOWN) {
            // The tap that wakes a dimmed screen or the clock must not press a widget underneath.
            swallowing = care.swallowsTouch()
            care.touch()
        } else if (action == MotionEvent.ACTION_UP) {
            care.touch()
        }
        if (swallowing) {
            if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) swallowing = false
            return true
        }
        return super.dispatchTouchEvent(ev)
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
        try { unregisterReceiver(powerReceiver) } catch (e: IllegalArgumentException) { /* never registered */ }
        mainHandler.removeCallbacks(careTick)
        stopCareLight()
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
        const val TICK_MS = 5_000L
        const val SCAN_ACTION = "com.google.zxing.client.android.SCAN"
        const val REQ_QR = 41
        const val HOST = "appassets.androidplatform.net"
        const val ORIGIN = "https://$HOST"
    }
}




