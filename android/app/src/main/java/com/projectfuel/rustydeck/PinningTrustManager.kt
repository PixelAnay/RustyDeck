package com.projectfuel.rustydeck

import android.annotation.SuppressLint
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocketFactory
import javax.net.ssl.X509TrustManager

/**
 * Trusts exactly one leaf certificate, identified by its SHA-256. No chain or hostname validation:
 * the pin is stronger and the agent's address changes (BLUEPRINT 10.4). With no pin, every handshake fails.
 */
@SuppressLint("CustomX509TrustManager")
class PinningTrustManager(private val pin: () -> String?) : X509TrustManager {
    override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String) {
        throw CertificateException("client certificates are not used")
    }

    override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String) {
        if (chain.isEmpty()) throw CertificateException("empty certificate chain")
        if (!Pins.matches(pin(), chain[0].encoded)) throw CertificateException("agent certificate does not match the pin")
    }

    override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()

    fun socketFactory(): SSLSocketFactory {
        val ctx = SSLContext.getInstance("TLS")
        ctx.init(null, arrayOf(this), null)
        return ctx.socketFactory
    }
}

