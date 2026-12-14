package com.projectfuel.rustydeck

import android.content.pm.ActivityInfo

object Orientation {
    /** Maps a bridge mode name to an ActivityInfo screen orientation, or null for an unknown name. */
    fun parse(mode: String?): Int? = when (mode) {
        "auto" -> ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
        "sensor" -> ActivityInfo.SCREEN_ORIENTATION_SENSOR
        "portrait" -> ActivityInfo.SCREEN_ORIENTATION_PORTRAIT
        "landscape" -> ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE
        "reverse-landscape" -> ActivityInfo.SCREEN_ORIENTATION_REVERSE_LANDSCAPE
        "reverse-portrait" -> ActivityInfo.SCREEN_ORIENTATION_REVERSE_PORTRAIT
        else -> null
    }
}
