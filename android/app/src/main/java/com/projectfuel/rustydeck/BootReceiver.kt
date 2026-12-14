package com.projectfuel.rustydeck

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences

/**
 * Starts the panel after the phone boots, when the owner asked for it (`setStartOnBoot`).
 * On Android 10 and later the system blocks activity starts from the background, with an exception for the
 * default home app: so this works reliably only together with the home alias (`setHomeApp`).
 */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != Intent.ACTION_BOOT_COMPLETED) return
        val prefs = context.getSharedPreferences("shell", Context.MODE_PRIVATE)
        if (!prefs.getBoolean(KEY, false)) return
        try {
            context.startActivity(Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        } catch (e: RuntimeException) {
            android.util.Log.w("BootReceiver", "start on boot refused: " + e.javaClass.simpleName)
        }
    }

    companion object {
        const val KEY = "startOnBoot"
        fun set(prefs: SharedPreferences, on: Boolean) { prefs.edit().putBoolean(KEY, on).apply() }
    }
}
