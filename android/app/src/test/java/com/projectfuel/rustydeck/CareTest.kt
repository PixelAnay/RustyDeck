package com.projectfuel.rustydeck

import org.junit.Assert.*
import org.junit.Test

class CareTest {
    private fun inputs(
        minute: Int = 12 * 60, idle: Long = 0, now: Long = 1_000_000, lux: Float? = null,
        charging: Boolean? = true, agentUp: Boolean = true, locked: Boolean = false, manual: Boolean = false
    ) = CareInputs(minute, idle, now, lux, charging, agentUp, locked, manual)

    @Test fun scheduleWindowAndMidnightWrap() {
        assertTrue(Schedule.inWindow(23 * 60, 22 * 60, 7 * 60))
        assertTrue(Schedule.inWindow(3 * 60, 22 * 60, 7 * 60))
        assertFalse(Schedule.inWindow(7 * 60, 22 * 60, 7 * 60))
        assertFalse(Schedule.inWindow(12 * 60, 22 * 60, 7 * 60))
        assertTrue(Schedule.inWindow(10 * 60, 9 * 60, 17 * 60))
        assertFalse(Schedule.inWindow(17 * 60, 9 * 60, 17 * 60))
        assertFalse(Schedule.inWindow(5, 100, 100))
    }

    @Test fun activeByDefault() {
        val d = CareMachine().evaluate(CareConfig(), inputs(idle = 99_999_999))
        assertEquals(CareMode.ACTIVE, d.mode)
        assertEquals(-1, d.brightness)
        assertTrue(d.keepOn)
    }

    @Test fun idleDimsAfterTimeoutAndTouchRestores() {
        val cfg = CareConfig(idleDimSec = 30, dimLevel = 20)
        val m = CareMachine()
        assertEquals(CareMode.ACTIVE, m.evaluate(cfg, inputs(idle = 29_999)).mode)
        val dim = m.evaluate(cfg, inputs(idle = 30_000))
        assertEquals(CareMode.DIM, dim.mode)
        assertEquals(20, dim.brightness)
        assertFalse(dim.clock)
        assertEquals(CareMode.ACTIVE, m.evaluate(cfg, inputs(idle = 100)).mode)
    }

    @Test fun aodShowsClockWhenDimmed() {
        val d = CareMachine().evaluate(CareConfig(idleDimSec = 10, aod = true), inputs(idle = 11_000))
        assertEquals(CareMode.DIM, d.mode)
        assertTrue(d.clock)
    }

    @Test fun scheduleNightWithBlackTheme() {
        val cfg = CareConfig(scheduleOn = true, nightLevel = 3)
        val d = CareMachine().evaluate(cfg, inputs(minute = 23 * 60))
        assertEquals(CareMode.NIGHT, d.mode)
        assertEquals(3, d.brightness)
        assertTrue(d.black)
        assertEquals(CareMode.ACTIVE, CareMachine().evaluate(cfg, inputs(minute = 8 * 60)).mode)
        assertFalse(CareMachine().evaluate(cfg.copy(blackAtNight = false), inputs(minute = 23 * 60)).black)
    }

    @Test fun nightClockReturnsAfterTouchGrace() {
        val cfg = CareConfig(aod = true)
        val m = CareMachine()
        assertFalse(m.evaluate(cfg, inputs(manual = true, idle = CareMachine.TOUCH_GRACE_MS - 1)).clock)
        assertTrue(m.evaluate(cfg, inputs(manual = true, idle = CareMachine.TOUCH_GRACE_MS)).clock)
    }


    @Test fun lightSensorHysteresis() {
        val cfg = CareConfig(lightNight = true, lightOnLux = 5f, lightOffLux = 20f)
        val m = CareMachine()
        assertEquals(CareMode.ACTIVE, m.evaluate(cfg, inputs(lux = 50f)).mode)
        assertEquals(CareMode.NIGHT, m.evaluate(cfg, inputs(lux = 4f)).mode)
        assertEquals("between thresholds keeps night", CareMode.NIGHT, m.evaluate(cfg, inputs(lux = 12f)).mode)
        assertEquals(CareMode.ACTIVE, m.evaluate(cfg, inputs(lux = 25f)).mode)
        assertEquals("between thresholds keeps day", CareMode.ACTIVE, m.evaluate(cfg, inputs(lux = 12f)).mode)
    }

    @Test fun missingSensorOrOptionOffNeverTriggersNight() {
        assertEquals(CareMode.ACTIVE, CareMachine().evaluate(CareConfig(lightNight = true), inputs(lux = null)).mode)
        assertEquals(CareMode.ACTIVE, CareMachine().evaluate(CareConfig(), inputs(lux = 0f)).mode)
    }

    @Test fun pcLockedNightOnlyWhenEnabled() {
        assertEquals(CareMode.NIGHT, CareMachine().evaluate(CareConfig(lockNight = true), inputs(locked = true)).mode)
        assertEquals(CareMode.ACTIVE, CareMachine().evaluate(CareConfig(), inputs(locked = true)).mode)
        assertEquals(CareMode.ACTIVE, CareMachine().evaluate(CareConfig(lockNight = true), inputs(locked = false)).mode)
    }

    @Test fun nightBeatsDimAndStandbyBeatsNight() {
        val cfg = CareConfig(idleDimSec = 10, standby = true, standbyAfterSec = 60)
        val m = CareMachine()
        assertEquals(CareMode.NIGHT, m.evaluate(cfg, inputs(manual = true, idle = 20_000, now = 0)).mode)
        assertEquals(CareMode.NIGHT, m.evaluate(cfg, inputs(manual = true, idle = 20_000, now = 1_000, agentUp = false)).mode)
        assertEquals(CareMode.STANDBY, m.evaluate(cfg, inputs(manual = true, idle = 20_000, now = 61_000, agentUp = false)).mode)
    }


    @Test fun standbyAfterAgentGoneAndWakesWhenBack() {
        val cfg = CareConfig(standby = true, standbyAfterSec = 60)
        val m = CareMachine()
        assertEquals(CareMode.ACTIVE, m.evaluate(cfg, inputs(now = 0, agentUp = false)).mode)
        assertEquals(CareMode.ACTIVE, m.evaluate(cfg, inputs(now = 59_999, agentUp = false)).mode)
        val s = m.evaluate(cfg, inputs(now = 60_000, agentUp = false))
        assertEquals(CareMode.STANDBY, s.mode)
        assertFalse(s.keepOn)
        assertEquals(CareMode.ACTIVE, m.evaluate(cfg, inputs(now = 61_000, agentUp = true)).mode)
    }

    @Test fun standbyOnPowerCutNotWhenUnknown() {
        val cfg = CareConfig(standby = true, standbyAfterSec = 10)
        val m = CareMachine()
        m.evaluate(cfg, inputs(now = 0, charging = false))
        assertEquals(CareMode.STANDBY, m.evaluate(cfg, inputs(now = 10_000, charging = false)).mode)
        val unknown = CareMachine()
        unknown.evaluate(cfg, inputs(now = 0, charging = null))
        assertEquals(CareMode.ACTIVE, unknown.evaluate(cfg, inputs(now = 999_999, charging = null)).mode)
    }

    @Test fun pokeRestartsStandbyTimer() {
        val cfg = CareConfig(standby = true, standbyAfterSec = 60)
        val m = CareMachine()
        m.evaluate(cfg, inputs(now = 0, agentUp = false))
        m.poke(50_000)
        assertEquals(CareMode.ACTIVE, m.evaluate(cfg, inputs(now = 60_000, agentUp = false)).mode)
        assertEquals(CareMode.STANDBY, m.evaluate(cfg, inputs(now = 110_000, agentUp = false)).mode)
    }

    @Test fun standbyOffByDefault() {
        assertEquals(CareMode.ACTIVE, CareMachine().evaluate(CareConfig(), inputs(now = 9_999_999, agentUp = false, charging = false)).mode)
    }

    @Test fun burnInWalksRingAndStaysWithinBounds() {
        val seen = (0 until 8).map { BurnIn.offset(it, 2) }.toSet()
        assertEquals(8, seen.size)
        for (s in -20..20) {
            val (x, y) = BurnIn.offset(s, 3)
            assertTrue(Math.abs(x) <= 3 && Math.abs(y) <= 3)
        }
        assertEquals(0 to 0, BurnIn.offset(0, 4))
        assertEquals(BurnIn.offset(8, 1), BurnIn.offset(0, 1))
        assertEquals(4 to 0, BurnIn.offset(1, 99))
    }

    @Test fun batteryReminderAfterHoldThenRepeatInterval() {
        val cfg = CareConfig(batteryReminder = true, batteryHoldMin = 30, batteryRepeatHours = 12)
        val b = BatteryCare()
        val min = 60_000L
        assertFalse(b.update(cfg, 100, true, 0))
        assertFalse(b.update(cfg, 100, true, 29 * min))
        assertTrue(b.update(cfg, 100, true, 30 * min))
        assertFalse(b.update(cfg, 100, true, 31 * min))
        assertFalse(b.update(cfg, 100, true, 30 * min + 11 * 60 * min))
        assertTrue(b.update(cfg, 100, true, 30 * min + 12 * 60 * min))
    }

    @Test fun batteryReminderResetsWhenUnplugged() {
        val cfg = CareConfig(batteryReminder = true, batteryHoldMin = 10)
        val b = BatteryCare()
        val min = 60_000L
        b.update(cfg, 100, true, 0)
        b.update(cfg, 99, true, 5 * min)
        assertFalse(b.update(cfg, 100, true, 12 * min))
        assertTrue(b.update(cfg, 100, true, 22 * min))
        assertFalse(BatteryCare().update(cfg, null, true, 99 * min))
        assertFalse(BatteryCare().update(CareConfig(), 100, true, 99 * min))
    }

    @Test fun configRoundTripAndClamping() {
        val c = CareConfig(idleDimSec = 45, aod = true, burnIn = true, nightStartMin = 1300)
        assertEquals(c, CareConfig.fromJson(c.toJson().toString()))
        val clamped = CareConfig.fromJson("""{"dimLevel":500,"burnInPx":9,"nightStartMin":-5,"lightOnLux":30,"lightOffLux":10,"idleDimSec":-1}""")!!
        assertEquals(100, clamped.dimLevel)
        assertEquals(4, clamped.burnInPx)
        assertEquals(0, clamped.nightStartMin)
        assertEquals(0, clamped.idleDimSec)
        assertTrue(clamped.lightOffLux > clamped.lightOnLux)
    }

    @Test fun configPartialMergeAndRejects() {
        val base = CareConfig(aod = true, idleDimSec = 20)
        val merged = CareConfig.fromJson("""{"idleDimSec":60}""", base)!!
        assertEquals(60, merged.idleDimSec)
        assertTrue(merged.aod)
        assertNull(CareConfig.fromJson("not json"))
        assertNull(CareConfig.fromJson(""))
        assertNull(CareConfig.fromJson("[1,2]"))
        assertNull(CareConfig.fromJson("{".repeat(5000)))
    }

    @Test fun needsTickOnlyWhenAFeatureIsOn() {
        assertFalse(CareConfig().needsTick)
        assertTrue(CareConfig(burnIn = true).needsTick)
        assertTrue(CareConfig(idleDimSec = 5).needsTick)
    }

    @Test fun vibrationPatternParsing() {
        assertArrayEquals(longArrayOf(0, 200, 100, 200), Vibes.parse("[200,100,200]"))
        assertArrayEquals(longArrayOf(0, 50), Vibes.parse(" 50 "))
        assertNull(Vibes.parse(null))
        assertNull(Vibes.parse(""))
        assertNull(Vibes.parse("[]"))
        assertNull(Vibes.parse("[a,b]"))
        assertNull(Vibes.parse("[-1,5]"))
        assertNull(Vibes.parse("[0,0]"))
        assertNull(Vibes.parse("[2001]"))
        assertNull(Vibes.parse("[2000,2000,2000]"))
        assertNull(Vibes.parse((1..21).joinToString(",") { "1" }))
    }

    @Test fun routeKindAndInfoJson() {
        val pin = "ab".repeat(32)
        assertEquals("usb", Route(Routes.USB_URL, pin, "k").kind)
        assertEquals("wifi", Route("wss://10.0.0.2:47601/ws", pin, host = "10.0.0.2").kind)
        assertEquals("dev", Route(Routes.DEV_DEFAULT, null).kind)
        val j = RouteInfo("up", "wifi", "10.0.0.2", 3).toJson()
        assertEquals("up", j.getString("state"))
        assertEquals("10.0.0.2", j.getString("host"))
        assertEquals(3, j.getInt("candidates"))
        assertTrue(RouteInfo("idle").toJson().isNull("kind"))
    }

    @Test fun failoverResetSkipsBackoff() {
        val f = Failover()
        val r = listOf(Route("wss://a/ws", null))
        f.begin(r); f.next(); f.next()
        assertTrue(f.begin(r) > 0)
        f.reset()
        assertEquals(0L, f.begin(r))
    }
}
