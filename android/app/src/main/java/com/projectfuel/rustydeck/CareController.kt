package com.projectfuel.rustydeck

import android.content.SharedPreferences

/** What the controller needs from the screen. Every call arrives on the main thread. */
interface CareSink {
    fun applyCare(brightnessPercent: Int, keepOn: Boolean, clock: Boolean)
    fun applyBurnIn(dx: Int, dy: Int)
    fun emitCare(json: String)
    fun emitBatteryCare()
    fun wakeScreen()
    fun batteryState(): Pair<Int?, Boolean?>
}

/**
 * Glue between the pure [CareMachine] and the activity: holds the settings (persisted), the inputs that arrive
 * from outside (light sensor, PC lock, agent link, touches) and applies a decision only when it changes.
 * Main thread only, except the `@Volatile` input setters.
 */
class CareController(
    private val prefs: SharedPreferences,
    private val sink: CareSink,
    private val now: () -> Long,
    private val minuteOfDay: () -> Int
) {
    var config: CareConfig = CareConfig.fromJson(prefs.getString(KEY, null)) ?: CareConfig()
        private set
    private val machine = CareMachine()
    private val battery = BatteryCare()
    @Volatile var agentUp = false
    @Volatile var lux: Float? = null
    @Volatile var pcLocked = false
    @Volatile var manualNight = false
    private var lastTouch = now()
    private var burnStep = 0
    private var lastBurnAt = now()
    private var lastBurnPx = 0
    var decision = CareDecision(CareMode.ACTIVE, -1, black = false, clock = false, keepOn = true)
        private set

    val wantsLight: Boolean get() = config.lightNight

    /** True when a tap should only wake the screen and not reach the panel underneath. */
    fun swallowsTouch(): Boolean = decision.mode == CareMode.DIM || decision.mode == CareMode.STANDBY || decision.clock

    fun update(newConfig: CareConfig) {
        config = newConfig
        prefs.edit().putString(KEY, newConfig.toJson().toString()).apply()
        if (!newConfig.burnIn) { lastBurnPx = 0; sink.applyBurnIn(0, 0) }
        tick()
    }

    fun touch() {
        lastTouch = now()
        machine.poke(lastTouch)
        if (decision.mode != CareMode.ACTIVE) tick()
    }

    /** A notification or a returning agent asks for the screen: light it and restart the idle and standby timers. */
    fun wake() {
        touch()
        sink.wakeScreen()
        tick()
    }

    /** Re-evaluates now. Called by the activity's timer and after any input change. */
    fun tick() {
        val t = now()
        val (level, charging) = sink.batteryState()
        val d = machine.evaluate(
            config,
            CareInputs(minuteOfDay(), t - lastTouch, t, lux, charging, agentUp, pcLocked, manualNight)
        )
        if (d != decision) {
            val modeChanged = d.mode != decision.mode || d.black != decision.black || d.clock != decision.clock
            decision = d
            sink.applyCare(d.brightness, d.keepOn, d.clock)
            if (modeChanged) sink.emitCare(d.toJson().toString())
        }
        if (config.burnIn) {
            if (t - lastBurnAt >= config.burnInMinutes * 60_000L || lastBurnPx != config.burnInPx) {
                lastBurnAt = t
                lastBurnPx = config.burnInPx
                val (dx, dy) = BurnIn.offset(burnStep++, config.burnInPx)
                sink.applyBurnIn(dx, dy)
            }
        }
        if (battery.update(config, level, charging, t)) sink.emitBatteryCare()
    }

    private companion object { const val KEY = "care" }
}
