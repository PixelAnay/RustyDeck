package com.projectfuel.rustydeck

import java.net.URI
import java.net.URLDecoder

/**
 * A parsed pairing link. Two spellings are accepted:
 *  - short, as shown in the editor QR: `rustydeck://pair?h=a,b&p=47601&fp=<hex>&c=<code>[&n=<name>]`
 *  - long (BLUEPRINT 8.3): `rustydeck://pair?v=1&name=..&fp=..&port=..&hosts=a,b&code=..`
 * The code is a one-time secret: it is used for the claim and never stored or logged.
 */
data class PairLink(val name: String, val fp: String, val port: Int, val hosts: List<String>, val code: String) {
    override fun toString() = "PairLink(name=$name, hosts=$hosts, port=$port)"

    companion object {
        /** Parses a link, or a text that contains one (a pasted message, a QR payload with whitespace around it). */
        fun parse(link: String?): PairLink? {
            if (link == null || link.length > 4096) return null
            val text = extract(link) ?: return null
            if (text.length > 2048) return null
            val uri = try { URI(text) } catch (e: java.net.URISyntaxException) { return null }
            if (uri.scheme != "rustydeck" || uri.host != "pair") return null
            val q = HashMap<String, String>()
            for (part in (uri.rawQuery ?: return null).split('&')) {
                val i = part.indexOf('=')
                if (i <= 0) continue
                val value = try { URLDecoder.decode(part.substring(i + 1), "UTF-8") } catch (e: IllegalArgumentException) { return null }
                q[part.substring(0, i)] = value
            }
            val v = q["v"]
            if (v != null && v != "1") return null
            val fp = Pins.normalize(q["fp"]) ?: return null
            val port = (q["p"] ?: q["port"])?.toIntOrNull()?.takeIf { it in 1..65535 } ?: return null
            val hosts = (q["h"] ?: q["hosts"] ?: "").split(',').map { it.trim() }.filter { isHost(it) }.distinct().take(8)
            if (hosts.isEmpty()) return null
            val name = (q["n"] ?: q["name"] ?: "").trim().take(64).ifEmpty { hosts[0] }
            val code = (q["c"] ?: q["code"] ?: "").trim()
            if (code.length > 64) return null
            return PairLink(name, fp, port, hosts, code)
        }

        private fun extract(input: String): String? {
            val start = input.indexOf("rustydeck://")
            if (start < 0) return null
            var end = start
            while (end < input.length && !input[end].isWhitespace() && input[end] != '"' && input[end] != '\'') end++
            return input.substring(start, end)
        }

        fun isHost(h: String) = h.isNotEmpty() && h.length <= 253 && h.all { it.isLetterOrDigit() || it == '.' || it == '-' || it == ':' }
    }
}

