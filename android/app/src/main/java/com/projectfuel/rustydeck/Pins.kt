package com.projectfuel.rustydeck

import java.security.MessageDigest

/** Certificate pin helpers. A pin is the lowercase hex SHA-256 of the leaf certificate DER (BLUEPRINT 10.4). */
object Pins {
    private val HEX64 = Regex("^[0-9a-f]{64}$")

    /** Accepts `AB:CD:...`, spaced or plain hex in any case. Returns 64 lowercase hex chars, or null if invalid. */
    fun normalize(input: String?): String? {
        if (input == null) return null
        val cleaned = input.trim().replace(":", "").replace(" ", "").lowercase()
        return if (HEX64.matches(cleaned)) cleaned else null
    }

    fun sha256Hex(der: ByteArray): String =
        MessageDigest.getInstance("SHA-256").digest(der).joinToString("") { "%02x".format(it) }

    fun matches(pin: String?, der: ByteArray): Boolean {
        val want = normalize(pin) ?: return false
        return MessageDigest.isEqual(want.toByteArray(), sha256Hex(der).toByteArray())
    }

    /** First 8 hex characters as `AB12 CD34`, the code the user compares with the editor. */
    fun checkCode(pin: String): String {
        val p = normalize(pin) ?: return ""
        return p.substring(0, 4).uppercase() + " " + p.substring(4, 8).uppercase()
    }
}
