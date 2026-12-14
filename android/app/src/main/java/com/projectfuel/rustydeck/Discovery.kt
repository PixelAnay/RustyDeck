package com.projectfuel.rustydeck

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Build
import android.os.Handler
import android.os.Looper

/** A resolved `_rustydeck._tcp` service. `fp` is the TXT `fp` value (hex SHA-256 of the leaf certificate, or a prefix of it). */
data class Found(val host: String, val port: Int, val fp: String?)

/** Pure matching of discovery results to paired PCs. Pins still decide trust; this only refreshes addresses. */
object Mdns {
    const val SERVICE_TYPE = "_rustydeck._tcp."

    /** The paired PC a service belongs to: its TXT fingerprint must be 16 or more hex chars matching the PC pin. */
    fun match(pcs: List<Pc>, f: Found): Pc? {
        val fp = f.fp?.trim()?.lowercase() ?: return null
        if (fp.length < 16 || fp.length > 64 || !fp.all { it in '0'..'9' || it in 'a'..'f' }) return null
        if (!PairLink.isHost(f.host) || f.port !in 1..65535) return null
        return pcs.firstOrNull { it.fp.startsWith(fp) }
    }

    /** Strips the IPv6 scope id (`fe80::1%wlan0`) that NSD can return; the pin makes the address safe to use. */
    fun cleanHost(raw: String?): String? {
        val h = raw?.substringBefore('%')?.removePrefix("/") ?: return null
        return h.takeIf { PairLink.isHost(it) }
    }
}

/**
 * Looks for paired PCs on the local network with NsdManager for a short time, then stops (no standing multicast
 * work). Resolution is serialised because older Android versions fail parallel resolves. Callbacks arrive on the main thread.
 */
class Discovery(context: Context, private val onFound: (Found) -> Unit) {
    private val nsd = context.applicationContext.getSystemService(Context.NSD_SERVICE) as? NsdManager
    private val main = Handler(Looper.getMainLooper())
    private val pending = ArrayDeque<NsdServiceInfo>()
    private var resolving = false
    private var listener: NsdManager.DiscoveryListener? = null
    private val stopTask = Runnable { stop() }

    fun start(forMs: Long = 15_000) {
        val mgr = nsd ?: return
        if (listener != null) { main.removeCallbacks(stopTask); main.postDelayed(stopTask, forMs); return }
        val l = object : NsdManager.DiscoveryListener {
            override fun onDiscoveryStarted(serviceType: String) {}
            override fun onServiceFound(info: NsdServiceInfo) { main.post { pending.addLast(info); resolveNext() } }
            override fun onServiceLost(info: NsdServiceInfo) {}
            override fun onDiscoveryStopped(serviceType: String) {}
            override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) { main.post { listener = null } }
            override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) {}
        }
        try {
            mgr.discoverServices(Mdns.SERVICE_TYPE, NsdManager.PROTOCOL_DNS_SD, l)
            listener = l
            main.postDelayed(stopTask, forMs)
        } catch (e: RuntimeException) {
            android.util.Log.i(TAG, "discovery unavailable: " + e.javaClass.simpleName)
        }
    }

    fun stop() {
        main.removeCallbacks(stopTask)
        pending.clear()
        val l = listener ?: return
        listener = null
        try { nsd?.stopServiceDiscovery(l) } catch (e: RuntimeException) { /* already stopped */ }
    }

    @Suppress("DEPRECATION") // resolveService is the only resolver below API 34; it still works on newer versions.
    private fun resolveNext() {
        if (resolving || listener == null) return
        val info = pending.removeFirstOrNull() ?: return
        resolving = true
        try {
            nsd?.resolveService(info, object : NsdManager.ResolveListener {
                override fun onResolveFailed(serviceInfo: NsdServiceInfo, errorCode: Int) { main.post { resolving = false; resolveNext() } }
                override fun onServiceResolved(serviceInfo: NsdServiceInfo) {
                    main.post {
                        resolving = false
                        val fp = serviceInfo.attributes?.get("fp")?.let { String(it, Charsets.UTF_8) }
                        val host = Mdns.cleanHost(serviceInfo.host?.hostAddress)
                        if (host != null) onFound(Found(host, serviceInfo.port, fp))
                        resolveNext()
                    }
                }
            })
        } catch (e: RuntimeException) {
            resolving = false
        }
    }

    private companion object { const val TAG = "Discovery" }
}
