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
    SQLiteOpenHelper(context.applicationContext, "history.db", null, 1) {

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
    }

    override fun onUpgrade(db: SQLiteDatabase, oldVersion: Int, newVersion: Int) {}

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
        val where = mutableListOf<String>()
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
            (if (where.isEmpty()) "" else " WHERE " + where.joinToString(" AND ")) +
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
        }, "id = ?", arrayOf(id.toString()))
        return addedWords(old, text)
    }

    fun delete(id: Long) {
        writableDatabase.delete("dictation", "id = ?", arrayOf(id.toString()))
    }

    /** Erases every text; statistics are kept. */
    fun clear() {
        writableDatabase.delete("dictation", null, null)
    }

    fun stats(): Stats {
        val days = readableDatabase.rawQuery("SELECT day, words, audio_ms FROM daily ORDER BY day DESC", null).use { c ->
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

        fun wordCount(text: String) = text.split(Regex("\\s+")).count { w -> w.any { it.isLetterOrDigit() } }

        private fun dayOf(ms: Long): String {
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
