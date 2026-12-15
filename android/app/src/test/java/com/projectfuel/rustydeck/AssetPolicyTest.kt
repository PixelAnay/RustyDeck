package com.projectfuel.rustydeck

import org.junit.Assert.*
import org.junit.Test

class AssetPolicyTest {
    @Test fun acceptsArtworkAndFontPaths() {
        assertEquals("/asset/abc123", AssetPolicy.validPath("/asset/abc123"))
        assertEquals("/asset/font/My-Font_1.woff2", AssetPolicy.validPath("/asset/font/My-Font_1.woff2"))
    }

    @Test fun rejectsEverythingElse() {
        for (p in listOf(null, "", "/", "/asset", "/asset/", "/asset/font/", "/asset/a/b", "/asset/font/a/b",
            "/asset/..", "/asset/.", "/asset/font/..", "/asset/%2e%2e", "/asset/a%20b", "/asset/a b",
            "/api/config", "/ws", "/panel/index.html", "/Asset/x", "//asset/x", "/asset/x/", "/asset/fonts/x",
            "/asset/x\n", "/asset/x?y=1", "/asset/a\\b")) {
            assertNull("path $p", AssetPolicy.validPath(p))
        }
    }

    @Test fun contentTypeAllowList() {
        for (t in listOf("image/png", "image/jpeg", "image/webp", "font/woff2", "font/woff", "font/ttf", "font/otf")) {
            assertEquals(t, AssetPolicy.allowedType(t))
        }
        assertEquals("image/png", AssetPolicy.allowedType(" Image/PNG ; charset=binary"))
    }

    @Test fun contentTypeRejects() {
        for (t in listOf(null, "", "text/html", "image/svg+xml", "application/json", "application/octet-stream", "image/gif", "font/sfnt")) {
            assertNull("type $t", AssetPolicy.allowedType(t))
        }
    }

    @Test fun upstreamStatusMapping() {
        assertEquals(200, AssetPolicy.statusFor(200))
        assertEquals(404, AssetPolicy.statusFor(404))
        for (s in listOf(204, 301, 401, 403, 500, 503)) assertEquals(502, AssetPolicy.statusFor(s))
    }

    @Test fun brightnessClamp() {
        assertEquals(-1, BrightnessPolicy.clamp(-1))
        assertEquals(-1, BrightnessPolicy.clamp(-50))
        assertEquals(1, BrightnessPolicy.clamp(0))
        assertEquals(40, BrightnessPolicy.clamp(40))
        assertEquals(100, BrightnessPolicy.clamp(250))
    }
}
