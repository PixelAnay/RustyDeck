package com.projectfuel.rustydeck

import org.junit.Assert.*
import org.junit.Test

class ClaimCodecTest {
    private val tok = "t".repeat(32)

    @Test fun parsesGrant() {
        val c = ClaimCodec.parse(200, "{\"deviceId\":\"d1\",\"token\":\"$tok\",\"pin\":\"" + "ab".repeat(32) + "\"}") as Claim.Granted
        assertEquals("d1", c.deviceId)
        assertEquals(tok, c.token)
        assertEquals("ab".repeat(32), c.pin)
        assertFalse(c.toString().contains(tok))
    }

    @Test fun nonFingerprintPinIsIgnored() {
        assertNull((ClaimCodec.parse(200, "{\"deviceId\":\"d\",\"token\":\"$tok\",\"pin\":\"1234\"}") as Claim.Granted).pin)
    }

    @Test fun statusMapping() {
        assertEquals(Claim.Rejected(403), ClaimCodec.parse(403, ""))
        assertEquals(Claim.Rejected(429), ClaimCodec.parse(429, null))
        assertEquals(Claim.BadResponse, ClaimCodec.parse(500, ""))
        assertEquals(Claim.BadResponse, ClaimCodec.parse(200, "not json"))
        assertEquals(Claim.BadResponse, ClaimCodec.parse(200, "{\"deviceId\":\"d\",\"token\":\"short\"}"))
        assertEquals(Claim.BadResponse, ClaimCodec.parse(200, null))
    }

    @Test fun bodyHasCodeNameAndInfo() {
        val o = org.json.JSONObject(ClaimCodec.body("ABCD2345", "moto", "moto", 35, "0.1.0"))
        assertEquals("ABCD2345", o.getString("code"))
        assertEquals("moto", o.getString("deviceName"))
        assertEquals(35, o.getJSONObject("publicInfo").getInt("androidSdk"))
    }
}
