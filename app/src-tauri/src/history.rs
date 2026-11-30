//! Dictation history and statistics, in the same SQLite database.
//!
//! The history keeps text only (never audio) and can be limited or turned
//! off. Statistics are kept per day as numbers, so they survive when the
//! history is cleared.

use chrono::{Datelike, Duration as Days, Local, NaiveDate, TimeZone};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use crate::db::now_ms;

/// Typing speed used to estimate the time saved (words per minute).
const TYPING_WPM: f64 = 40.0;

pub fn migrate(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS dictation (
             id TEXT PRIMARY KEY,
             created_at INTEGER NOT NULL,
             app TEXT,
             category TEXT NOT NULL,
             language TEXT,
             raw_text TEXT NOT NULL,
             final_text TEXT NOT NULL,
             audio_ms INTEGER NOT NULL,
             words INTEGER NOT NULL,
             corrections INTEGER NOT NULL,
             total_ms INTEGER NOT NULL,
             updated_at INTEGER NOT NULL,
             deleted INTEGER NOT NULL DEFAULT 0
         );
         CREATE INDEX IF NOT EXISTS dictation_created ON dictation(created_at);
         -- Counts made on the other PCs (sync), replaced at each sync.
         CREATE TABLE IF NOT EXISTS remote_stats (
             device TEXT NOT NULL,
             day TEXT NOT NULL,
             category TEXT NOT NULL,
             dictations INTEGER NOT NULL DEFAULT 0,
             words INTEGER NOT NULL DEFAULT 0,
             audio_ms INTEGER NOT NULL DEFAULT 0,
             corrections INTEGER NOT NULL DEFAULT 0,
             PRIMARY KEY (device, day, category)
         );
         CREATE TABLE IF NOT EXISTS daily_stats (
             day TEXT NOT NULL,
             category TEXT NOT NULL,
             dictations INTEGER NOT NULL DEFAULT 0,
             words INTEGER NOT NULL DEFAULT 0,
             audio_ms INTEGER NOT NULL DEFAULT 0,
             corrections INTEGER NOT NULL DEFAULT 0,
             PRIMARY KEY (day, category)
         );",
    )
}

fn local_day(ms: i64) -> String {
    Local
        .timestamp_millis_opt(ms)
        .single()
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

pub struct NewDictation<'a> {
    pub app: Option<&'a str>,
    pub category: &'a str,
    pub language: Option<&'a str>,
    pub raw: &'a str,
    pub text: &'a str,
    pub audio_ms: u64,
    pub total_ms: u64,
}

/// Counts the dictation in the statistics, and stores its text if the
/// history is on. Returns the id of the stored entry.
pub fn record(conn: &Connection, d: &NewDictation, keep_history: bool) -> rusqlite::Result<Option<String>> {
    let now = now_ms();
    let words = voice_core::metrics::word_count(d.text) as i64;
    let corrections = voice_core::metrics::word_edits(d.raw, d.text) as i64;
    conn.execute(
        "INSERT INTO daily_stats (day, category, dictations, words, audio_ms, corrections) VALUES (?1, ?2, 1, ?3, ?4, ?5)
         ON CONFLICT(day, category) DO UPDATE SET dictations = dictations + 1, words = words + ?3,
             audio_ms = audio_ms + ?4, corrections = corrections + ?5",
        params![local_day(now), d.category, words, d.audio_ms as i64, corrections],
    )?;
    if !keep_history {
        return Ok(None);
    }
    let id = crate::db::new_id();
    conn.execute(
        "INSERT INTO dictation (id, created_at, app, category, language, raw_text, final_text, audio_ms, words,
             corrections, total_ms, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?2)",
        params![
            id,
            now,
            d.app,
            d.category,
            d.language,
            d.raw,
            d.text,
            d.audio_ms as i64,
            words,
            corrections,
            d.total_ms as i64
        ],
    )?;
    Ok(Some(id))
}

#[derive(Debug, Clone, Serialize)]
pub struct Item {
    pub id: String,
    pub created_at: i64,
    pub app: Option<String>,
    pub category: String,
    pub language: Option<String>,
    pub text: String,
    pub audio_ms: i64,
    pub words: i64,
    pub total_ms: i64,
}

/// Newest first; `before` (a created_at) pages through older entries.
pub fn list(conn: &Connection, query: &str, before: Option<i64>, limit: u32) -> rusqlite::Result<Vec<Item>> {
    let pattern = format!("%{}%", query.trim().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
    let mut st = conn.prepare(
        "SELECT id, created_at, app, category, language, final_text, audio_ms, words, total_ms FROM dictation
         WHERE deleted = 0 AND created_at < ?1 AND (?2 = '%%' OR final_text LIKE ?2 ESCAPE '\\')
         ORDER BY created_at DESC LIMIT ?3",
    )?;
    let rows = st.query_map(params![before.unwrap_or(i64::MAX), pattern, limit.min(500)], |r| {
        Ok(Item {
            id: r.get(0)?,
            created_at: r.get(1)?,
            app: r.get(2)?,
            category: r.get(3)?,
            language: r.get(4)?,
            text: r.get(5)?,
            audio_ms: r.get(6)?,
            words: r.get(7)?,
            total_ms: r.get(8)?,
        })
    })?;
    rows.collect()
}

pub fn get_text(conn: &Connection, id: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row("SELECT final_text FROM dictation WHERE id = ?1 AND deleted = 0", [id], |r| r.get(0))
        .optional()
}

/// Saves an edited text; returns the words the user added, which are
/// candidates for the dictionary (names the voice service got wrong).
pub fn update_text(conn: &Connection, id: &str, text: &str) -> rusqlite::Result<Vec<String>> {
    let Some(old) = get_text(conn, id)? else { return Ok(Vec::new()) };
    conn.execute(
        "UPDATE dictation SET final_text = ?2, words = ?3, updated_at = ?4 WHERE id = ?1",
        params![id, text, voice_core::metrics::word_count(text) as i64, now_ms()],
    )?;
    let before: Vec<&str> = old.split(|c: char| !c.is_alphanumeric() && c != '-' && c != '\'').collect();
    let mut added: Vec<String> = Vec::new();
    for w in text.split(|c: char| !c.is_alphanumeric() && c != '-' && c != '\'') {
        let w = w.trim_matches(|c: char| c == '-' || c == '\'');
        if w.chars().count() >= 3 && !before.contains(&w) && !added.iter().any(|a| a == w) {
            added.push(w.to_string());
        }
    }
    added.truncate(8);
    Ok(added)
}

pub fn delete(conn: &Connection, id: &str) -> rusqlite::Result<()> {
    conn.execute("UPDATE dictation SET deleted = 1, final_text = '', raw_text = '', updated_at = ?2 WHERE id = ?1", params![
        id,
        now_ms()
    ])?;
    Ok(())
}

/// Erases the text of every dictation (statistics are kept). The rows stay
/// as empty "deleted" markers so the erasure reaches the other synced PCs.
pub fn clear(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE dictation SET deleted = 1, raw_text = '', final_text = '', app = NULL, updated_at = ?1 WHERE deleted = 0",
        [now_ms()],
    )?;
    conn.execute_batch("VACUUM")?;
    Ok(())
}

/// This PC's statistics plus those of the other synced PCs.
const ALL_STATS: &str = "(SELECT day, category, dictations, words, audio_ms, corrections FROM daily_stats
    UNION ALL SELECT day, category, dictations, words, audio_ms, corrections FROM remote_stats)";

/// Removes dictations older than `days` (0 = keep everything).
pub fn purge(conn: &Connection, days: u32) -> rusqlite::Result<usize> {
    if days == 0 {
        return Ok(0);
    }
    let cutoff = now_ms() - days as i64 * 86_400_000;
    conn.execute("DELETE FROM dictation WHERE created_at < ?1", [cutoff])
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Stats {
    pub dictations: i64,
    pub words: i64,
    pub audio_ms: i64,
    pub corrections: i64,
    /// Words per minute of speech.
    pub wpm: f64,
    /// Estimated minutes saved compared with typing at 40 words per minute.
    pub minutes_saved: f64,
    pub words_this_week: i64,
    pub current_streak: u32,
    pub best_streak: u32,
    /// Words per category, largest first.
    pub by_category: Vec<(String, i64)>,
    /// Words per day over the last year: ("YYYY-MM-DD", words).
    pub days: Vec<(String, i64)>,
}

pub fn stats(conn: &Connection) -> rusqlite::Result<Stats> {
    let mut s = Stats::default();
    conn.query_row(
        &format!(
            "SELECT COALESCE(SUM(dictations), 0), COALESCE(SUM(words), 0), COALESCE(SUM(audio_ms), 0),
                    COALESCE(SUM(corrections), 0) FROM {ALL_STATS}"
        ),
        [],
        |r| {
            s.dictations = r.get(0)?;
            s.words = r.get(1)?;
            s.audio_ms = r.get(2)?;
            s.corrections = r.get(3)?;
            Ok(())
        },
    )?;
    let minutes = s.audio_ms as f64 / 60_000.0;
    if minutes > 0.0 {
        s.wpm = s.words as f64 / minutes;
    }
    s.minutes_saved = (s.words as f64 / TYPING_WPM - minutes).max(0.0);

    let mut st = conn.prepare(&format!("SELECT category, SUM(words) FROM {ALL_STATS} GROUP BY category ORDER BY 2 DESC"))?;
    s.by_category = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;

    let today = Local::now().date_naive();
    let from = (today - Days::days(371)).format("%Y-%m-%d").to_string();
    let mut st = conn.prepare(&format!("SELECT day, SUM(words) FROM {ALL_STATS} WHERE day >= ?1 GROUP BY day ORDER BY day"))?;
    s.days = st.query_map([from], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;

    let week_start = today - Days::days(today.weekday().num_days_from_monday() as i64);
    let week = week_start.format("%Y-%m-%d").to_string();
    s.words_this_week = s.days.iter().filter(|(d, _)| *d >= week).map(|(_, w)| w).sum();
    let (current, best) = streaks(&s.days, today);
    s.current_streak = current;
    s.best_streak = best;
    Ok(s)
}

/// Current streak (ending today or yesterday) and best streak, in days.
fn streaks(days: &[(String, i64)], today: NaiveDate) -> (u32, u32) {
    let active: Vec<NaiveDate> = days
        .iter()
        .filter(|(_, w)| *w > 0)
        .filter_map(|(d, _)| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
        .collect();
    let (mut best, mut run) = (0u32, 0u32);
    let mut prev: Option<NaiveDate> = None;
    for d in &active {
        run = if prev.is_some_and(|p| *d - p == Days::days(1)) { run + 1 } else { 1 };
        best = best.max(run);
        prev = Some(*d);
    }
    let current = match active.last() {
        Some(last) if today - *last <= Days::days(1) => run,
        _ => 0,
    };
    (current, best)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_lists_and_counts() {
        let dir = std::env::temp_dir().join(format!("stm-hist-{}", crate::db::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let c = crate::db::open(&dir.join("t.db")).unwrap();
        let d = NewDictation {
            app: Some("outlook"),
            category: "email",
            language: Some("fr"),
            raw: "euh bonjour Sophie",
            text: "Bonjour Sophie,",
            audio_ms: 3000,
            total_ms: 1500,
        };
        let id = record(&c, &d, true).unwrap().unwrap();
        record(&c, &d, false).unwrap();
        assert_eq!(list(&c, "", None, 50).unwrap().len(), 1);
        assert_eq!(list(&c, "sophie", None, 50).unwrap().len(), 1);
        assert_eq!(list(&c, "100%", None, 50).unwrap().len(), 0);
        let s = stats(&c).unwrap();
        assert_eq!((s.dictations, s.words, s.current_streak), (2, 4, 1));
        assert_eq!(s.by_category, vec![("email".to_string(), 4)]);
        assert!((s.wpm - 40.0).abs() < 0.01);
        assert_eq!(update_text(&c, &id, "Bonjour Sophie Martin,").unwrap(), vec!["Martin"]);
        clear(&c).unwrap();
        assert!(list(&c, "", None, 50).unwrap().is_empty());
        assert_eq!(stats(&c).unwrap().words, 4);
    }

    #[test]
    fn streak_counts_consecutive_days() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 30).unwrap();
        let days: Vec<(String, i64)> =
            ["2026-11-20", "2026-11-21", "2026-11-22", "2026-11-28", "2026-11-29"].iter().map(|d| (d.to_string(), 5)).collect();
        assert_eq!(streaks(&days, today), (2, 3));
        assert_eq!(streaks(&days[..3], today), (0, 3));
    }
}
