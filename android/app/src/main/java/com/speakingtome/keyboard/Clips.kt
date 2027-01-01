package com.speakingtome.keyboard

import android.content.ClipboardManager
import android.content.Context
import android.net.ConnectivityManager
import android.util.Log
import com.speakingtome.core.ClipAction
import com.speakingtome.core.ClipBook
import com.speakingtome.core.DictationException
import com.speakingtome.core.clipsAct
import com.speakingtome.core.clipsCopied
import com.speakingtome.core.clipsImage
import com.speakingtome.core.clipsJoin
import com.speakingtome.core.clipsOutbox
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import java.io.File
import java.io.IOException

/**
 * The clipboard history of WinPaste, read from the folder it keeps in Google
 * Drive. The files stay on the phone as they are in the folder, sealed; they
 * are opened in memory only, with a key kept like the API keys.
 *
 * The texts copied on the phone, and what is done there to the others, go in
 * a file of its own in that folder, until a computer has taken them. The
 * files of the computers are never written.
 */
object Clips {
    private const val TAG = "SpeakingToMe"
    private val lock = Mutex()
    private var book: ClipBook? = null

    fun isOn(context: Context) = Prefs(context).clipsOn

    /** What was copied or changed on this phone and waits for a computer, sealed as well. */
    private fun own(context: Context) = File(dir(context), "own")

    private fun computers(context: Context): List<ByteArray> = dir(context).listFiles { f -> f.name.endsWith(".wps") }.orEmpty().map { it.readBytes() }

    private fun dir(context: Context) = File(context.noBackupFilesDir, "winpaste")

    /** Finds the WinPaste folder, checks the passphrase, then fetches the history. */
    suspend fun join(context: Context, passphrase: String, token: String? = null): ClipBook = withContext(Dispatchers.IO) {
        val drive = Sync.Drive(token ?: Sync.token(context))
        val folder = drive.findFolder(".wps") ?: throw Sync.Failed("E:no_sync_folder")
        val key = try {
            clipsJoin(drive.download(folder.meta), passphrase)
        } catch (e: DictationException.Failed) {
            throw Sync.Failed(e.code)
        }
        lock.withLock {
            forget(context)
            Prefs(context).apply {
                clipsKey = key
                clipsFolder = folder.devices
                // What is in the clipboard already was copied before.
                clipsCopied = context.getSystemService(ClipboardManager::class.java).primaryClipDescription?.timestamp ?: 0
            }
            fetch(context, drive)
        }
    }

    suspend fun leave(context: Context) = withContext(Dispatchers.IO) { lock.withLock { forget(context) } }

    private fun forget(context: Context) {
        book = null
        dir(context).deleteRecursively()
        Prefs(context).apply {
            clipsKey = null
            clipsFolder = ""
            clipsBlobs = ""
            clipsLast = 0
            clipsFile = ""
            clipsSent = ""
            clipsWaiting = false
        }
    }

    /** What is already on the phone: at once, even offline. */
    suspend fun load(context: Context): ClipBook? = withContext(Dispatchers.IO) {
        lock.withLock { book ?: runCatching { read(context) }.onFailure { Log.w(TAG, "clips not read: ${it.javaClass.simpleName}") }.getOrNull() }
    }

    /** Fetches what changed on the computers. Throws `Sync.Failed` or `Sync.NeedsConsent`. */
    suspend fun refresh(context: Context): ClipBook = withContext(Dispatchers.IO) {
        try {
            lock.withLock { fetch(context, Sync.Drive(Sync.token(context))) }
        } catch (e: IOException) {
            throw Sync.Failed("E:network")
        } catch (e: DictationException.Failed) {
            throw Sync.Failed(if (e.code == "E:decrypt") "E:pass_changed" else e.code)
        }
    }

    /** Keeps a text copied on the phone: in the history at once, then in the folder. */
    suspend fun copied(context: Context, text: String) {
        change(context) { key, own, files -> clipsCopied(key, own, files, text, System.currentTimeMillis()) }
        sendQuietly(context)
    }

    /** Does something to a text, on the phone at once; `sendQuietly` then tells the computers. */
    suspend fun act(context: Context, id: String, action: ClipAction): ClipBook? {
        change(context) { key, own, files -> clipsAct(key, own, files, id, action, System.currentTimeMillis()) }
        return load(context)
    }

    private suspend fun change(context: Context, what: (ByteArray, ByteArray, List<ByteArray>) -> ByteArray) = withContext(Dispatchers.IO) {
        lock.withLock {
            val prefs = Prefs(context)
            val key = prefs.clipsKey ?: return@withLock
            dir(context).mkdirs()
            write(own(context), what(key, waiting(context), computers(context)))
            book = null
            prefs.clipsWaiting = true
        }
    }

    /**
     * Sends what waits; what fails is tried again the next time the keyboard
     * opens. A change to a text of a computer needs its latest file, a few
     * megabytes: on a mobile connection, only when the user asked (`asked`).
     */
    suspend fun sendQuietly(context: Context, asked: Boolean = false) = withContext(Dispatchers.IO) {
        if (!Prefs(context).clipsWaiting) return@withContext
        try {
            lock.withLock {
                val key = Prefs(context).clipsKey ?: return@withLock
                val changes = clipsOutbox(key, waiting(context), Prefs(context).deviceId, computers(context), System.currentTimeMillis()).changes
                if (changes && !asked && context.getSystemService(ConnectivityManager::class.java).isActiveNetworkMetered) return@withLock
                val drive = Sync.Drive(Sync.token(context))
                if (changes) fetch(context, drive) else send(context, drive)
            }
        } catch (e: Sync.Failed) {
            Log.i(TAG, "clips not sent: ${e.code}")
        } catch (e: Sync.NeedsConsent) {
            Log.i(TAG, "clips not sent: consent")
        } catch (e: IOException) {
            Log.i(TAG, "clips not sent: offline")
        } catch (e: DictationException.Failed) {
            Log.w(TAG, "clips not sent: ${e.code}")
        }
    }

    // --- The images -----------------------------------------------------------------

    private val imageLock = Mutex()

    private fun images(context: Context) = File(dir(context), "images")

    /**
     * An image of the history (`name`: its file in `blobs`), as a PNG. Those
     * seen stay on the phone, sealed. On a mobile connection, null unless the
     * user asked for it (`asked`). Throws `Sync.Failed` or `Sync.NeedsConsent`.
     */
    suspend fun image(context: Context, name: String, asked: Boolean): ByteArray? = withContext(Dispatchers.IO) {
        val file = File(images(context), name)
        try {
            if (!file.exists()) {
                if (!asked && context.getSystemService(ConnectivityManager::class.java).isActiveNetworkMetered) return@withContext null
                imageLock.withLock { if (!file.exists()) fetchImage(context, file) }
            }
            file.setLastModified(System.currentTimeMillis())
            clipsImage(Prefs(context).clipsKey ?: throw Sync.Failed("E:sync_off"), file.readBytes())
        } catch (e: IOException) {
            throw Sync.Failed("E:image_network")
        } catch (e: DictationException.Failed) {
            file.delete()
            throw Sync.Failed(e.code)
        }
    }

    private fun fetchImage(context: Context, file: File) {
        val prefs = Prefs(context)
        val drive = Sync.Drive(Sync.token(context))
        if (prefs.clipsBlobs.isEmpty()) {
            // Beside `devices`, which is all a version before this one kept.
            val root = drive.parent(prefs.clipsFolder) ?: throw Sync.Failed("E:no_image")
            prefs.clipsBlobs = drive.list("'$root' in parents and name = 'blobs' and trashed = false").firstOrNull()?.id ?: throw Sync.Failed("E:no_image")
        }
        // Not sent yet by the computer, or removed since.
        val found = drive.list("'${prefs.clipsBlobs}' in parents and name = '${file.name}' and trashed = false").firstOrNull() ?: throw Sync.Failed("E:no_image")
        file.parentFile!!.mkdirs()
        write(file, drive.download(found.id))
        var kept = 0L
        file.parentFile!!.listFiles().orEmpty().sortedByDescending { it.lastModified() }.forEach {
            kept += it.length()
            if (kept > IMAGES_MAX && it != file) it.delete()
        }
    }

    private const val IMAGES_MAX = 150_000_000L

    private fun waiting(context: Context) = own(context).takeIf { it.exists() }?.readBytes() ?: ByteArray(0)

    private fun send(context: Context, drive: Sync.Drive) {
        val prefs = Prefs(context)
        val key = prefs.clipsKey ?: return
        val own = own(context)
        if (own.exists()) {
            val o = clipsOutbox(key, own.readBytes(), prefs.deviceId, computers(context), System.currentTimeMillis())
            write(own, o.kept)
            book = null
            if (o.mark != prefs.clipsSent) {
                val name = prefs.deviceId + ".wps"
                val id = prefs.clipsFile.ifEmpty { drive.list("'${prefs.clipsFolder}' in parents and name = '$name' and trashed = false").firstOrNull()?.id }
                prefs.clipsFile = drive.upload(id, name, prefs.clipsFolder, o.send)
                prefs.clipsSent = o.mark
                Log.i(TAG, "clips sent")
            }
        }
        prefs.clipsWaiting = false
    }

    private fun write(file: File, data: ByteArray) {
        val part = File(file.path + ".part")
        part.writeBytes(data)
        part.renameTo(file)
    }

    /** In the background, now and then, and never on a mobile connection: the files weigh a few megabytes. */
    suspend fun refreshQuietly(context: Context) {
        val prefs = Prefs(context)
        if (!prefs.clipsOn || System.currentTimeMillis() - prefs.clipsLast < 15 * 60_000) return
        if (context.getSystemService(ConnectivityManager::class.java).isActiveNetworkMetered) return
        try {
            refresh(context)
        } catch (e: Sync.Failed) {
            Log.i(TAG, "clips not refreshed: ${e.code}")
        } catch (e: Sync.NeedsConsent) {
            Log.i(TAG, "clips not refreshed: consent")
        }
    }

    private fun fetch(context: Context, drive: Sync.Drive): ClipBook {
        val prefs = Prefs(context)
        if (!prefs.clipsOn) throw Sync.Failed("E:sync_off")
        val dir = dir(context).apply { mkdirs() }
        // One file per computer, named after its content: only what changed is downloaded.
        val (mine, others) = drive.list("'${prefs.clipsFolder}' in parents and trashed = false")
            .filter { it.name.endsWith(".wps") }.partition { it.name == prefs.deviceId + ".wps" }
        mine.firstOrNull()?.let {
            prefs.clipsFile = it.id
            // Connected again: what was waiting still is.
            if (!own(context).exists()) write(own(context), drive.download(it.id))
        }
        val wanted = others.associateBy { "${it.id}_${it.version}.wps" }
        for ((name, file) in wanted) {
            val local = File(dir, name)
            if (local.exists()) continue
            write(local, drive.download(file.id))
            book = null
        }
        dir.listFiles()?.filter { it.isFile && it.name !in wanted && it != own(context) }?.forEach {
            it.delete()
            book = null
        }
        prefs.clipsLast = System.currentTimeMillis()
        // The computers may have taken what was waiting.
        send(context, drive)
        return book ?: read(context) ?: throw Sync.Failed("E:sync_off")
    }

    private fun read(context: Context): ClipBook? {
        val key = Prefs(context).clipsKey ?: return null
        val files = computers(context)
        val t = System.currentTimeMillis()
        return ClipBook(key, files, waiting(context)).also {
            book = it
            Log.i(TAG, "clips: ${it.count()} texts from ${files.size} computers in ${System.currentTimeMillis() - t} ms")
        }
    }
}

/** The reason in words: one of its own, or that of the other sync. */
@android.annotation.SuppressLint("DiscouragedApi")
fun clipsError(context: Context, code: String): String {
    val name = code.replace(':', '_').lowercase()
    val id = listOf("clips_$name", "sync_$name").map { context.resources.getIdentifier(it, "string", context.packageName) }.firstOrNull { it != 0 }
    return if (id != null) context.getString(id) else context.getString(R.string.sync_e_other, code.removePrefix("E:"))
}
