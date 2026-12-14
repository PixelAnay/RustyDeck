package com.projectfuel.rustydeck

import org.json.JSONException
import org.json.JSONObject

/**
 * Phone care settings (BLUEPRINT.md section 15.5). Everything is off by default except the Black theme at night.
 * Stored as JSON text in the shell preferences; [fromJson] clamps every value, so a bad document cannot produce
 * an unusable state.
 */
data class CareConfig(
    val idleDimSec: Int = 0,
    val dimLevel: Int = 15,
    val nightLevel: Int = 2,
    val scheduleOn: Boolean = false,
    val nightStartMin: Int = 22 * 60,
    val nightEndMin: Int = 7 * 60,
    val lightNight: Boolean = false,
    val lightOnLux: Float = 5f,
    val lightOffLux: Float = 20f,
    val lockNight: Boolean = false,
    val aod: Boolean = false,
    val blackAtNight: Boolean = true,
    val burnIn: Boolean = false,
    val burnInPx: Int = 2,
    val burnInMinutes: Int = 3,
    val standby: Boolean = false,
    val standbyAfterSec: Int = 60,
    val batteryReminder: Boolean = false,
    val batteryHoldMin: Int = 30,
    val batteryRepeatHours: Int = 12
) {
    /** True when the shell needs its periodic tick at all. */
    val needsTick: Boolean
        get() = idleDimSec > 0 || scheduleOn || lightNight || lockNight || aod || burnIn || standby || batteryReminder

    fun toJson(): JSONObject = JSONObject()
        .put("idleDimSec", idleDimSec).put("dimLevel", dimLevel).put("nightLevel", nightLevel)
        .put("scheduleOn", scheduleOn).put("nightStartMin", nightStartMin).put("nightEndMin", nightEndMin)
        .put("lightNight", lightNight).put("lightOnLux", lightOnLux.toDouble()).put("lightOffLux", lightOffLux.toDouble())
        .put("lockNight", lockNight).put("aod", aod).put("blackAtNight", blackAtNight)
        .put("burnIn", burnIn).put("burnInPx", burnInPx).put("burnInMinutes", burnInMinutes)
        .put("standby", standby).put("standbyAfterSec", standbyAfterSec)
        .put("batteryReminder", batteryReminder).put("batteryHoldMin", batteryHoldMin)
        .put("batteryRepeatHours", batteryRepeatHours)

    companion object {
        /** Reads `text` over `base`: keys that are missing keep the base value. Null when the text is not a JSON object. */
        fun fromJson(text: String?, base: CareConfig = CareConfig()): CareConfig? {
            if (text.isNullOrBlank() || text.length > 4096) return null
            val o = try { JSONObject(text) } catch (e: JSONException) { return null }
            fun int(k: String, d: Int, lo: Int, hi: Int) = if (o.has(k)) o.optInt(k, d).coerceIn(lo, hi) else d
            fun bool(k: String, d: Boolean) = if (o.has(k)) o.optBoolean(k, d) else d
            fun lux(k: String, d: Float) = if (o.has(k)) o.optDouble(k, d.toDouble()).toFloat().coerceIn(0f, 10_000f) else d
            val on = lux("lightOnLux", base.lightOnLux)
            // The off threshold stays above the on threshold, otherwise the light sensor would flicker the mode.
            val off = maxOf(lux("lightOffLux", base.lightOffLux), on + 1f)
            return CareConfig(
                idleDimSec = int("idleDimSec", base.idleDimSec, 0, 86_400),
                dimLevel = int("dimLevel", base.dimLevel, 1, 100),
                nightLevel = int("nightLevel", base.nightLevel, 1, 100),
                scheduleOn = bool("scheduleOn", base.scheduleOn),
                nightStartMin = int("nightStartMin", base.nightStartMin, 0, 1439),
                nightEndMin = int("nightEndMin", base.nightEndMin, 0, 1439),
                lightNight = bool("lightNight", base.lightNight),
                lightOnLux = on,
                lightOffLux = off,
                lockNight = bool("lockNight", base.lockNight),
                aod = bool("aod", base.aod),
                blackAtNight = bool("blackAtNight", base.blackAtNight),
                burnIn = bool("burnIn", base.burnIn),
                burnInPx = int("burnInPx", base.burnInPx, 1, 4),
                burnInMinutes = int("burnInMinutes", base.burnInMinutes, 1, 60),
                standby = bool("standby", base.standby),
                standbyAfterSec = int("standbyAfterSec", base.standbyAfterSec, 10, 3600),
                batteryReminder = bool("batteryReminder", base.batteryReminder),
                batteryHoldMin = int("batteryHoldMin", base.batteryHoldMin, 1, 1440),
                batteryRepeatHours = int("batteryRepeatHours", base.batteryRepeatHours, 1, 168)
            )
        }
    }
}

enum class CareMode { ACTIVE, DIM, NIGHT, STANDBY }

/** What the machine sees at one moment. `lux` and `charging` are null when the phone does not report them. */
data class CareInputs(
    val minuteOfDay: Int,
    val idleMs: Long,
    val nowMs: Long,
    val lux: Float?,
    val charging: Boolean?,
    val agentUp: Boolean,
    val pcLocked: Boolean,
    val manualNight: Boolean
)

/**
 * The outcome: `brightness` is a percent (1 to 100) or -1 to leave the panel's own level, `black` asks the panel for
 * its Black theme, `clock` shows the always-on clock instead of the panel, `keepOn` keeps the screen from timing out.
 */
data class CareDecision(val mode: CareMode, val brightness: Int, val black: Boolean, val clock: Boolean, val keepOn: Boolean) {
    fun toJson(): JSONObject = JSONObject().put("mode", mode.name.lowercase()).put("black", black).put("clock", clock)
}

object Schedule {
    /** Whether `now` (minute of day) is inside [start, end). A window that ends before it starts crosses midnight. */
    fun inWindow(now: Int, start: Int, end: Int): Boolean = when {
        start == end -> false
        start < end -> now in start until end
        else -> now >= start || now < end
    }
}

/**
 * Decides the display state. Priority: standby, night, dim, active. Keeps two pieces of state: the light sensor
 * hysteresis (on below `lightOnLux`, off above `lightOffLux`) and the moment standby conditions began.
 * Not thread safe; the controller calls it from the main thread.
 */
class CareMachine {
    private var lightNight = false
    private var unhealthySince = -1L

    /** Something touched or woke the phone: standby counts from now again. */
    fun poke(nowMs: Long) { if (unhealthySince >= 0) unhealthySince = nowMs }

    fun evaluate(cfg: CareConfig, i: CareInputs): CareDecision {
        if (cfg.lightNight && i.lux != null) {
            if (i.lux <= cfg.lightOnLux) lightNight = true else if (i.lux >= cfg.lightOffLux) lightNight = false
        } else if (!cfg.lightNight) {
            lightNight = false
        }
        val unhealthy = cfg.standby && (i.charging == false || !i.agentUp)
        if (!unhealthy) unhealthySince = -1 else if (unhealthySince < 0) unhealthySince = i.nowMs
        if (unhealthy && i.nowMs - unhealthySince >= cfg.standbyAfterSec * 1000L) {
            return CareDecision(CareMode.STANDBY, 1, black = true, clock = false, keepOn = false)
        }
        val night = i.manualNight ||
            (cfg.scheduleOn && Schedule.inWindow(i.minuteOfDay, cfg.nightStartMin, cfg.nightEndMin)) ||
            lightNight || (cfg.lockNight && i.pcLocked)
        if (night) {
            val clock = cfg.aod && i.idleMs >= TOUCH_GRACE_MS
            return CareDecision(CareMode.NIGHT, cfg.nightLevel, cfg.blackAtNight, clock, keepOn = true)
        }
        if (cfg.idleDimSec > 0 && i.idleMs >= cfg.idleDimSec * 1000L) {
            return CareDecision(CareMode.DIM, cfg.dimLevel, black = false, clock = cfg.aod, keepOn = true)
        }
        return CareDecision(CareMode.ACTIVE, -1, black = false, clock = false, keepOn = true)
    }

    companion object {
        /** At night a touch shows the panel for this long before the clock comes back. */
        const val TOUCH_GRACE_MS = 15_000L
    }
}

object BurnIn {
    private val path = listOf(0 to 0, 1 to 0, 1 to 1, 0 to 1, -1 to 1, -1 to 0, -1 to -1, 0 to -1)

    /** Pixel offset for shift number `step`: walks a ring around the origin, `px` pixels from the centre. */
    fun offset(step: Int, px: Int): Pair<Int, Int> {
        val p = path[Math.floorMod(step, path.size)]
        val n = px.coerceIn(1, 4)
        return p.first * n to p.second * n
    }
}

/** Reminder when the phone has sat at 100 % on power for a while (the tray of a desk panel is always plugged in). */
class BatteryCare {
    private var fullSince = -1L
    private var lastRemind = -1L

    /** True when a reminder should be shown now. */
    fun update(cfg: CareConfig, level: Int?, charging: Boolean?, nowMs: Long): Boolean {
        if (!cfg.batteryReminder || level == null || level < 100 || charging != true) { fullSince = -1; return false }
        if (fullSince < 0) fullSince = nowMs
        if (nowMs - fullSince < cfg.batteryHoldMin * 60_000L) return false
        if (lastRemind >= 0 && nowMs - lastRemind < cfg.batteryRepeatHours * 3_600_000L) return false
        lastRemind = nowMs
        return true
    }
}

object Vibes {
    const val MAX_ENTRIES = 20
    const val MAX_STEP_MS = 2_000L
    const val MAX_TOTAL_MS = 5_000L

    /**
     * Parses `[on, off, on, ...]` in milliseconds, with or without brackets. Returns the Android waveform
     * (starting with a 0 ms delay) or null when the text is not usable.
     */
    fun parse(text: String?): LongArray? {
        val t = text?.trim()?.removePrefix("[")?.removeSuffix("]")?.trim() ?: return null
        if (t.isEmpty() || t.length > 200) return null
        val parts = t.split(',').map { it.trim().toLongOrNull() ?: return null }
        if (parts.size > MAX_ENTRIES || parts.any { it < 0 || it > MAX_STEP_MS } || parts.sum() > MAX_TOTAL_MS || parts.sum() == 0L) return null
        return longArrayOf(0L) + parts.toLongArray()
    }
}
