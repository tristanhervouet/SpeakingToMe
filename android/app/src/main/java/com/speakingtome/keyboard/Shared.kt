package com.speakingtome.keyboard

import android.content.ClipDescription
import android.content.Context
import android.net.Uri
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import androidx.core.content.FileProvider
import androidx.core.view.inputmethod.EditorInfoCompat
import androidx.core.view.inputmethod.InputConnectionCompat
import androidx.core.view.inputmethod.InputContentInfoCompat
import java.io.File

/**
 * The images given to another app: written by the keyboard in its field, when
 * that field takes images, or shared. Each one is a file of the cache, that
 * the app may read for a while and that is then erased.
 */
object Shared {
    private const val LIFE_MS = 60 * 60_000L

    private fun dir(context: Context) = File(context.cacheDir, "shared")

    /** Erases those the apps have had the time to read. */
    fun clean(context: Context) {
        dir(context).listFiles()?.filter { System.currentTimeMillis() - it.lastModified() > LIFE_MS }?.forEach { it.delete() }
    }

    fun put(context: Context, data: ByteArray, extension: String): Uri {
        clean(context)
        val file = File(dir(context).apply { mkdirs() }, "${System.nanoTime()}.$extension")
        file.writeBytes(data)
        return FileProvider.getUriForFile(context, context.packageName + ".shared", file)
    }

    /** Whether this field takes an image of this kind. */
    fun accepts(info: EditorInfo?, mime: String): Boolean =
        info != null && EditorInfoCompat.getContentMimeTypes(info).any { ClipDescription.compareMimeTypes(mime, it) }

    fun insert(ic: InputConnection, info: EditorInfo, uri: Uri, mime: String, name: String): Boolean =
        InputConnectionCompat.commitContent(
            ic, info, InputContentInfoCompat(uri, ClipDescription(name, arrayOf(mime)), null),
            InputConnectionCompat.INPUT_CONTENT_GRANT_READ_URI_PERMISSION, null,
        )
}
