package com.projectfuel.rustydeck

import android.content.pm.ActivityInfo
import org.junit.Assert.*
import org.junit.Test

class OrientationTest {
    @Test fun knownModes() {
        assertEquals(ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE, Orientation.parse("landscape"))
        assertEquals(ActivityInfo.SCREEN_ORIENTATION_PORTRAIT, Orientation.parse("portrait"))
        assertEquals(ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED, Orientation.parse("auto"))
    }

    @Test fun unknownModeIsNull() {
        assertNull(Orientation.parse("diagonal"))
        assertNull(Orientation.parse(null))
    }
}
