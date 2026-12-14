package com.projectfuel.rustydeck

import org.json.JSONException
import org.json.JSONObject

/** Outcome of `POST /pair/claim`. */
sealed class Claim {
    data class Granted(val deviceId: String, val token: String, val pin: String?) : Claim() {
        override fun toString() = "Granted(deviceId=$deviceId)"
    }
    /** The agent refused: wrong, used or expired code (HTTP 4xx). */
    data class Rejected(val status: Int) : Claim()
    object BadResponse : Claim()
}

/** Request and response shapes of the claim call. Pure, so they are unit tested. */
object ClaimCodec {
    fun body(code: String, deviceName: String, model: String, sdk: Int, app: String): String =
        JSONObject().put("code", code).put("deviceName", deviceName)
            .put("publicInfo", JSONObject().put("model", model).put("androidSdk", sdk).put("app", app)).toString()

    fun parse(status: Int, body: String?): Claim {
        if (status in 400..499) return Claim.Rejected(status)
        if (status !in 200..299) return Claim.BadResponse
        return try {
            val o = JSONObject(body ?: return Claim.BadResponse)
            val id = o.optString("deviceId")
            val token = o.optString("token")
            if (id.isEmpty() || token.length < 16 || token.length > 512) return Claim.BadResponse
            Claim.Granted(id, token, Pins.normalize(o.optString("pin")))
        } catch (e: JSONException) {
            Claim.BadResponse
        }
    }
}
