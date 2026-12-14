package com.projectfuel.rustydeck

import java.security.GeneralSecurityException
import javax.crypto.Cipher
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** Seals and opens short secrets. `aad` binds a sealed value to its owner so entries cannot be swapped. */
interface Sealer {
    fun seal(plain: String, aad: String): String
    fun open(sealed: String, aad: String): String?
}

/** AES-256-GCM with a random 12 byte IV, stored as hex `iv||ciphertext`. Pure JCA, so it runs in JVM tests. */
class AesGcmSealer(private val key: () -> SecretKey) : Sealer {
    override fun seal(plain: String, aad: String): String {
        val c = Cipher.getInstance("AES/GCM/NoPadding")
        // The Android Keystore refuses a caller-chosen IV ("Caller-provided IV not permitted") for keys that
        // require randomized encryption, so let the cipher pick the IV and read it back.
        c.init(Cipher.ENCRYPT_MODE, key())
        val iv = c.iv
        if (iv == null || iv.size != IV_LEN) throw GeneralSecurityException("unexpected GCM IV length")
        c.updateAAD(aad.toByteArray(Charsets.UTF_8))
        return hex(iv + c.doFinal(plain.toByteArray(Charsets.UTF_8)))
    }
    override fun open(sealed: String, aad: String): String? {
        val raw = unhex(sealed) ?: return null
        if (raw.size <= IV_LEN) return null
        return try {
            val c = Cipher.getInstance("AES/GCM/NoPadding")
            c.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, raw.copyOfRange(0, IV_LEN)))
            c.updateAAD(aad.toByteArray(Charsets.UTF_8))
            String(c.doFinal(raw, IV_LEN, raw.size - IV_LEN), Charsets.UTF_8)
        } catch (e: GeneralSecurityException) {
            null
        }
    }

    private companion object {
        const val IV_LEN = 12
        fun hex(b: ByteArray) = b.joinToString("") { "%02x".format(it) }
        fun unhex(s: String): ByteArray? {
            if (s.length % 2 != 0 || s.isEmpty()) return null
            return try { ByteArray(s.length / 2) { s.substring(it * 2, it * 2 + 2).toInt(16).toByte() } } catch (e: NumberFormatException) { null }
        }
    }
}

/** API 21 and 22 have no AES in the Android Keystore: the value stays in app-private storage, unwrapped. */
object PlainSealer : Sealer {
    override fun seal(plain: String, aad: String) = plain
    override fun open(sealed: String, aad: String): String? = sealed
}

