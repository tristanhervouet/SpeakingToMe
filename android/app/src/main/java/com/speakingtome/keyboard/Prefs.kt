package com.speakingtome.keyboard

import android.content.Context
import android.content.SharedPreferences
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
    /** For what the dictation settings need besides the preferences (offline files, network). */
    val appContext: Context = context.applicationContext
    private val sp = context.applicationContext.getSharedPreferences("settings", Context.MODE_PRIVATE)

    var language: String
        get() = sp.getString("language", "auto")!!
        set(v) = sp.edit().putString("language", v).apply()

    /**
     * The languages of the quick switch (the bubble's badge, the keyboard's label), in the
     * order of [LANGUAGES]: the ones chosen, and always the current one, as on Windows.
     */
    var favoriteLanguages: List<String>
        get() {
            val chosen = sp.getString("favorite_languages", null)?.split(',')?.filter { it in LANGUAGES }
                ?.takeIf { it.isNotEmpty() } ?: listOf("auto", "fr", "en")
            return LANGUAGES.filter { it in chosen || it == language }
        }
        set(v) = sp.edit().putString("favorite_languages", v.filter { it in LANGUAGES }.distinct().joinToString(",")).apply()

    /** The style and level of one kind of app (email, messaging, ai, document, other). */
    fun styleOf(category: String): Pair<String, String> {
        val o = runCatching { JSONObject(sp.getString("styles", "{}")!!) }.getOrDefault(JSONObject()).optJSONObject(category)
        val (style, level) = defaultStyle(category)
        return (o?.optString("style")?.takeIf { it in STYLES } ?: style) to (o?.optString("level")?.takeIf { it in LEVELS } ?: level)
    }

    fun setStyleOf(category: String, style: String, level: String) {
        val all = runCatching { JSONObject(sp.getString("styles", "{}")!!) }.getOrDefault(JSONObject())
        all.put(category, JSONObject().put("style", style).put("level", level))
        sp.edit().putString("styles", all.toString()).apply()
    }

    /** As on Windows: casual for messages and AI prompts, formal for the rest; "other" keeps the older single setting. */
    private fun defaultStyle(category: String) = when (category) {
        "messaging", "ai" -> "casual" to "clean"
        "other" -> style to level
        else -> "formal" to "clean"
    }

    /** The kind the user chose for an app, or null to let the app find it. */
    fun categoryOverride(pkg: String): String? =
        runCatching { JSONObject(sp.getString("app_categories", "{}")!!) }.getOrNull()?.optString(pkg)?.takeIf { it in CATEGORIES }

    fun setCategoryOverride(pkg: String, category: String?) {
        val all = runCatching { JSONObject(sp.getString("app_categories", "{}")!!) }.getOrDefault(JSONObject())
        if (category == null) all.remove(pkg) else all.put(pkg, category)
        sp.edit().putString("app_categories", all.toString()).apply()
    }

    /** The apps dictated into, most recent first (at most 30), for the per-app setting. */
    val appsSeen: List<String>
        get() = runCatching { JSONObject(sp.getString("apps_seen", "{}")!!) }.getOrDefault(JSONObject()).let { o ->
            o.keys().asSequence().toList().sortedByDescending { o.optLong(it) }
        }

    fun sawApp(pkg: String) {
        if (pkg.isEmpty() || pkg == "com.speakingtome.keyboard") return
        val o = runCatching { JSONObject(sp.getString("apps_seen", "{}")!!) }.getOrDefault(JSONObject())
        o.put(pkg, System.currentTimeMillis())
        val keep = o.keys().asSequence().toList().sortedByDescending { o.optLong(it) }.take(30).toSet()
        o.keys().asSequence().toList().filter { it !in keep }.forEach { o.remove(it) }
        sp.edit().putString("apps_seen", o.toString()).apply()
    }

    /** When the shared settings (languages, styles) were last changed here, to merge with Windows. */
    var settingsUpdatedAt: Long
        get() = sp.getLong("settings_updated_at", 0)
        set(v) = sp.edit().putLong("settings_updated_at", v).apply()

    var style: String
        get() = sp.getString("style", "formal")!!
        set(v) = sp.edit().putString("style", v).apply()

    var level: String
        get() = sp.getString("level", "clean")!!
        set(v) = sp.edit().putString("level", v).apply()

    var voiceCommands: Boolean
        get() = sp.getBoolean("voice_commands", true)
        set(v) = sp.edit().putBoolean("voice_commands", v).apply()

    /** Offer to add the names fixed by hand after a dictation (never without the user's OK). */
    var learnWords: Boolean
        get() = sp.getBoolean("learn_words", true)
        set(v) = sp.edit().putBoolean("learn_words", v).apply()

    var useFieldText: Boolean
        get() = sp.getBoolean("use_field", false)
        set(v) = sp.edit().putBoolean("use_field", v).apply()

    var showLanguageBadge: Boolean
        get() = sp.getBoolean("lang_badge", true)
        set(v) = sp.edit().putBoolean("lang_badge", v).apply()

    /** When the releases were last looked at, the newer one found ("version\nurl"), and the one notified. */
    var updateCheckedAt: Long
        get() = sp.getLong("update_checked", 0)
        set(v) = sp.edit().putLong("update_checked", v).apply()
    var updateAvailable: String
        get() = sp.getString("update_available", "")!!
        set(v) = sp.edit().putString("update_available", v).apply()
    var askedNotifications: Boolean
        get() = sp.getBoolean("asked_notifications", false)
        set(v) = sp.edit().putBoolean("asked_notifications", v).apply()
    var updateNotified: String
        get() = sp.getString("update_notified", "")!!
        set(v) = sp.edit().putString("update_notified", v).apply()

    /**
     * Apps whose fields insert the text given by accessibility instead of
     * replacing theirs: the bubble pastes there. Gmail's message body is one.
     */
    val pasteApps: Set<String>
        get() = sp.getString("paste_apps", null)?.split(',')?.filter { it.isNotEmpty() }?.toSet() ?: setOf("com.google.android.gm")

    fun addPasteApp(pkg: String) {
        if (pkg.isEmpty() || pkg in pasteApps) return
        sp.edit().putString("paste_apps", (pasteApps + pkg).joinToString(",")).apply()
    }

    /** A sound when listening starts and ends; off by default, as on Windows. */
    var dictationSounds: Boolean
        get() = sp.getBoolean("dictation_sounds", false)
        set(v) = sp.edit().putBoolean("dictation_sounds", v).apply()

    /** A short glow over the text written (by the bubble); on by default, as on Windows. */
    var insertEffect: Boolean
        get() = sp.getBoolean("insert_effect", true)
        set(v) = sp.edit().putBoolean("insert_effect", v).apply()

    /** The language of the phone, even when this app was given another one. */
    val phoneLanguage: String
        get() {
            val all = if (android.os.Build.VERSION.SDK_INT >= 33) {
                appContext.getSystemService(android.app.LocaleManager::class.java).systemLocales
            } else {
                android.content.res.Resources.getSystem().configuration.locales
            }
            return if (all.isEmpty) "en" else all[0].language
        }

    /** The arrangements kept (azerty, qwerty, qwertz), changed by a swipe on the space bar; first, that of the phone's language. */
    var keyLayouts: List<String>
        get() {
            val kept = sp.getString("key_layouts", null)?.split(',').orEmpty()
            return Layouts.NAMES.filter { it in kept }.ifEmpty {
                // Chosen in version 0.11, before there could be several.
                val one = sp.getString("key_layout", null)?.takeIf { it in Layouts.NAMES }
                listOf(one ?: Layouts.forLanguage(phoneLanguage))
            }
        }
        set(v) = sp.edit().putString("key_layouts", v.joinToString(",")).apply()

    /** The arrangement in use, always one of those kept. */
    var keyLayout: String
        get() = sp.getString("key_layout", null).let { l -> keyLayouts.let { if (l in it) l!! else it.first() } }
        set(v) = sp.edit().putString("key_layout", v).apply()

    var numberRow: Boolean
        get() = sp.getBoolean("number_row", true)
        set(v) = sp.edit().putBoolean("number_row", v).apply()

    /** The buttons left of the large microphone. */
    var showKeyboardSwitch: Boolean
        get() = sp.getBoolean("show_switch", true)
        set(v) = sp.edit().putBoolean("show_switch", v).apply()
    var showDictationLanguage: Boolean
        get() = sp.getBoolean("show_language", true)
        set(v) = sp.edit().putBoolean("show_language", v).apply()

    /** The GIFs open on a search made from the text being written. */
    var gifsFromText: Boolean
        get() = sp.getBoolean("gifs_from_text", true)
        set(v) = sp.edit().putBoolean("gifs_from_text", v).apply()
    var showGifs: Boolean
        get() = sp.getBoolean("show_gifs", true)
        set(v) = sp.edit().putBoolean("show_gifs", v).apply()

    var keyVibration: Boolean
        get() = sp.getBoolean("key_vibration", true)
        set(v) = sp.edit().putBoolean("key_vibration", v).apply()

    /** One of `Look.MODES`, and the style used when it is dark, one of `Look.DARK`. */
    var keyTheme: String
        get() = sp.getString("key_theme", "auto")!!
        set(v) = sp.edit().putString("key_theme", v).apply()
    var keyDark: String
        get() = sp.getString("key_dark", "grey")!!
        set(v) = sp.edit().putString("key_dark", v).apply()

    /** The keys on one side: "off", "left" or "right". */
    var oneHand: String
        get() = sp.getString("one_hand", "off")!!
        set(v) = sp.edit().putString("one_hand", v).apply()
    /** The side used last. */
    var handSide: String
        get() = sp.getString("hand_side", "right")!!
        set(v) = sp.edit().putString("hand_side", v).apply()

    /** The skin colour of the emojis (a character of Unicode), or "" for the yellow one. */
    var skinTone: String
        get() = sp.getString("skin_tone", "")!!
        set(v) = sp.edit().putString("skin_tone", v).apply()

    fun listen(l: SharedPreferences.OnSharedPreferenceChangeListener) = sp.registerOnSharedPreferenceChangeListener(l)
    fun ignore(l: SharedPreferences.OnSharedPreferenceChangeListener) = sp.unregisterOnSharedPreferenceChangeListener(l)

    /** small, normal or large. */
    var keySize: String
        get() = sp.getString("key_size", "normal")!!
        set(v) = sp.edit().putString("key_size", v).apply()

    var suggestions: Boolean
        get() = sp.getBoolean("suggestions", true)
        set(v) = sp.edit().putBoolean("suggestions", v).apply()

    var autoCorrect: Boolean
        get() = sp.getBoolean("auto_correct", true)
        set(v) = sp.edit().putBoolean("auto_correct", v).apply()

    /** Unknown words typed, and how many times: on this phone only, never synced. */
    var typedWords: String
        get() = sp.getString("typed_words", "{}")!!
        set(v) = sp.edit().putString("typed_words", v).apply()

    var recentEmojis: List<String>
        get() = sp.getString("recent_emojis", "")!!.split(' ').filter { it.isNotEmpty() }
        set(v) = sp.edit().putString("recent_emojis", v.joinToString(" ")).apply()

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

    // --- The history of WinPaste, only read ---

    /** The key of the WinPaste folder, encrypted like the API keys; null when off. */
    var clipsKey: ByteArray?
        get() = sp.getString("clips_key", null)?.let { runCatching { Base64.decode(decrypt(it), Base64.NO_WRAP) }.getOrNull() }
        set(v) = sp.edit().apply { if (v == null) remove("clips_key") else putString("clips_key", encrypt(Base64.encodeToString(v, Base64.NO_WRAP))) }.apply()
    val clipsOn: Boolean get() = sp.contains("clips_key")

    /** The Drive id of its `devices` folder, and when it was last read. */
    var clipsFolder: String
        get() = sp.getString("clips_folder", "")!!
        set(v) = sp.edit().putString("clips_folder", v).apply()
    /** The one of its images, found when the first is shown. */
    var clipsBlobs: String
        get() = sp.getString("clips_blobs", "")!!
        set(v) = sp.edit().putString("clips_blobs", v).apply()
    var clipsLast: Long
        get() = sp.getLong("clips_last", 0)
        set(v) = sp.edit().putLong("clips_last", v).apply()

    /** The texts copied on this phone go there too. */
    var clipsSend: Boolean
        get() = sp.getBoolean("clips_send", true)
        set(v) = sp.edit().putBoolean("clips_send", v).apply()

    /** Also those their app marks as confidential, such as passwords. */
    var clipsSecret: Boolean
        get() = sp.getBoolean("clips_secret", false)
        set(v) = sp.edit().putBoolean("clips_secret", v).apply()

    /** When the last copy seen was made, so as to take each one once. */
    var clipsCopied: Long
        get() = sp.getLong("clips_copied", 0)
        set(v) = sp.edit().putLong("clips_copied", v).apply()

    /** The Drive id of this phone's file, what it holds, and whether it is behind. */
    var clipsFile: String
        get() = sp.getString("clips_file", "")!!
        set(v) = sp.edit().putString("clips_file", v).apply()
    var clipsSent: String
        get() = sp.getString("clips_sent", "")!!
        set(v) = sp.edit().putString("clips_sent", v).apply()
    var clipsWaiting: Boolean
        get() = sp.getBoolean("clips_waiting", false)
        set(v) = sp.edit().putBoolean("clips_waiting", v).apply()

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
        val LANGUAGES = listOf("auto", "fr", "en", "es", "de", "it", "pt", "nl", "pl", "ja", "zh", "ar")
        val HANDS = listOf("off", "right", "left")
        val KEY_SIZES = listOf("small", "normal", "large")
        val CATEGORIES = listOf("email", "messaging", "ai", "document", "other")
    }
}
