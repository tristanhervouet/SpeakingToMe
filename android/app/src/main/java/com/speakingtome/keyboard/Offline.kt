package com.speakingtome.keyboard

import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import java.io.File

/** Offline dictation: where the languages are downloaded, and whether there is Internet. */
object Offline {
    fun dir(context: Context): String = File(context.filesDir, "models").path

    /**
     * Whether Android reports a working Internet connection (the network it
     * checked, the one without the "!" on the Wi-Fi icon). When it cannot
     * tell, online is assumed: the online engines then fail and the
     * downloaded languages take over.
     */
    fun isOnline(context: Context): Boolean = runCatching {
        val cm = context.getSystemService(ConnectivityManager::class.java)
        val caps = cm.getNetworkCapabilities(cm.activeNetwork) ?: return false
        caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) &&
            caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED)
    }.getOrDefault(true)
}
