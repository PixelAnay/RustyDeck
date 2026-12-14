package com.projectfuel.rustydeck

import android.content.Context
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

/** A paired PC. `lastGood` is the host that connected last; it is tried first. */
data class Pc(
    val id: String,
    val name: String,
    val fp: String,
    val port: Int,
    val hosts: List<String>,
    val lastGood: String? = null
)

/** Pure list operations and JSON for the paired PCs, so they can be tested without Android. */
object PcList {
    const val MAX_HOSTS = 8
    const val MAX_PCS = 16

    fun idFor(fp: String) = fp.substring(0, 16)

    fun parse(text: String?): List<Pc> {
        val arr = try { JSONArray(text ?: "[]") } catch (e: JSONException) { return emptyList() }
        return (0 until arr.length()).mapNotNull { i ->
            val o = arr.optJSONObject(i) ?: return@mapNotNull null
            val hosts = o.optJSONArray("hosts") ?: return@mapNotNull null
            val fp = Pins.normalize(o.optString("fp")) ?: return@mapNotNull null
            Pc(o.optString("id"), o.optString("name"), fp, o.optInt("port"),
                (0 until hosts.length()).map { hosts.getString(it) },
                o.optString("lastGood").ifEmpty { null })
        }
    }

    fun encode(all: List<Pc>): String {
        val arr = JSONArray()
        for (p in all) {
            val o = JSONObject().put("id", p.id).put("name", p.name).put("fp", p.fp).put("port", p.port)
                .put("hosts", JSONArray(p.hosts))
            p.lastGood?.let { o.put("lastGood", it) }
            arr.put(o)
        }
        return arr.toString()
    }

    /** Replaces a PC with the same id (re-pairing) or appends it. */
    fun upsert(all: List<Pc>, pc: Pc): List<Pc> = (all.filter { it.id != pc.id } + pc).takeLast(MAX_PCS)

    /** Puts `host` first (new or known), keeps at most MAX_HOSTS, and optionally updates the port. */
    fun withHost(pc: Pc, host: String, port: Int? = null): Pc {
        val hosts = (listOf(host) + pc.hosts.filter { it != host }).take(MAX_HOSTS)
        return pc.copy(hosts = hosts, port = port ?: pc.port)
    }

    fun withLastGood(pc: Pc, host: String): Pc = if (host in pc.hosts) pc.copy(lastGood = host) else pc

    /** Hosts in the order they should be tried: the last good one first, then the rest as stored. */
    fun tryOrder(pc: Pc): List<String> {
        val g = pc.lastGood
        return if (g != null && g in pc.hosts) listOf(g) + pc.hosts.filter { it != g } else pc.hosts
    }

    /** The active PC id after removing `removed`: unchanged unless it was the one removed. */
    fun activeAfterRemove(active: String?, removed: String, remaining: List<Pc>): String? =
        if (active == removed) remaining.firstOrNull()?.id else active
}

/** Paired PCs in private preferences. Pairing codes are never stored; tokens live in [TokenStore]. */
class PairingStore(context: Context) {
    private val prefs = context.applicationContext.getSharedPreferences("pairing", Context.MODE_PRIVATE)

    @Synchronized
    fun list(): List<Pc> = PcList.parse(prefs.getString("pcs", "[]"))

    @Synchronized
    private fun save(all: List<Pc>) { prefs.edit().putString("pcs", PcList.encode(all)).apply() }

    @Synchronized
    fun add(link: PairLink): Pc {
        val old = list().firstOrNull { it.id == PcList.idFor(link.fp) }
        val pc = Pc(PcList.idFor(link.fp), link.name, link.fp, link.port, link.hosts, old?.lastGood?.takeIf { it in link.hosts })
        save(PcList.upsert(list(), pc))
        return pc
    }

    @Synchronized
    fun update(id: String, change: (Pc) -> Pc) {
        val all = list()
        if (all.none { it.id == id }) return
        save(all.map { if (it.id == id) change(it) else it })
    }

    @Synchronized
    fun remove(id: String): Boolean {
        val all = list()
        if (all.none { it.id == id }) return false
        val rest = all.filter { it.id != id }
        save(rest)
        val next = PcList.activeAfterRemove(activeId(), id, rest)
        prefs.edit().apply { if (next == null) remove("active") else putString("active", next) }.apply()
        return true
    }

    fun find(id: String): Pc? = list().firstOrNull { it.id == id }

    fun activeId(): String? = prefs.getString("active", null)

    fun setActive(id: String): Boolean {
        if (list().none { it.id == id }) return false
        prefs.edit().putString("active", id).apply()
        return true
    }

    fun active(): Pc? = list().let { l -> l.firstOrNull { it.id == activeId() } ?: l.firstOrNull() }
}
