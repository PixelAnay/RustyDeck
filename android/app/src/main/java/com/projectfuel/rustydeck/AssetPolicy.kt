package com.projectfuel.rustydeck

/** Pure rules for the asset route (fonts and artwork the page asks for; native fetches them over the pinned link). */
object AssetPolicy {
    const val MAX_BYTES = 8 * 1024 * 1024
    const val CACHE_CONTROL = "private, max-age=300"
    private val PATH = Regex("^/asset/(font/)?([A-Za-z0-9._-]+)$")
    private val TYPES = setOf(
        "image/png", "image/jpeg", "image/webp",
        "font/woff2", "font/woff", "font/ttf", "font/otf"
    )

    /** The path to fetch, or null when the request is not one of the two allowed shapes. Query and fragment are never forwarded. */
    fun validPath(encodedPath: String?): String? {
        val p = encodedPath ?: return null
        val m = PATH.matchEntire(p) ?: return null
        if (m.groupValues[2].all { it == '.' }) return null
        return p
    }

    /** The bare MIME type when the allow-list accepts the upstream Content-Type header, else null. */
    fun allowedType(contentType: String?): String? {
        val t = contentType?.substringBefore(';')?.trim()?.lowercase() ?: return null
        return if (t in TYPES) t else null
    }

    /** The status the page sees for a given upstream status: 404 stays 404, other failures are 502. */
    fun statusFor(upstream: Int): Int = when (upstream) {
        200 -> 200
        404 -> 404
        else -> 502
    }
}

/** A finished asset answer. `bytes` is empty for every non-200 status. */
class AssetResult(val status: Int, val mime: String?, val bytes: ByteArray) {
    companion object {
        fun fail(status: Int) = AssetResult(status, null, ByteArray(0))
    }
}

/** Window brightness the page may ask for: -1 for the system default, otherwise 1 to 100 (0 would blank some screens). */
object BrightnessPolicy {
    fun clamp(level: Int): Int = if (level < 0) -1 else level.coerceIn(1, 100)
}
