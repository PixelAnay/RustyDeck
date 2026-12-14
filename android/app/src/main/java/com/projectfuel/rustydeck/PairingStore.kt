package com.projectfuel.rustydeck

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject

data class Pc(val id: String, val name: String, val fp: String, val port: Int, val hosts: List<String>)

/** Paired PCs in private preferences. Pairing codes are never stored. */
class PairingStore(context: Context) {
    private val prefs = context.applicationContext.getSharedPreferences("pairing", Context.MODE_PRIVATE)

    @Synchronized
    fun list(): List<Pc> {
        val arr = try { JSONArray(prefs.getString("pcs", "[]")) } catch (e: org.json.JSONException) { return emptyList() }
        return (0 until arr.length()).mapNotNull { i ->
            val o = arr.optJSONObject(i) ?: return@mapNotNull null
            val hosts = o.optJSONArray("hosts") ?: return@mapNotNull null
            Pc(o.optString("id"), o.optString("name"), o.optString("fp"), o.optInt("port"),
                (0 until hosts.length()).map { hosts.getString(it) })
        }
    }

    @Synchronized
    fun add(link: PairLink): Pc {
        val id = link.fp.substring(0, 16)
        val pc = Pc(id, link.name, link.fp, link.port, link.hosts)
        val all = list().filter { it.id != id } + pc
        val arr = JSONArray()
        for (p in all) {
            arr.put(JSONObject().put("id", p.id).put("name", p.name).put("fp", p.fp).put("port", p.port)
                .put("hosts", JSONArray(p.hosts)))
        }
        prefs.edit().putString("pcs", arr.toString()).apply()
        return pc
    }

    fun activeId(): String? = prefs.getString("active", null)

    fun setActive(id: String): Boolean {
        if (list().none { it.id == id }) return false
        prefs.edit().putString("active", id).apply()
        return true
    }

    fun active(): Pc? = list().let { l -> l.firstOrNull { it.id == activeId() } ?: l.firstOrNull() }
}
