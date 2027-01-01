package com.speakingtome.keyboard

import android.app.PendingIntent
import android.content.ContentValues
import android.content.Context
import android.util.Log
import com.google.android.gms.auth.api.identity.AuthorizationRequest
import com.google.android.gms.auth.api.identity.AuthorizationResult
import com.google.android.gms.auth.api.identity.Identity
import com.google.android.gms.common.api.Scope
import com.google.android.gms.tasks.Tasks
import com.speakingtome.core.DictationException
import com.speakingtome.core.syncJoin
import com.speakingtome.core.syncOpen
import com.speakingtome.core.syncSeal
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder

/**
 * Sync with the Windows app, through the folder it keeps in Google Drive.
 *
 * Same format as Windows: each device writes its own encrypted file
 * `devices/<id>.stm` and only reads the others, so no file is written by two
 * devices. The phone joins a folder made by Windows, with its passphrase. The
 * dictionary and the history are merged row by row, the most recent change
 * winning; the statistics of each device are added up. API keys never leave
 * the phone.
 */
object Sync {
    private const val TAG = "SpeakingToMe"
    private const val DRIVE = "https://www.googleapis.com/auth/drive"
    private const val API = "https://www.googleapis.com/drive/v3/files"
    private const val UPLOAD = "https://www.googleapis.com/upload/drive/v3/files"
    private const val FOLDER_MIME = "application/vnd.google-apps.folder"

    /** Google needs the user's consent: show this, then call `join` again. */
    class NeedsConsent(val intent: PendingIntent) : Exception("consent")

    class Failed(val code: String) : Exception(code)

    private val scope = MainScope()
    private val lock = Mutex()

    fun isOn(context: Context) = Prefs(context).syncKey != null

    /**
     * Joins the folder made by Windows: signs in to Drive, finds the folder,
     * checks the passphrase, then syncs. A `token` from a consent screen just
     * shown can be given.
     */
    suspend fun join(context: Context, passphrase: String, token: String? = null): Int = withContext(Dispatchers.IO) {
        val prefs = Prefs(context)
        val drive = Drive(token ?: token(context))
        val folder = drive.findFolder(".stm") ?: throw Failed("E:no_sync_folder")
        val meta = drive.download(folder.meta)
        val key = try {
            syncJoin(meta, passphrase)
        } catch (e: DictationException.Failed) {
            throw Failed(e.code)
        }
        prefs.syncFolder = folder.id
        prefs.syncDevicesFolder = folder.devices
        prefs.syncOwnFile = ""
        prefs.syncSentHash = 0
        prefs.syncKey = key
        lock.withLock { pass(context, drive) }
    }

    fun leave(context: Context) {
        Prefs(context).apply {
            syncKey = null
            syncFolder = ""
            syncDevicesFolder = ""
            syncOwnFile = ""
            syncError = ""
            syncLast = 0
        }
    }

    /** A pass in the background, if the sync is on; `delayMs` lets a burst of changes settle. */
    fun request(context: Context, delayMs: Long = 0, minIntervalMs: Long = 0) {
        val app = context.applicationContext
        val prefs = Prefs(app)
        if (prefs.syncKey == null) return
        if (System.currentTimeMillis() - prefs.syncLast < minIntervalMs) return
        scope.launch {
            delay(delayMs)
            runCatching { now(app) }
        }
    }

    /** A pass now; its outcome is also kept in the preferences, for the screen. */
    suspend fun now(context: Context): Int = withContext(Dispatchers.IO) {
        val prefs = Prefs(context)
        try {
            lock.withLock { pass(context, Drive(token(context))) }
        } catch (e: NeedsConsent) {
            prefs.syncError = "E:drive_auth"
            throw e
        } catch (e: Failed) {
            prefs.syncError = e.code
            throw e
        } catch (e: IOException) {
            Log.w(TAG, "sync failed: ${e.javaClass.simpleName}")
            prefs.syncError = "E:network"
            throw Failed("E:network")
        } catch (e: kotlinx.coroutines.CancellationException) {
            throw e
        } catch (e: Exception) {
            Log.w(TAG, "sync failed", e)
            val code = (e as? DictationException.Failed)?.code ?: ("E:" + e.javaClass.simpleName)
            prefs.syncError = code
            throw Failed(code)
        }
    }

    /** Write our file, read the others, merge them. Returns the number of other devices. */
    private fun pass(context: Context, drive: Drive): Int {
        val prefs = Prefs(context)
        val key = prefs.syncKey ?: throw Failed("E:sync_off")
        val history = History.get(context)
        val device = prefs.deviceId
        history.setDictionary(prefs.dictionary)
        if (prefs.syncDevicesFolder.isEmpty()) {
            val folder = drive.findFolder(".stm") ?: throw Failed("E:no_sync_folder")
            prefs.syncFolder = folder.id
            prefs.syncDevicesFolder = folder.devices
        }

        val files = drive.list("'${prefs.syncDevicesFolder}' in parents and trashed = false")
        val own = files.firstOrNull { it.name == "$device.stm" }
        if (own != null) prefs.syncOwnFile = own.id

        // 1. The others: merged before ours is written, so ours carries the result.
        var others = 0
        var opened = 0
        var firstError: String? = null
        val remotes = mutableListOf<JSONObject>()
        for (f in files) {
            if (!f.name.endsWith(".stm") || f.name == "$device.stm") continue
            others++
            try {
                remotes += JSONObject(syncOpen(key, drive.download(f.id)))
                opened++
            } catch (e: DictationException.Failed) {
                firstError = firstError ?: e.code
            } catch (e: org.json.JSONException) {
                firstError = firstError ?: "E:sync_format"
            }
        }
        if (others > 0 && opened == 0) throw Failed(if (firstError == "E:decrypt") "E:pass_changed" else firstError ?: "E:decrypt")
        if (merge(context, history, remotes)) {
            prefs.dictionary = history.dictionaryText()
        }
        takeSettings(prefs, remotes)

        // 2. Ours, only when it changed.
        val snapshot = snapshot(context, history, device)
        val hash = snapshot.hashCode()
        if (hash != prefs.syncSentHash || prefs.syncOwnFile.isEmpty()) {
            val sealed = syncSeal(key, snapshot)
            prefs.syncOwnFile = drive.upload(prefs.syncOwnFile.ifEmpty { null }, "$device.stm", prefs.syncDevicesFolder, sealed)
            prefs.syncSentHash = hash
        }
        prefs.syncLast = System.currentTimeMillis()
        prefs.syncDevices = opened
        prefs.syncError = ""
        return opened
    }

    // --- Google sign-in -----------------------------------------------------------

    fun authorizationRequest(): AuthorizationRequest =
        AuthorizationRequest.builder().setRequestedScopes(listOf(Scope(DRIVE))).build()

    /** An access token, without any screen when the user already agreed. */
    internal fun token(context: Context): String {
        val r: AuthorizationResult = try {
            Tasks.await(Identity.getAuthorizationClient(context).authorize(authorizationRequest()))
        } catch (e: java.util.concurrent.ExecutionException) {
            Log.w(TAG, "drive sign-in failed: ${e.cause?.javaClass?.simpleName}: ${e.cause?.message}")
            throw Failed("E:drive_signin")
        }
        r.pendingIntent?.takeIf { r.hasResolution() }?.let { throw NeedsConsent(it) }
        return r.accessToken ?: throw Failed("E:drive_signin")
    }

    // --- Snapshot and merge (the rules of the Windows app) --------------------------

    private fun snapshot(context: Context, history: History, device: String): String {
        val db = history.readableDatabase
        val dictionary = JSONArray()
        db.rawQuery("SELECT id, kind, source, target, created_at, updated_at, deleted FROM dictionary ORDER BY id", null).use { c ->
            while (c.moveToNext()) {
                dictionary.put(
                    JSONObject().put("id", c.getString(0)).put("kind", c.getString(1)).put("source", c.getString(2))
                        .put("target", c.getString(3)).put("created_at", c.getLong(4)).put("updated_at", c.getLong(5))
                        .put("deleted", c.getInt(6) != 0),
                )
            }
        }
        val labels = mutableMapOf<String, String?>()
        val dictations = JSONArray()
        db.rawQuery(
            "SELECT uid, created_at, app, category, language, raw, text, audio_ms, words, updated_at, deleted FROM dictation ORDER BY created_at",
            null,
        ).use { c ->
            while (c.moveToNext()) {
                val app = c.getString(2).orEmpty()
                dictations.put(
                    JSONObject().put("id", c.getString(0)).put("created_at", c.getLong(1))
                        .put("app", labels.getOrPut(app) { appName(context, app) } ?: JSONObject.NULL)
                        .put("category", c.getString(3)).put("language", c.getString(4) ?: JSONObject.NULL)
                        .put("raw_text", c.getString(5)).put("final_text", c.getString(6)).put("audio_ms", c.getLong(7))
                        .put("words", c.getLong(8)).put("corrections", 0).put("total_ms", 0)
                        .put("updated_at", c.getLong(9)).put("deleted", c.getInt(10) != 0),
                )
            }
        }
        val stats = JSONArray()
        db.rawQuery("SELECT day, count, words, audio_ms FROM daily ORDER BY day", null).use { c ->
            while (c.moveToNext()) {
                stats.put(
                    JSONObject().put("day", c.getString(0)).put("category", "other").put("dictations", c.getLong(1))
                        .put("words", c.getLong(2)).put("audio_ms", c.getLong(3)).put("corrections", 0),
                )
            }
        }
        return JSONObject().put("v", 1).put("device", device).put("dictionary", dictionary).put("apps", JSONArray())
            .put("dictations", dictations).put("stats", stats).toString()
    }

    /** The name Windows shows for an app: its label, not its package. */
    private fun appName(context: Context, pkg: String): String? {
        if (pkg.isEmpty() || !pkg.contains('.')) return pkg.ifEmpty { null }
        val pm = context.packageManager
        return runCatching { pm.getApplicationLabel(pm.getApplicationInfo(pkg, 0)).toString() }.getOrDefault(pkg)
    }

    /** Merges the other devices' rows; true when the dictionary changed. */
    /**
     * The languages and styles set on Windows, when changed there after here. Only read:
     * the phone sends no settings, so the PC's own (shortcut, button…) stay as they are.
     */
    private fun takeSettings(prefs: Prefs, remotes: List<JSONObject>) {
        val newest = remotes.mapNotNull { it.optJSONObject("settings") }.maxByOrNull { it.optLong("updated_at") } ?: return
        val at = newest.optLong("updated_at")
        if (at <= prefs.settingsUpdatedAt) return
        newest.optString("dictation_language").takeIf { it in Prefs.LANGUAGES }?.let { prefs.language = it }
        newest.optJSONArray("favorite_languages")?.let { a ->
            val list = (0 until a.length()).map { a.optString(it) }.filter { it in Prefs.LANGUAGES }
            if (list.isNotEmpty()) prefs.favoriteLanguages = list
        }
        newest.optJSONObject("styles")?.let { styles ->
            for (category in Prefs.CATEGORIES) {
                val o = styles.optJSONObject(category) ?: continue
                val style = o.optString("style").takeIf { it in Prefs.STYLES } ?: continue
                val level = o.optString("level").takeIf { it in Prefs.LEVELS } ?: continue
                prefs.setStyleOf(category, style, level)
            }
        }
        prefs.settingsUpdatedAt = at
    }

    private fun merge(context: Context, history: History, remotes: List<JSONObject>): Boolean {
        val keepHistory = Prefs(context).historyOn
        var dictionaryChanged = false
        val db = history.writableDatabase
        db.beginTransaction()
        try {
            for (r in remotes) {
                val device = r.optString("device")
                val dict = r.optJSONArray("dictionary") ?: JSONArray()
                for (i in 0 until dict.length()) {
                    val d = dict.getJSONObject(i)
                    val id = d.getString("id")
                    val updated = d.getLong("updated_at")
                    val deleted = d.optBoolean("deleted")
                    val local = db.rawQuery("SELECT updated_at FROM dictionary WHERE id = ?", arrayOf(id)).use { if (it.moveToFirst()) it.getLong(0) else null }
                    if (local != null) {
                        if (updated > local) {
                            db.update("dictionary", ContentValues().apply {
                                put("kind", d.getString("kind")); put("source", d.getString("source")); put("target", d.optString("target"))
                                put("updated_at", updated); put("deleted", if (deleted) 1 else 0)
                            }, "id = ?", arrayOf(id))
                            dictionaryChanged = true
                        }
                        continue
                    }
                    // The same word added on both devices: keep the most recent entry only.
                    val twin = db.rawQuery(
                        "SELECT id, updated_at FROM dictionary WHERE deleted = 0 AND lower(source) = lower(?)",
                        arrayOf(d.getString("source")),
                    ).use { if (it.moveToFirst()) it.getString(0) to it.getLong(1) else null }
                    val remoteWins = !deleted && (twin == null || updated > twin.second || (updated == twin.second && id > twin.first))
                    if (twin != null && remoteWins) {
                        db.execSQL("UPDATE dictionary SET deleted = 1, updated_at = ? WHERE id = ?", arrayOf(maxOf(updated, System.currentTimeMillis()), twin.first))
                    }
                    db.insert("dictionary", null, ContentValues().apply {
                        put("id", id); put("kind", d.getString("kind")); put("source", d.getString("source")); put("target", d.optString("target"))
                        put("created_at", d.optLong("created_at", updated)); put("updated_at", updated)
                        put("deleted", if (deleted || !remoteWins) 1 else 0)
                    })
                    dictionaryChanged = true
                }

                val dictations = r.optJSONArray("dictations") ?: JSONArray()
                for (i in 0 until dictations.length()) {
                    val d = dictations.getJSONObject(i)
                    val uid = d.getString("id")
                    val updated = d.getLong("updated_at")
                    val deleted = d.optBoolean("deleted")
                    val local = db.rawQuery("SELECT updated_at FROM dictation WHERE uid = ?", arrayOf(uid)).use { if (it.moveToFirst()) it.getLong(0) else null }
                    if (local != null) {
                        if (updated > local) {
                            db.update("dictation", ContentValues().apply {
                                put("text", d.optString("final_text")); put("raw", d.optString("raw_text")); put("words", d.optInt("words"))
                                put("updated_at", updated); put("deleted", if (deleted) 1 else 0)
                            }, "uid = ?", arrayOf(uid))
                        }
                        continue
                    }
                    if (!keepHistory || deleted) continue
                    db.insert("dictation", null, ContentValues().apply {
                        put("uid", uid); put("created_at", d.getLong("created_at"))
                        put("text", d.optString("final_text")); put("raw", d.optString("raw_text"))
                        put("app", if (d.isNull("app")) "" else d.optString("app")); put("category", d.optString("category", "other"))
                        put("language", if (d.isNull("language")) null else d.optString("language"))
                        put("words", d.optInt("words")); put("updated_at", updated); put("audio_ms", d.optLong("audio_ms"))
                    })
                }

                // Statistics: the other device's own counts replace what we had for it.
                db.delete("remote_stats", "device = ?", arrayOf(device))
                val perDay = mutableMapOf<String, LongArray>()
                val stats = r.optJSONArray("stats") ?: JSONArray()
                for (i in 0 until stats.length()) {
                    val s = stats.getJSONObject(i)
                    val t = perDay.getOrPut(s.getString("day")) { LongArray(3) }
                    t[0] += s.optLong("words"); t[1] += s.optLong("audio_ms"); t[2] += s.optLong("dictations")
                }
                for ((day, t) in perDay) {
                    db.insert("remote_stats", null, ContentValues().apply {
                        put("device", device); put("day", day); put("words", t[0]); put("audio_ms", t[1]); put("count", t[2])
                    })
                }
            }
            db.setTransactionSuccessful()
        } finally {
            db.endTransaction()
        }
        return dictionaryChanged
    }

    // --- Google Drive ---------------------------------------------------------------

    internal class Folder(val id: String, val devices: String, val meta: String)

    internal class DriveFile(val id: String, val name: String, /** Changes with the content. */ val version: String)

    internal class Drive(private val token: String) {
        /**
         * The folder Windows made: the one holding a `meta.json` and a
         * `devices` folder with files of this kind (`.stm`, or `.wps` for
         * WinPaste, whose folder looks the same), the most recently changed
         * if there are several.
         */
        fun findFolder(kind: String): Folder? {
            val metas = query("name = 'meta.json' and trashed = false", "files(id,parents,modifiedTime)", "modifiedTime desc")
            for (i in 0 until metas.length()) {
                val m = metas.getJSONObject(i)
                val parent = m.optJSONArray("parents")?.optString(0) ?: continue
                val devices = list("'$parent' in parents and name = 'devices' and mimeType = '$FOLDER_MIME' and trashed = false")
                for (d in devices) {
                    if (list("'${d.id}' in parents and trashed = false").any { it.name.endsWith(kind) }) return Folder(parent, d.id, m.getString("id"))
                }
            }
            return null
        }

        fun list(q: String): List<DriveFile> {
            val files = query(q, "files(id,name,md5Checksum,modifiedTime)", null)
            return (0 until files.length()).map { files.getJSONObject(it).let { f -> DriveFile(f.getString("id"), f.getString("name"), f.optString("md5Checksum").ifEmpty { f.optString("modifiedTime").filter(Char::isDigit) }) } }
        }

        private fun query(q: String, fields: String, order: String?): JSONArray {
            val url = "$API?q=${enc(q)}&fields=${enc(fields)}&pageSize=200" + (order?.let { "&orderBy=${enc(it)}" } ?: "")
            return JSONObject(String(request("GET", url))).optJSONArray("files") ?: JSONArray()
        }

        fun parent(id: String): String? = JSONObject(String(request("GET", "$API/$id?fields=parents"))).optJSONArray("parents")?.optString(0)

        fun download(id: String): ByteArray = request("GET", "$API/$id?alt=media")

        /** Creates the file, or replaces its content; returns its id. */
        fun upload(id: String?, name: String, parent: String, data: ByteArray): String {
            if (id != null) {
                return try {
                    JSONObject(String(request("PATCH", "$UPLOAD/$id?uploadType=media&fields=id", data, "application/octet-stream"))).getString("id")
                } catch (e: Failed) {
                    if (e.code != "E:drive_404") throw e
                    upload(null, name, parent, data) // Removed meanwhile: write it again.
                }
            }
            val boundary = "stm" + System.nanoTime()
            val meta = JSONObject().put("name", name).put("parents", JSONArray().put(parent)).toString()
            val body = java.io.ByteArrayOutputStream().apply {
                write("--$boundary\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n$meta\r\n--$boundary\r\nContent-Type: application/octet-stream\r\n\r\n".toByteArray())
                write(data)
                write("\r\n--$boundary--\r\n".toByteArray())
            }.toByteArray()
            return JSONObject(String(request("POST", "$UPLOAD?uploadType=multipart&fields=id", body, "multipart/related; boundary=$boundary"))).getString("id")
        }

        private fun request(method: String, url: String, body: ByteArray? = null, type: String? = null): ByteArray {
            val c = URL(url).openConnection() as HttpURLConnection
            try {
                c.connectTimeout = 15_000
                c.readTimeout = 30_000
                // HttpURLConnection has no PATCH: Google's APIs take it this way.
                c.requestMethod = if (method == "PATCH") "POST" else method
                if (method == "PATCH") c.setRequestProperty("X-HTTP-Method-Override", "PATCH")
                c.setRequestProperty("Authorization", "Bearer $token")
                if (body != null) {
                    c.doOutput = true
                    c.setRequestProperty("Content-Type", type)
                    c.setFixedLengthStreamingMode(body.size)
                    c.outputStream.use { it.write(body) }
                }
                val code = c.responseCode
                if (code !in 200..299) {
                    Log.w(TAG, "drive $method failed: $code")
                    throw Failed(if (code == 401) "E:drive_auth" else "E:drive_$code")
                }
                return c.inputStream.use { it.readBytes() }
            } finally {
                c.disconnect()
            }
        }

        private fun enc(s: String) = URLEncoder.encode(s, "UTF-8")
    }
}
