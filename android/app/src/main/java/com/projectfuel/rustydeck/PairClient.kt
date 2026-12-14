package com.projectfuel.rustydeck

import okhttp3.HttpUrl
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import java.io.IOException
import java.util.concurrent.TimeUnit
import javax.net.ssl.SSLException

/** Why a pairing attempt ended. The page maps these to messages. */
enum class PairFailure { BAD_LINK, UNREACHABLE, CERT_MISMATCH, CODE_REJECTED, BAD_RESPONSE, STORAGE }

sealed class PairResult {
    data class Paired(val pcId: String, val host: String) : PairResult()
    data class Failed(val why: PairFailure) : PairResult()
}

sealed class ClaimOutcome {
    data class Ok(val granted: Claim.Granted, val host: String) : ClaimOutcome()
    data class Fail(val why: PairFailure) : ClaimOutcome()
}

/** Claims a pairing code over HTTPS with the certificate pinned to the QR fingerprint. Blocking; call off the main thread. */
class PairClient(private val model: String, private val sdk: Int, private val app: String) {
    private val json = "application/json".toMediaType()

    fun claim(link: PairLink): ClaimOutcome {
        val trust = PinningTrustManager { link.fp }
        val client = OkHttpClient.Builder()
            .sslSocketFactory(trust.socketFactory(), trust)
            .hostnameVerifier { _, _ -> true }
            .connectTimeout(4, TimeUnit.SECONDS)
            .callTimeout(10, TimeUnit.SECONDS)
            .retryOnConnectionFailure(false)
            .build()
        val body = ClaimCodec.body(link.code, model, model, sdk, app).toRequestBody(json)
        var failure = PairFailure.UNREACHABLE
        try {
            for (host in link.hosts) {
                val url = HttpUrl.Builder().scheme("https").host(host).port(link.port).addPathSegments("pair/claim").build()
                try {
                    client.newCall(Request.Builder().url(url).post(body).build()).execute().use { r ->
                        val text = r.peekBody(MAX_BODY).string()
                        when (val c = ClaimCodec.parse(r.code, text)) {
                            is Claim.Granted -> return ClaimOutcome.Ok(c, host)
                            is Claim.Rejected -> return ClaimOutcome.Fail(PairFailure.CODE_REJECTED)
                            Claim.BadResponse -> failure = PairFailure.BAD_RESPONSE
                        }
                    }
                } catch (e: SSLException) {
                    // A different certificate answered on this address: not the PC in the QR code.
                    failure = PairFailure.CERT_MISMATCH
                } catch (e: IOException) {
                    android.util.Log.i(TAG, "claim failed on a host: " + e.javaClass.simpleName)
                }
            }
        } finally {
            client.dispatcher.executorService.shutdown()
            client.connectionPool.evictAll()
        }
        return ClaimOutcome.Fail(failure)
    }

    private companion object {
        const val TAG = "PairClient"
        const val MAX_BODY = 8192L
    }
}

