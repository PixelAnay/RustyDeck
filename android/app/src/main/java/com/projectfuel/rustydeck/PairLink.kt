package com.projectfuel.rustydeck

import java.net.URI
import java.net.URLDecoder

/** A parsed `rustydeck://pair?v=1&name=..&fp=..&port=..&hosts=a,b&code=..` link (BLUEPRINT 8.3). */
data class PairLink(val name: String, val fp: String, val port: Int, val hosts: List<String>, val code: String) {
    companion object {
        fun parse(link: String?): PairLink? {
            if (link == null || link.length > 2048) return null
            val uri = try { URI(link.trim()) } catch (e: java.net.URISyntaxException) { return null }
            if (uri.scheme != "rustydeck" || uri.host != "pair") return null
            val q = HashMap<String, String>()
            for (part in (uri.rawQuery ?: return null).split('&')) {
                val i = part.indexOf('=')
                if (i <= 0) continue
                q[part.substring(0, i)] = URLDecoder.decode(part.substring(i + 1), "UTF-8")
            }
            if (q["v"] != "1") return null
            val fp = Pins.normalize(q["fp"]) ?: return null
            val port = q["port"]?.toIntOrNull()?.takeIf { it in 1..65535 } ?: return null
            val hosts = (q["hosts"] ?: "").split(',').map { it.trim() }.filter { isHost(it) }
            if (hosts.isEmpty()) return null
            val name = (q["name"] ?: "").trim().take(64).ifEmpty { hosts[0] }
            val code = q["code"] ?: ""
            return PairLink(name, fp, port, hosts, code)
        }

        private fun isHost(h: String) = h.isNotEmpty() && h.length <= 253 && h.all { it.isLetterOrDigit() || it == '.' || it == '-' || it == ':' }
    }
}
