package com.speakingtome.keyboard

import android.content.ContentValues
import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteOpenHelper
import java.util.Calendar

/**
 * Past dictations and statistics, as on Windows: the text only (never the
 * audio), on this phone only. Statistics are kept per day as numbers, so they
 * stay when the history is erased or turned off.
 */
class History private constructor(context: Context) :
    SQLiteOpenHelper(context.applicationContext, "history.db", null, 2) {

    data class Item(
        val id: Long,
        val createdAt: Long,
        val text: String,
        /** Package of the app the text was written in. */
        val app: String,
        val category: String,
        val language: String?,
        val words: Int,
    )

    data class Stats(val wordsThisWeek: Long, val wordsPerMinute: Int, val streak: Int)

    override fun onCreate(db: SQLiteDatabase) {
        db.execSQL(
            """CREATE TABLE dictation (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                created_at INTEGER NOT NULL,
                text TEXT NOT NULL,
                raw TEXT NOT NULL,
                app TEXT NOT NULL,
                category TEXT NOT NULL,
                language TEXT,
                words INTEGER NOT NULL
            )""",
        )
        db.execSQL("CREATE INDEX dictation_created ON dictation(created_at)")
        // One row per day ("2026-12-16"): what the statistics are made of.
        db.execSQL("CREATE TABLE daily (day TEXT PRIMARY KEY, words INTEGER NOT NULL, audio_ms INTEGER NOT NULL, count INTEGER NOT NULL)")
        onUpgrade(db, 1, 2)
    }

    override fun onUpgrade(db: SQLiteDatabase, oldVersion: Int, newVersion: Int) {
        if (oldVersion < 2) {
            // For the sync with Windows: an id shared by every device, when the row last changed,
            // and deletions kept (without their text) so the other devices delete it too.
            db.execSQL("ALTER TABLE dictation ADD COLUMN uid TEXT")
            db.execSQL("ALTER TABLE dictation ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0")
            db.execSQL("ALTER TABLE dictation ADD COLUMN deleted INTEGER NOT NULL DEFAULT 0")
            db.execSQL("ALTER TABLE dictation ADD COLUMN audio_ms INTEGER NOT NULL DEFAULT 0")
            db.execSQL("UPDATE dictation SET uid = lower(hex(randomblob(16))), updated_at = created_at")
            db.execSQL("CREATE UNIQUE INDEX dictation_uid ON dictation(uid)")
            // The dictionary, row by row as on Windows (the screen shows it as text).
            db.execSQL(
                """CREATE TABLE dictionary (
                    id TEXT PRIMARY KEY,
                    kind TEXT NOT NULL,
                    source TEXT NOT NULL,
                    target TEXT NOT NULL DEFAULT '',
                    created_at INTEGER NOT NULL,
                    updated_at INTEGER NOT NULL,
                    deleted INTEGER NOT NULL DEFAULT 0
                )""",
            )
            // The statistics of the other devices, replaced at each sync, added to ours.
            db.execSQL("CREATE TABLE remote_stats (device TEXT NOT NULL, day TEXT NOT NULL, words INTEGER NOT NULL, audio_ms INTEGER NOT NULL, count INTEGER NOT NULL, PRIMARY KEY(device, day))")
        }
    }

    /** A dictation written in a field; kept in the history only if it is on. */
    fun add(text: String, raw: String, app: String, category: String, language: String?, audioMs: Long, keep: Boolean) {
        val now = System.currentTimeMillis()
        val words = wordCount(text)
        writableDatabase.apply {
            beginTransaction()
            try {
                if (keep) {
                    insert("dictation", null, ContentValues().apply {
                        put("created_at", now)
                        put("text", text.trim())
                        put("raw", raw)
                        put("app", app)
                        put("category", category)
                        put("language", language)
                        put("words", words)
                        put("uid", newId())
                        put("updated_at", now)
                        put("audio_ms", audioMs)
                    })
                    // The oldest go once the history is long.
                    execSQL("DELETE FROM dictation WHERE id NOT IN (SELECT id FROM dictation ORDER BY created_at DESC LIMIT $MAX)")
                }
                execSQL(
                    "INSERT INTO daily(day, words, audio_ms, count) VALUES(?, ?, ?, 1) " +
                        "ON CONFLICT(day) DO UPDATE SET words = words + excluded.words, audio_ms = audio_ms + excluded.audio_ms, count = count + 1",
                    arrayOf(dayOf(now), words, audioMs),
                )
                setTransactionSuccessful()
            } finally {
                endTransaction()
            }
        }
    }

    /** Most recent first; `query` filters on the text; `before` pages. */
    fun list(query: String = "", before: Long? = null, limit: Int = PAGE): List<Item> {
        val where = mutableListOf("deleted = 0")
        val args = mutableListOf<String>()
        if (query.isNotBlank()) {
            where += "text LIKE ? ESCAPE '\\'"
            args += "%" + query.trim().replace("\\", "\\\\").replace("%", "\\%").replace("_", "\\_") + "%"
        }
        if (before != null) {
            where += "created_at < ?"
            args += before.toString()
        }
        val sql = "SELECT id, created_at, text, app, category, language, words FROM dictation" +
            " WHERE " + where.joinToString(" AND ") +
            " ORDER BY created_at DESC LIMIT $limit"
        return readableDatabase.rawQuery(sql, args.toTypedArray()).use { c ->
            buildList {
                while (c.moveToNext()) {
                    add(Item(c.getLong(0), c.getLong(1), c.getString(2), c.getString(3), c.getString(4), c.getString(5), c.getInt(6)))
                }
            }
        }
    }

    /** Saves an edited text; returns the words it adds, to offer them for the dictionary. */
    fun update(id: Long, text: String): List<String> {
        val old = readableDatabase.rawQuery("SELECT text FROM dictation WHERE id = ?", arrayOf(id.toString())).use {
            if (it.moveToFirst()) it.getString(0) else null
        } ?: return emptyList()
        writableDatabase.update("dictation", ContentValues().apply {
            put("text", text.trim())
            put("words", wordCount(text))
            put("updated_at", System.currentTimeMillis())
        }, "id = ?", arrayOf(id.toString()))
        return addedWords(old, text)
    }

    /** The text goes; the row stays, marked deleted, so the other devices delete it too. */
    fun delete(id: Long) {
        writableDatabase.execSQL(
            "UPDATE dictation SET deleted = 1, text = '', raw = '', updated_at = ? WHERE id = ?",
            arrayOf(System.currentTimeMillis(), id),
        )
    }

    /** Erases every text; statistics are kept. */
    fun clear() {
        writableDatabase.execSQL("UPDATE dictation SET deleted = 1, text = '', raw = '', updated_at = ? WHERE deleted = 0", arrayOf(System.currentTimeMillis()))
    }

    // --- The dictionary, kept as rows for the sync; the screen edits it as text ---

    /**
     * Takes the text of the dictionary screen ("word", or "said -> written"
     * per line) and records what changed: new lines added, missing lines
     * marked deleted, changed targets updated.
     */
    fun setDictionary(text: String) {
        val now = System.currentTimeMillis()
        val wanted = linkedMapOf<String, Pair<String, String>>() // lower(source) → kind, line
        for (raw in text.lines()) {
            val l = raw.trim()
            if (l.isEmpty() || l.startsWith("#")) continue
            val parts = l.split("->", limit = 2).map { it.trim() }
            val (kind, source, target) =
                if (parts.size == 2 && parts[0].isNotEmpty() && parts[1].isNotEmpty()) Triple("replace", parts[0], parts[1]) else Triple("term", l, "")
            if (source.length > 100 || target.length > 300) continue
            wanted[source.lowercase()] = kind to (source + "\u0000" + target)
        }
        val db = writableDatabase
        db.beginTransaction()
        try {
            val live = db.rawQuery("SELECT id, kind, source, target FROM dictionary WHERE deleted = 0", null).use { c ->
                buildList { while (c.moveToNext()) add(listOf(c.getString(0), c.getString(1), c.getString(2), c.getString(3))) }
            }
            val seen = mutableSetOf<String>()
            for ((id, kind, source, target) in live) {
                val key = source.lowercase()
                val w = wanted[key]
                if (w == null || key in seen) {
                    db.execSQL("UPDATE dictionary SET deleted = 1, updated_at = ? WHERE id = ?", arrayOf(now, id))
                    continue
                }
                seen += key
                val (wSource, wTarget) = w.second.split("\u0000", limit = 2)
                if (w.first != kind || wSource != source || wTarget != target) {
                    db.update("dictionary", ContentValues().apply {
                        put("kind", w.first); put("source", wSource); put("target", wTarget); put("updated_at", now)
                    }, "id = ?", arrayOf(id))
                }
            }
            for ((key, w) in wanted) {
                if (key in seen) continue
                val (wSource, wTarget) = w.second.split("\u0000", limit = 2)
                db.insert("dictionary", null, ContentValues().apply {
                    put("id", newId()); put("kind", w.first); put("source", wSource); put("target", wTarget)
                    put("created_at", now); put("updated_at", now); put("deleted", 0)
                })
            }
            db.setTransactionSuccessful()
        } finally {
            db.endTransaction()
        }
    }

    /** The dictionary as the screen shows it, after a sync brought changes. */
    fun dictionaryText(): String =
        readableDatabase.rawQuery("SELECT kind, source, target FROM dictionary WHERE deleted = 0 ORDER BY created_at, lower(source)", null).use { c ->
            buildList { while (c.moveToNext()) add(if (c.getString(0) == "replace") "${c.getString(1)} -> ${c.getString(2)}" else c.getString(1)) }
        }.joinToString("\n")

    fun stats(): Stats {
        // Ours and those of the other devices (Windows), added up.
        val days = readableDatabase.rawQuery(
            "SELECT day, SUM(words), SUM(audio_ms) FROM (SELECT day, words, audio_ms FROM daily " +
                "UNION ALL SELECT day, words, audio_ms FROM remote_stats) GROUP BY day ORDER BY day DESC",
            null,
        ).use { c ->
            buildList { while (c.moveToNext()) add(Triple(c.getString(0), c.getLong(1), c.getLong(2))) }
        }
        val weekStart = Calendar.getInstance().apply {
            firstDayOfWeek = Calendar.MONDAY
            set(Calendar.DAY_OF_WEEK, Calendar.MONDAY)
            if (timeInMillis > System.currentTimeMillis()) add(Calendar.DAY_OF_YEAR, -7)
        }.let { dayOf(it.timeInMillis) }
        val week = days.filter { it.first >= weekStart }.sumOf { it.second }
        val words = days.sumOf { it.second }
        val minutes = days.sumOf { it.third } / 60_000.0
        val wpm = if (minutes > 0.1) (words / minutes).toInt() else 0
        // Days in a row up to today (or yesterday, when nothing was said yet today).
        val dates = days.map { it.first }.toSet()
        val cal = Calendar.getInstance()
        if (dayOf(cal.timeInMillis) !in dates) cal.add(Calendar.DAY_OF_YEAR, -1)
        var streak = 0
        while (dayOf(cal.timeInMillis) in dates) {
            streak++
            cal.add(Calendar.DAY_OF_YEAR, -1)
        }
        return Stats(week, wpm, streak)
    }

    companion object {
        const val PAGE = 50
        private const val MAX = 5000

        @Volatile private var instance: History? = null

        /** One connection for the app, the keyboard and the bubble. */
        fun get(context: Context): History =
            instance ?: synchronized(this) { instance ?: History(context).also { instance = it } }

        /** 32 hex digits, like the ids of the Windows app. */
        fun newId(): String = java.util.UUID.randomUUID().toString().replace("-", "")

        fun wordCount(text: String) = text.split(Regex("\\s+")).count { w -> w.any { it.isLetterOrDigit() } }

        fun dayOf(ms: Long): String {
            val c = Calendar.getInstance().apply { timeInMillis = ms }
            return "%04d-%02d-%02d".format(c.get(Calendar.YEAR), c.get(Calendar.MONTH) + 1, c.get(Calendar.DAY_OF_MONTH))
        }

        /** The words of `new` that `old` did not have, as Windows does (3 letters or more, at most 8). */
        fun addedWords(old: String, new: String): List<String> {
            val split = Regex("[^\\p{L}\\p{N}'-]+")
            val before = old.split(split).toSet()
            return new.split(split)
                .map { it.trim('-', '\'') }
                .filter { it.length >= 3 && it !in before }
                .distinct()
                .take(8)
        }
    }
}
