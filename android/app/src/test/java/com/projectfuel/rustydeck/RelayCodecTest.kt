package com.projectfuel.rustydeck

import org.junit.Assert.*
import org.junit.Test

class RelayCodecTest {
    @Test fun portNeedsSdk23FeatureAndAck() {
        assertEquals(RelayMode.PORT, RelayCodec.chooseMode(23, true, true))
        assertEquals(RelayMode.PORT, RelayCodec.chooseMode(34, true, true))
        assertEquals(RelayMode.EVAL, RelayCodec.chooseMode(22, true, true))
        assertEquals(RelayMode.EVAL, RelayCodec.chooseMode(21, true, true))
        assertEquals(RelayMode.EVAL, RelayCodec.chooseMode(30, false, true))
        assertEquals(RelayMode.EVAL, RelayCodec.chooseMode(30, true, false))
    }

    @Test fun scriptsForEvents() {
        assertEquals("window.__rdOpen&&window.__rdOpen()", RelayCodec.toScript(RelayCodec.open()))
        assertEquals("window.__rdClose&&window.__rdClose()", RelayCodec.toScript(RelayCodec.close()))
        assertEquals("window.__rdMessage&&window.__rdMessage(\"{\\\"t\\\":1}\")", RelayCodec.toScript(RelayCodec.message("{\"t\":1}")))
        assertNull(RelayCodec.toScript("x"))
        assertNull(RelayCodec.toScript(""))
    }

    @Test fun byeFrameIsRelayedUnchanged() {
        val bye = "{\"t\":\"bye\",\"reason\":\"revoked\"}"
        val event = RelayCodec.message(bye)
        assertEquals("m$bye", event)
        // Port path carries the event as is; the script path embeds the frame as a JS string that parses back to the frame.
        assertEquals("window.__rdMessage&&window.__rdMessage(\"{\\\"t\\\":\\\"bye\\\",\\\"reason\\\":\\\"revoked\\\"}\")", RelayCodec.toScript(event))
    }

    @Test fun quoteEscapesDangerousCharacters() {
        assertEquals("\"a\\nb\\\\c\\u003c/script>\"", RelayCodec.jsQuote("a\nb\\c</script>"))
        assertEquals("\"\\u2028\\u2029\\u0001\"", RelayCodec.jsQuote("\u2028\u2029\u0001"))
    }
}
