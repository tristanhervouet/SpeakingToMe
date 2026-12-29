//! Local SQLite database: dictionary and per-app rules (and, later, the
//! dictation history). Rows carry `updated_at` and `deleted` so they can be
//! merged by a future sync.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use voice_core::dictionary::{Dictionary, Entry};

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn new_id() -> String {
    let mut b = [0u8; 16];
    let _ = getrandom::fill(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn open(path: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         CREATE TABLE IF NOT EXISTS dictionary (
             id TEXT PRIMARY KEY,
             kind TEXT NOT NULL,          -- term | replace
             source TEXT NOT NULL,        -- the term, or what is replaced
             target TEXT NOT NULL DEFAULT '',
             created_at INTEGER NOT NULL,
             updated_at INTEGER NOT NULL,
             deleted INTEGER NOT NULL DEFAULT 0
         );
         CREATE TABLE IF NOT EXISTS app_rule (
             exe TEXT PRIMARY KEY,
             category TEXT NOT NULL DEFAULT 'auto',  -- auto, or a category chosen by the user
             detected TEXT NOT NULL DEFAULT 'other', -- last category found automatically
             is_browser INTEGER NOT NULL DEFAULT 0,
             last_used INTEGER NOT NULL,
             updated_at INTEGER NOT NULL
         );",
    )?;
    crate::history::migrate(&conn)?;
    Ok(conn)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DictEntry {
    pub id: String,
    /// term | replace | snippet
    pub kind: String,
    pub source: String,
    pub target: String,
}

pub fn dict_list(conn: &Connection) -> rusqlite::Result<Vec<DictEntry>> {
    let mut st = conn.prepare(
        "SELECT id, kind, source, target FROM dictionary WHERE deleted = 0 ORDER BY lower(source)",
    )?;
    let rows = st.query_map([], |r| {
        Ok(DictEntry { id: r.get(0)?, kind: r.get(1)?, source: r.get(2)?, target: r.get(3)? })
    })?;
    rows.collect()
}

/// Checks and normalises an entry; `None` if it is empty.
fn clean(kind: &str, source: &str, target: &str) -> Option<(&'static str, String, String)> {
    let source = source.trim().to_string();
    let target = target.trim().replace("\r\n", "\n");
    if source.is_empty() || source.chars().count() > 100 {
        return None;
    }
    // A shortcut's text can be a signature or an address, on several lines.
    if kind == "snippet" && !target.is_empty() {
        return (target.chars().count() <= 4000).then_some(("snippet", source, target));
    }
    if target.chars().count() > 300 {
        return None;
    }
    if kind == "replace" && !target.is_empty() {
        Some(("replace", source, target))
    } else {
        Some(("term", source, String::new()))
    }
}

/// Adds an entry, or updates the one with the same source.
pub fn dict_upsert(conn: &Connection, kind: &str, source: &str, target: &str) -> rusqlite::Result<bool> {
    let Some((kind, source, target)) = clean(kind, source, target) else {
        return Ok(false);
    };
    let now = now_ms();
    let existing: Option<String> = conn
        .query_row(
            "SELECT id FROM dictionary WHERE deleted = 0 AND lower(source) = lower(?1)",
            [&source],
            |r| r.get(0),
        )
        .optional()?;
    match existing {
        Some(id) => conn.execute(
            "UPDATE dictionary SET kind = ?2, source = ?3, target = ?4, updated_at = ?5 WHERE id = ?1",
            params![id, kind, source, target, now],
        )?,
        None => conn.execute(
            "INSERT INTO dictionary (id, kind, source, target, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            params![new_id(), kind, source, target, now],
        )?,
    };
    Ok(true)
}

pub fn dict_update(conn: &Connection, id: &str, kind: &str, source: &str, target: &str) -> rusqlite::Result<bool> {
    let Some((kind, source, target)) = clean(kind, source, target) else {
        return Ok(false);
    };
    conn.execute(
        "UPDATE dictionary SET kind = ?2, source = ?3, target = ?4, updated_at = ?5 WHERE id = ?1",
        params![id, kind, source, target, now_ms()],
    )?;
    Ok(true)
}

pub fn dict_delete(conn: &Connection, id: &str) -> rusqlite::Result<()> {
    conn.execute("UPDATE dictionary SET deleted = 1, updated_at = ?2 WHERE id = ?1", params![id, now_ms()])?;
    Ok(())
}

/// Lines of text: one term per line, `a -> b` for a replacement.
pub fn dict_import(conn: &Connection, text: &str) -> rusqlite::Result<usize> {
    let mut n = 0;
    for e in Dictionary::parse(text).entries {
        let added = match e {
            Entry::Term(t) => dict_upsert(conn, "term", &t, "")?,
            Entry::Replace { from, to } => dict_upsert(conn, "replace", &from, &to)?,
            Entry::Snippet { trigger, text } => dict_upsert(conn, "snippet", &trigger, &text)?,
        };
        n += added as usize;
    }
    Ok(n)
}

pub fn dictionary(conn: &Connection) -> Dictionary {
    let entries = dict_list(conn)
        .unwrap_or_default()
        .into_iter()
        .map(|e| match e.kind.as_str() {
            "replace" => Entry::Replace { from: e.source, to: e.target },
            "snippet" => Entry::Snippet { trigger: e.source, text: e.target },
            _ => Entry::Term(e.source),
        })
        .collect();
    Dictionary { entries }
}

#[derive(Debug, Clone, Serialize)]
pub struct AppRule {
    pub exe: String,
    /// auto, or the category chosen by the user
    pub category: String,
    pub detected: String,
    pub is_browser: bool,
    pub last_used: i64,
}

/// Remembers an app the user dictated into; returns the user's choice for it.
pub fn app_seen(conn: &Connection, exe: &str, detected: &str, is_browser: bool) -> rusqlite::Result<String> {
    let now = now_ms();
    conn.execute(
        "INSERT INTO app_rule (exe, detected, is_browser, last_used, updated_at) VALUES (?1, ?2, ?3, ?4, 0)
         ON CONFLICT(exe) DO UPDATE SET detected = ?2, is_browser = ?3, last_used = ?4",
        params![exe, detected, is_browser, now],
    )?;
    conn.query_row("SELECT category FROM app_rule WHERE exe = ?1", [exe], |r| r.get(0))
}

pub fn app_list(conn: &Connection) -> rusqlite::Result<Vec<AppRule>> {
    let mut st = conn.prepare(
        "SELECT exe, category, detected, is_browser, last_used FROM app_rule ORDER BY last_used DESC LIMIT 100",
    )?;
    let rows = st.query_map([], |r| {
        Ok(AppRule {
            exe: r.get(0)?,
            category: r.get(1)?,
            detected: r.get(2)?,
            is_browser: r.get(3)?,
            last_used: r.get(4)?,
        })
    })?;
    rows.collect()
}

pub fn app_set_category(conn: &Connection, exe: &str, category: &str) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE app_rule SET category = ?2, updated_at = ?3 WHERE exe = ?1",
        params![exe, category, now_ms()],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Connection {
        let dir = std::env::temp_dir().join(format!("stm-db-test-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        open(&dir.join("t.db")).unwrap()
    }

    #[test]
    fn dictionary_roundtrip() {
        let c = mem();
        assert_eq!(dict_import(&c, "WinPaste\nbtw -> by the way\n\n# comment\nwinpaste").unwrap(), 3);
        let list = dict_list(&c).unwrap();
        // "winpaste" updated the existing "WinPaste" instead of adding a duplicate.
        assert_eq!(list.len(), 2);
        let d = dictionary(&c);
        assert_eq!(d.apply("ok btw").0, "ok by the way");
        dict_delete(&c, &list[0].id).unwrap();
        assert_eq!(dict_list(&c).unwrap().len(), 1);
    }

    #[test]
    fn shortcuts_keep_their_lines() {
        let c = mem();
        assert!(dict_upsert(&c, "snippet", "ma signature", "Tristan\r\nSpeaking To Me\r\n").unwrap());
        let d = dictionary(&c);
        assert_eq!(d.snippet("Ma signature."), Some("Tristan\nSpeaking To Me"));
        // A long text is fine for a shortcut, not for a replacement.
        let long = "x".repeat(1000);
        assert!(dict_upsert(&c, "snippet", "mon adresse", &long).unwrap());
        assert!(!dict_upsert(&c, "replace", "adr", &long).unwrap());
    }

    #[test]
    fn app_rules() {
        let c = mem();
        assert_eq!(app_seen(&c, "slack", "messaging", false).unwrap(), "auto");
        app_set_category(&c, "slack", "email").unwrap();
        assert_eq!(app_seen(&c, "slack", "messaging", false).unwrap(), "email");
        assert_eq!(app_list(&c).unwrap()[0].detected, "messaging");
    }
}
