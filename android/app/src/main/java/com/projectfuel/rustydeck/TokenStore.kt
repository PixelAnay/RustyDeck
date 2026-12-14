package com.projectfuel.rustydeck

import android.content.Context
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.security.GeneralSecurityException
import java.security.KeyStore
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey

/**
 * Device tokens, one per paired PC. On API 23+ each token is sealed with an AES-GCM key that lives in the
 * Android Keystore (non-exportable). API 21 and 22 cannot hold AES keys there, so the token stays in
 * app-private preferences (not readable by other apps, but readable with root or a device backup extract).
 * Tokens are never logged.
 */
class TokenStore(context: Context, sealer: Sealer? = null) {
    private val prefs = context.applicationContext.getSharedPreferences("tokens", Context.MODE_PRIVATE)
    private val sealer: Sealer = sealer ?: if (Build.VERSION.SDK_INT >= 23) AesGcmSealer(::keystoreKey) else PlainSealer
    private val tag = if (sealer == null && Build.VERSION.SDK_INT < 23) "p0:" else "k1:"

    /** Returns false when the token could not be stored (the caller must treat pairing as failed). */
    @Synchronized
    fun put(pcId: String, token: String): Boolean {
        return try {
            prefs.edit().putString(pcId, tag + sealer.seal(token, pcId)).commit()
        } catch (e: GeneralSecurityException) {
            android.util.Log.w(TAG, "token storage failed: " + e.javaClass.simpleName)
            false
        } catch (e: RuntimeException) {
            android.util.Log.w(TAG, "token storage failed: " + e.javaClass.simpleName)
            false
        }
    }

    @Synchronized
    fun get(pcId: String): String? {
        val v = prefs.getString(pcId, null) ?: return null
        if (v.length < 3) return null
        return try { sealer.open(v.substring(3), pcId) } catch (e: RuntimeException) { null }
    }

    @Synchronized
    fun remove(pcId: String) { prefs.edit().remove(pcId).apply() }

    private fun keystoreKey(): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        if (Build.VERSION.SDK_INT < 23) throw GeneralSecurityException("no keystore AES before API 23")
        val gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        gen.init(
            KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build()
        )
        return gen.generateKey()
    }

    private companion object {
        const val TAG = "TokenStore"
        const val ALIAS = "rustydeck_token_key"
    }
}
