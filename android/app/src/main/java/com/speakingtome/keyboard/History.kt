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
    SQLiteOpenHelper(context.applicationContext, "history.db", null, 3) {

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

    /** What the voice services consumed, in the order of [USAGE]. */
    class Usage(val values: LongArray = LongArray(USAGE.size)) {
        operator fun get(col: String) = values[USAGE.indexOf(col)]

        /** Estimated cost in US dollars: (Mistral, Gemini, Azure), at the Windows app's default prices. */
        fun cost(): Triple<Double, Double, Double> {
            val mistral = this["mistral_audio_ms"] / 60_000.0 * 0.0035 +
                (this["mistral_in"] * 1.5 + this["mistral_out"] * 7.5) / 1e6 +
                (this["mistral_small_in"] * 0.15 + this["mistral_small_out"] * 0.6) / 1e6
            val gemini = (this["gemini_in"] * 0.75 + this["gemini_out"] * 3.75) / 1e6
            val azure = this["azure_audio_ms"] / 60_000.0 * 0.006
            return Triple(mistral, gemini, azure)
        }
    }

    /** Everything the statistics page shows. */
    data class Details(
        val dictations: Long,
        val words: Long,
        val audioMs: Long,
        val corrections: Long,
        val minutesSaved: Double,
        val bestStreak: Int,
        val byCategory: List<Pair<String, Long>>,
        /** Words per day, the last 14 days, oldest first. */
        val days: List<Pair<String, Long>>,
        val usageMonth: Usage,
        val usageTotal: Usage,
        /** Dictations and corrections whose consumption is known. */
        val priced: Long,
    )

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
        if (oldVersion < 3) {
            // This phone's statistics per day and kind of app, with what the services consumed.
            db.execSQL(
                "CREATE TABLE detail (day TEXT NOT NULL, category TEXT NOT NULL, count INTEGER NOT NULL DEFAULT 0, " +
                    "words INTEGER NOT NULL DEFAULT 0, corrections INTEGER NOT NULL DEFAULT 0, priced INTEGER NOT NULL DEFAULT 0, " +
                    USAGE.joinToString(", ") { "$it INTEGER NOT NULL DEFAULT 0" } + ", PRIMARY KEY(day, category))",
            )
        }
    }

    /** A dictation written in a field; kept in the history only if it is on. */
    fun add(
        text: String, raw: String, app: String, category: String, language: String?, audioMs: Long, keep: Boolean,
        usage: List<com.speakingtome.core.ProviderUsage> = emptyList(),
    ) {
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
                addDetail(this, category, count = 1, words = words.toLong(), corrections = 0, usage = usage)
                setTransactionSuccessful()
            } finally {
                endTransaction()
            }
        }
    }

    /** A correction of text already written. */
    fun addCorrection(category: String, usage: com.speakingtome.core.ProviderUsage) {
        addDetail(writableDatabase, category, count = 0, words = 0, corrections = 1, usage = listOf(usage))
    }

    private fun addDetail(
        db: SQLiteDatabase, category: String, count: Int, words: Long, corrections: Int,
        usage: List<com.speakingtome.core.ProviderUsage>,
    ) {
        val u = LongArray(USAGE.size)
        for (p in usage) {
            fun add(col: String, v: ULong) { u[USAGE.indexOf(col)] += v.toLong() }
            when (p.provider) {
                "azure" -> add("azure_audio_ms", p.audioMs)
                "mistral" -> { add("mistral_audio_ms", p.audioMs); add("mistral_in", p.inputTokens); add("mistral_out", p.outputTokens) }
                "mistral-small" -> { add("mistral_small_in", p.inputTokens); add("mistral_small_out", p.outputTokens) }
                "gemini" -> { add("gemini_in", p.inputTokens); add("gemini_out", p.outputTokens) }
            }
        }
        val priced = if (usage.isEmpty()) 0 else 1
        val day = dayOf(System.currentTimeMillis())
        db.execSQL("INSERT INTO detail(day, category) VALUES(?, ?) ON CONFLICT(day, category) DO NOTHING", arrayOf(day, category))
        db.execSQL(
            "UPDATE detail SET count = count + ?, words = words + ?, corrections = corrections + ?, priced = priced + ?, " +
                USAGE.joinToString(", ") { "$it = $it + ?" } + " WHERE day = ? AND category = ?",
            (listOf<Any>(count, words, corrections, priced) + u.toList() + listOf(day, category)).toTypedArray(),
        )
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
     * Takes the text of the dictionary screen ("word", "said -> written", or
     * the shortcut "said => text", with \n for a line break, per line) and
     * records what changed: new lines added, missing lines
     * marked deleted, changed targets updated.
     */
    fun setDictionary(text: String) {
        val now = System.currentTimeMillis()
        val wanted = linkedMapOf<String, Pair<String, String>>() // lower(source) → kind, line
        for (raw in text.lines()) {
            val l = raw.trim()
            if (l.isEmpty() || l.startsWith("#")) continue
            val snippet = l.split("=>", limit = 2).map { it.trim() }
            val parts = l.split("->", limit = 2).map { it.trim() }
            val (kind, source, target) = when {
                // As in voice-core's Dictionary::parse: "=>" first, its text may hold "->".
                snippet.size == 2 && snippet[0].isNotEmpty() && snippet[1].isNotEmpty() ->
                    Triple("snippet", snippet[0], snippet[1].replace("\\n", "\n"))
                parts.size == 2 && parts[0].isNotEmpty() && parts[1].isNotEmpty() -> Triple("replace", parts[0], parts[1])
                else -> Triple("term", l, "")
            }
            if (source.length > 100 || target.length > (if (kind == "snippet") 4000 else 300)) continue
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
            buildList {
                while (c.moveToNext()) add(
                    when (c.getString(0)) {
                        "replace" -> "${c.getString(1)} -> ${c.getString(2)}"
                        // One line per entry: the line breaks of a shortcut are written \n.
                        "snippet" -> "${c.getString(1)} => ${c.getString(2).replace("\r\n", "\n").replace("\n", "\\n")}"
                        else -> c.getString(1)
                    },
                )
            }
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

    /** The statistics page: ours and the other devices' words, this phone's consumption. */
    fun details(): Details {
        val db = readableDatabase
        val all = db.rawQuery(
            "SELECT day, SUM(words), SUM(audio_ms), SUM(count) FROM (SELECT day, words, audio_ms, count FROM daily " +
                "UNION ALL SELECT day, words, audio_ms, count FROM remote_stats) GROUP BY day ORDER BY day",
            null,
        ).use { c -> buildList { while (c.moveToNext()) add(listOf(c.getString(0), c.getLong(1), c.getLong(2), c.getLong(3))) } }
        val words = all.sumOf { it[1] as Long }
        val audioMs = all.sumOf { it[2] as Long }
        val count = all.sumOf { it[3] as Long }
        val perDay = all.associate { it[0] as String to it[1] as Long }
        val cal = Calendar.getInstance().apply { add(Calendar.DAY_OF_YEAR, -13) }
        val days = (0 until 14).map { dayOf(cal.timeInMillis).also { cal.add(Calendar.DAY_OF_YEAR, 1) } }.map { it to (perDay[it] ?: 0L) }
        // The longest run of days in a row.
        var best = 0
        var run = 0
        var prev: Calendar? = null
        for (d in all.map { it[0] as String }) {
            val c = Calendar.getInstance().apply {
                val (y, m, dd) = d.split("-").map { it.toInt() }
                set(y, m - 1, dd, 12, 0, 0)
            }
            run = if (prev != null && (c.timeInMillis - prev.timeInMillis) / 86_400_000.0 in 0.5..1.5) run + 1 else 1
            best = maxOf(best, run)
            prev = c
        }
        val byCategory = db.rawQuery("SELECT category, SUM(words) FROM detail GROUP BY category HAVING SUM(words) > 0 ORDER BY SUM(words) DESC", null)
            .use { c -> buildList { while (c.moveToNext()) add(c.getString(0) to c.getLong(1)) } }
        fun usage(where: String, args: Array<String>): Pair<Usage, Long> =
            db.rawQuery("SELECT " + USAGE.joinToString(", ") { "SUM($it)" } + ", SUM(corrections), SUM(priced) FROM detail $where", args).use { c ->
                if (!c.moveToFirst()) Usage() to 0L
                else Usage(LongArray(USAGE.size) { c.getLong(it) }) to c.getLong(USAGE.size + 1)
            }
        val monthStart = dayOf(System.currentTimeMillis()).substring(0, 8) + "01"
        val (total, priced) = usage("", emptyArray())
        val corrections = db.rawQuery("SELECT SUM(corrections) FROM detail", null).use { if (it.moveToFirst()) it.getLong(0) else 0 }
        val minutes = audioMs / 60_000.0
        return Details(
            dictations = count,
            words = words,
            audioMs = audioMs,
            corrections = corrections,
            minutesSaved = maxOf(0.0, words / TYPING_WPM - minutes),
            bestStreak = best,
            byCategory = byCategory,
            days = days,
            usageMonth = usage("WHERE day >= ?", arrayOf(monthStart)).first,
            usageTotal = total,
            priced = priced,
        )
    }

    companion object {
        /** The typing speed the time saved is counted against, as on Windows. */
        private const val TYPING_WPM = 40.0
        val USAGE = listOf(
            "mistral_audio_ms", "mistral_in", "mistral_out", "gemini_in", "gemini_out",
            "mistral_small_in", "mistral_small_out", "azure_audio_ms",
        )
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
