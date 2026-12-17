package com.speakingtome.keyboard

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import com.speakingtome.core.AzureKey
import com.speakingtome.core.Keys
import org.json.JSONArray
import org.json.JSONObject
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** Settings (plain shared preferences) and API keys (encrypted with the Keystore). */
class Prefs(context: Context) {
    private val sp = context.applicationContext.getSharedPreferences("settings", Context.MODE_PRIVATE)

    var language: String
        get() = sp.getString("language", "auto")!!
        set(v) = sp.edit().putString("language", v).apply()

    /** Languages offered by the label of the keyboard, in order. */
    val favoriteLanguages: List<String>
        get() = listOf("auto", "fr", "en").let { base -> if (language in base) base else base + language }

    var style: String
        get() = sp.getString("style", "formal")!!
        set(v) = sp.edit().putString("style", v).apply()

    var level: String
        get() = sp.getString("level", "clean")!!
        set(v) = sp.edit().putString("level", v).apply()

    var voiceCommands: Boolean
        get() = sp.getBoolean("voice_commands", true)
        set(v) = sp.edit().putBoolean("voice_commands", v).apply()

    var useFieldText: Boolean
        get() = sp.getBoolean("use_field", false)
        set(v) = sp.edit().putBoolean("use_field", v).apply()

    var showLanguageBadge: Boolean
        get() = sp.getBoolean("lang_badge", true)
        set(v) = sp.edit().putBoolean("lang_badge", v).apply()

    var autoReturn: Boolean
        get() = sp.getBoolean("auto_return", false)
        set(v) = sp.edit().putBoolean("auto_return", v).apply()

    /** Where the bubble was left: side (0 left, 1 right) and height in pixels; -1 before the first move. */
    var bubbleSide: Int
        get() = sp.getInt("bubble_side", 1)
        set(v) = sp.edit().putInt("bubble_side", v).apply()

    var bubbleY: Int
        get() = sp.getInt("bubble_y", -1)
        set(v) = sp.edit().putInt("bubble_y", v).apply()

    /** Timings of the last dictation, shown in the settings: "audio,stt,rewrite,total,engine". */
    var lastTiming: String
        get() = sp.getString("last_timing", "")!!
        set(v) = sp.edit().putString("last_timing", v).apply()

    /** Keep the text of the dictations (statistics are kept either way). */
    var historyOn: Boolean
        get() = sp.getBoolean("history_on", true)
        set(v) = sp.edit().putBoolean("history_on", v).apply()

    var dictionary: String
        get() = sp.getString("dictionary", "")!!
        set(v) = sp.edit().putString("dictionary", v).apply()

    var instructions: String
        get() = sp.getString("instructions", "")!!
        set(v) = sp.edit().putString("instructions", v).apply()

    // --- Sync with Windows, through the Google Drive folder ---

    /** The key of the sync folder (from its passphrase), encrypted like the API keys; null when off. */
    var syncKey: ByteArray?
        get() = sp.getString("sync_key", null)?.let { runCatching { Base64.decode(decrypt(it), Base64.NO_WRAP) }.getOrNull() }
        set(v) = sp.edit().apply { if (v == null) remove("sync_key") else putString("sync_key", encrypt(Base64.encodeToString(v, Base64.NO_WRAP))) }.apply()

    /** This phone's name in the folder: `devices/<id>.stm`, written by this phone only. */
    val deviceId: String
        get() = sp.getString("device_id", null) ?: ("android-" + java.util.UUID.randomUUID().toString().replace("-", "").take(12))
            .also { sp.edit().putString("device_id", it).apply() }

    /** The Google account the folder is reached with. */
    var syncAccount: String
        get() = sp.getString("sync_account", "")!!
        set(v) = sp.edit().putString("sync_account", v).apply()

    /** Drive ids of the folder, its `devices` folder and this phone's file, found once. */
    var syncFolder: String
        get() = sp.getString("sync_folder", "")!!
        set(v) = sp.edit().putString("sync_folder", v).apply()
    var syncDevicesFolder: String
        get() = sp.getString("sync_devices", "")!!
        set(v) = sp.edit().putString("sync_devices", v).apply()
    var syncOwnFile: String
        get() = sp.getString("sync_own", "")!!
        set(v) = sp.edit().putString("sync_own", v).apply()

    /** The last pass: when, with how many other devices, and its error code if it failed. */
    var syncLast: Long
        get() = sp.getLong("sync_last", 0)
        set(v) = sp.edit().putLong("sync_last", v).apply()
    var syncDevices: Int
        get() = sp.getInt("sync_count", 0)
        set(v) = sp.edit().putInt("sync_count", v).apply()
    var syncError: String
        get() = sp.getString("sync_error", "")!!
        set(v) = sp.edit().putString("sync_error", v).apply()
    /** The hash of the last snapshot sent, so an unchanged one is not sent again. */
    var syncSentHash: Int
        get() = sp.getInt("sync_hash", 0)
        set(v) = sp.edit().putInt("sync_hash", v).apply()

    var keys: Keys
        get() = sp.getString("keys", null)?.let { runCatching { decodeKeys(decrypt(it)) }.getOrNull() }
            ?: Keys("", "", emptyList())
        set(v) = sp.edit().putString("keys", encrypt(encodeKeys(v))).apply()

    private fun encodeKeys(k: Keys): String = JSONObject()
        .put("mistral", k.mistral)
        .put("gemini", k.gemini)
        .put("azure", JSONArray(k.azure.map { JSONObject().put("region", it.region).put("key", it.key) }))
        .toString()

    private fun decodeKeys(s: String): Keys {
        val o = JSONObject(s)
        val azure = o.optJSONArray("azure") ?: JSONArray()
        return Keys(
            o.optString("mistral"),
            o.optString("gemini"),
            (0 until azure.length()).map { azure.getJSONObject(it).let { a -> AzureKey(a.getString("region"), a.getString("key")) } },
        )
    }

    private fun secretKey(): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        val gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        gen.init(
            KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .build(),
        )
        return gen.generateKey()
    }

    private fun encrypt(plain: String): String {
        val c = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.ENCRYPT_MODE, secretKey()) }
        return Base64.encodeToString(c.iv + c.doFinal(plain.toByteArray()), Base64.NO_WRAP)
    }

    private fun decrypt(stored: String): String {
        val bytes = Base64.decode(stored, Base64.NO_WRAP)
        val c = Cipher.getInstance("AES/GCM/NoPadding")
        c.init(Cipher.DECRYPT_MODE, secretKey(), GCMParameterSpec(128, bytes, 0, 12))
        return String(c.doFinal(bytes, 12, bytes.size - 12))
    }

    companion object {
        private const val ALIAS = "speaking-to-me-keys"
        val STYLES = listOf("formal", "casual", "very-casual")
        val LEVELS = listOf("raw", "clean", "rewrite")
        val LANGUAGES = listOf("auto", "fr", "en", "es", "de", "it", "pt", "nl", "pl", "ja")
    }
}
