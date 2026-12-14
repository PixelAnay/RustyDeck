package com.projectfuel.rustydeck

import android.content.Context
import java.security.SecureRandom

/** Private storage for the USB pin and this device's key. Never exported except through UsbKeyProvider. */
class PinStore(context: Context) {
    private val prefs = context.applicationContext.getSharedPreferences("pins", Context.MODE_PRIVATE)

    fun usbPin(): String? = Pins.normalize(prefs.getString(KEY_USB_PIN, null))

    fun setUsbPin(fp: String): Boolean {
        val p = Pins.normalize(fp) ?: return false
        prefs.edit().putString(KEY_USB_PIN, p).apply()
        return true
    }

    /** 256-bit random key, created on first use. The agent reads it over adb to authenticate this device. */
    @Synchronized
    fun deviceKey(): String {
        prefs.getString(KEY_DEVICE, null)?.let { return it }
        val bytes = ByteArray(32).also { SecureRandom().nextBytes(it) }
        val hex = bytes.joinToString("") { "%02x".format(it) }
        prefs.edit().putString(KEY_DEVICE, hex).apply()
        return hex
    }

    private companion object {
        const val KEY_USB_PIN = "usb_pin"
        const val KEY_DEVICE = "device_key"
    }
}
