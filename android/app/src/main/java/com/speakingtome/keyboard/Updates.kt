package com.speakingtome.keyboard

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.util.Log
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import org.json.JSONArray
import java.net.HttpURLConnection
import java.net.URL

/**
 * New versions, as the Windows app finds them: the releases of the project
 * on GitHub, the Android ones (tagged android-v…). A newer one gives a
 * notification whose tap downloads its APK; nothing is installed without
 * the user. Nothing about the user is sent: a plain request for the list.
 */
object Updates {
    private const val RELEASES = "https://api.github.com/repos/tristanhervouet/SpeakingToMe/releases?per_page=30"
    private const val EVERY_MS = 12 * 60 * 60 * 1000L
    private const val CHANNEL = "updates"
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    /** A newer version: its number, and where to get it. */
    data class Release(val version: String, val url: String)

    /** What a check found: a newer version, none, or no answer. */
    sealed interface Result {
        data class Newer(val release: Release) : Result
        data object UpToDate : Result
        data object Failed : Result
    }

    /**
     * Looks at most every 12 hours; `force` looks now (the button of the
     * settings). `done` is called on the main thread with what was found.
     */
    fun check(context: Context, force: Boolean = false, done: ((Result) -> Unit)? = null) {
        val app = context.applicationContext
        val prefs = Prefs(app)
        val now = System.currentTimeMillis()
        if (!force && now - prefs.updateCheckedAt < EVERY_MS) return
        prefs.updateCheckedAt = now
        scope.launch {
            val answer = runCatching { latest() }.onFailure { Log.w("SpeakingToMe", "update check failed: ${it.javaClass.simpleName}") }
            val found = answer.getOrNull()
            val mine = version(app)
            val result = when {
                answer.isFailure -> Result.Failed
                found != null && newer(found.version, mine) -> Result.Newer(found)
                else -> Result.UpToDate
            }
            if (result is Result.Newer) {
                prefs.updateAvailable = found!!.version + "\n" + found.url
                // Marked only once shown: without the permission yet, the next check tries again.
                if (prefs.updateNotified != found.version && notify(app, found)) prefs.updateNotified = found.version
            } else if (result == Result.UpToDate) {
                prefs.updateAvailable = ""
            }
            if (answer.isFailure) prefs.updateCheckedAt = 0 // Try again at the next opening.
            done?.let { android.os.Handler(android.os.Looper.getMainLooper()).post { it(result) } }
        }
    }

    /** This app's version, "0.8.2". */
    fun version(context: Context): String =
        runCatching { context.packageManager.getPackageInfo(context.packageName, 0).versionName }.getOrNull().orEmpty()

    /** The newer version found by the last check, if any. */
    fun available(context: Context): Release? =
        Prefs(context).updateAvailable.split("\n").takeIf { it.size == 2 }?.let { Release(it[0], it[1]) }
            ?.takeIf { newer(it.version, version(context)) } // Found before this version was installed.

    private fun latest(): Release? {
        val c = URL(RELEASES).openConnection() as HttpURLConnection
        c.connectTimeout = 10_000
        c.readTimeout = 10_000
        c.setRequestProperty("Accept", "application/vnd.github+json")
        c.setRequestProperty("User-Agent", "SpeakingToMe-Android")
        val body = try { c.inputStream.bufferedReader().readText() } finally { c.disconnect() }
        val list = JSONArray(body)
        var best: Release? = null
        for (i in 0 until list.length()) {
            val r = list.getJSONObject(i)
            val tag = r.optString("tag_name")
            if (!tag.startsWith("android-v") || r.optBoolean("draft")) continue
            val version = tag.removePrefix("android-v")
            val assets = r.optJSONArray("assets") ?: JSONArray()
            val apk = (0 until assets.length()).map { assets.getJSONObject(it) }
                .firstOrNull { it.optString("name").endsWith(".apk") }?.optString("browser_download_url")
            val url = apk ?: r.optString("html_url")
            if (best == null || newer(version, best.version)) best = Release(version, url)
        }
        return best
    }

    /** "0.8.0" is newer than "0.7.2". */
    fun newer(a: String, b: String): Boolean {
        val x = a.split(".").map { it.takeWhile(Char::isDigit).toIntOrNull() ?: 0 }
        val y = b.split(".").map { it.takeWhile(Char::isDigit).toIntOrNull() ?: 0 }
        for (i in 0 until maxOf(x.size, y.size)) {
            val d = x.getOrElse(i) { 0 } - y.getOrElse(i) { 0 }
            if (d != 0) return d > 0
        }
        return false
    }

    /** Opens the APK's download in the browser. */
    fun open(context: Context, r: Release) {
        context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(r.url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    /** True when the notification could be shown. */
    private fun notify(context: Context, r: Release): Boolean {
        if (Build.VERSION.SDK_INT >= 33 &&
            context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) return false
        val nm = context.getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(R.string.update_channel), NotificationManager.IMPORTANCE_DEFAULT),
        )
        val tap = PendingIntent.getActivity(
            context, 0, Intent(Intent.ACTION_VIEW, Uri.parse(r.url)),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val n = android.app.Notification.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_mic_line)
            .setContentTitle(context.getString(R.string.update_title, r.version))
            .setContentText(context.getString(R.string.update_text))
            .setContentIntent(tap)
            .setAutoCancel(true)
            .build()
        nm.notify(1, n)
        return true
    }
}
