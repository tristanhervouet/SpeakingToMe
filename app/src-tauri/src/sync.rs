//! Sync between PCs through a folder kept in sync by a cloud client
//! (OneDrive, Google Drive, Dropbox).
//!
//! Each device is the only writer of its own file `devices/<id>.stm`: an
//! encrypted snapshot of its dictionary, app rules, history, statistics and
//! shared settings. It reads the files of the other devices and merges them.
//! No file is ever written by two machines, so the cloud client never makes
//! conflicting copies. When both sides changed the same row, the most recent
//! change wins. Statistics are kept per device and added up, never merged.
//! API keys are never synced.

use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use argon2::Argon2;
use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::db::now_ms;
use crate::settings::{Settings, SyncedSettings};
use crate::{AppState, secrets};

const FOLDER: &str = "SpeakingToMe-Sync";
const CHECK: &[u8] = b"speaking-to-me-sync-v1";
const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

#[derive(Default)]
pub struct Runtime {
    key: Option<[u8; 32]>,
    last_hash: u64,
    last_sync: i64,
    error: String,
    devices: usize,
    busy: bool,
}

#[derive(Serialize)]
pub struct Status {
    enabled: bool,
    dir: String,
    last_sync: i64,
    error: String,
    devices: usize,
    busy: bool,
}

#[derive(Serialize, Deserialize, Clone)]
struct SDict {
    id: String,
    kind: String,
    source: String,
    target: String,
    created_at: i64,
    updated_at: i64,
    deleted: bool,
}

#[derive(Serialize, Deserialize, Clone)]
struct SApp {
    exe: String,
    category: String,
    updated_at: i64,
}

#[derive(Serialize, Deserialize, Clone)]
struct SDictation {
    id: String,
    created_at: i64,
    app: Option<String>,
    category: String,
    language: Option<String>,
    raw_text: String,
    final_text: String,
    audio_ms: i64,
    words: i64,
    corrections: i64,
    total_ms: i64,
    updated_at: i64,
    deleted: bool,
    #[serde(flatten)]
    usage: crate::history::Usage,
}

#[derive(Serialize, Deserialize, Clone)]
struct SStat {
    day: String,
    category: String,
    dictations: i64,
    words: i64,
    audio_ms: i64,
    corrections: i64,
    #[serde(flatten)]
    usage: crate::history::Usage,
}

#[derive(Serialize, Deserialize)]
struct Snapshot {
    v: u32,
    device: String,
    #[serde(default)]
    dictionary: Vec<SDict>,
    #[serde(default)]
    apps: Vec<SApp>,
    #[serde(default)]
    dictations: Vec<SDictation>,
    #[serde(default)]
    stats: Vec<SStat>,
    #[serde(default)]
    settings: Option<SyncedSettings>,
}

#[derive(Serialize, Deserialize)]
struct Meta {
    v: u32,
    salt: String,
    check: String,
}

impl Runtime {
    pub fn with_key(key: Option<[u8; 32]>) -> Self {
        Self { key, ..Default::default() }
    }
}

// ---------- Encryption ----------

fn derive_key(pass: &str, salt: &[u8]) -> Result<[u8; 32], String> {
    let mut key = [0u8; 32];
    Argon2::default().hash_password_into(pass.as_bytes(), salt, &mut key).map_err(|e| e.to_string())?;
    Ok(key)
}

fn encrypt(key: &[u8; 32], data: &[u8]) -> Result<Vec<u8>, String> {
    let mut nonce = [0u8; 24];
    getrandom::fill(&mut nonce).map_err(|e| e.to_string())?;
    let ct = XChaCha20Poly1305::new(&(*key).into())
        .encrypt(&XNonce::from(nonce), data)
        .map_err(|_| "E:encrypt".to_string())?;
    let mut out = nonce.to_vec();
    out.extend(ct);
    Ok(out)
}

fn decrypt(key: &[u8; 32], data: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() < 24 + 16 {
        return Err("E:decrypt".into());
    }
    let (nonce, ct) = data.split_at(24);
    let nonce: [u8; 24] = nonce.try_into().map_err(|_| "E:decrypt".to_string())?;
    XChaCha20Poly1305::new(&(*key).into())
        .decrypt(&XNonce::from(nonce), ct)
        .map_err(|_| "E:decrypt".to_string())
}

// ---------- Key storage (protected by Windows, tied to the user) ----------

fn save_key(app_dir: &Path, key: &[u8; 32]) -> Result<(), String> {
    let blob = secrets::dpapi(key, true).ok_or("E:dpapi")?;
    fs::write(app_dir.join("sync.key"), blob).map_err(|e| e.to_string())
}

pub fn load_key(app_dir: &Path) -> Option<[u8; 32]> {
    let blob = fs::read(app_dir.join("sync.key")).ok()?;
    secrets::dpapi(&blob, false)?.try_into().ok()
}

// ---------- Files ----------

/// The real sync folder: `SpeakingToMe-Sync` inside the chosen folder, unless
/// the chosen folder already is one (picked directly on a second PC).
fn root_of(dir: &str) -> PathBuf {
    let p: PathBuf = PathBuf::from(dir.trim()).components().collect();
    let is_named = p.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case(FOLDER)).unwrap_or(false);
    if is_named || (p.join("meta.json").is_file() && p.join("devices").is_dir()) { p } else { p.join(FOLDER) }
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// Creates the sync folder, or joins an existing one after checking the
/// passphrase. Returns the key.
fn setup(dir: &str, passphrase: &str) -> Result<[u8; 32], String> {
    if passphrase.chars().count() < 8 {
        return Err("E:pass_short".into());
    }
    let root = root_of(dir);
    fs::create_dir_all(root.join("devices")).map_err(|e| e.to_string())?;
    let meta_path = root.join("meta.json");
    if meta_path.exists() {
        let meta: Meta = serde_json::from_slice(&fs::read(&meta_path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        let salt = B64.decode(&meta.salt).map_err(|e| e.to_string())?;
        let key = derive_key(passphrase, &salt)?;
        let check = B64.decode(&meta.check).map_err(|e| e.to_string())?;
        match decrypt(&key, &check) {
            Ok(v) if v == CHECK => Ok(key),
            _ => Err("E:pass_wrong".into()),
        }
    } else {
        let mut salt = [0u8; 16];
        getrandom::fill(&mut salt).map_err(|e| e.to_string())?;
        let key = derive_key(passphrase, &salt)?;
        let meta = Meta { v: 1, salt: B64.encode(salt), check: B64.encode(encrypt(&key, CHECK)?) };
        atomic_write(&meta_path, &serde_json::to_vec_pretty(&meta).map_err(|e| e.to_string())?)?;
        Ok(key)
    }
}

// ---------- Local snapshot ----------

fn build_snapshot(state: &AppState, device: &str) -> Result<Snapshot, String> {
    let settings = state.settings.lock().unwrap().synced();
    let conn = state.db.lock().unwrap();
    let e = |e: rusqlite::Error| e.to_string();
    let mut st = conn
        .prepare("SELECT id, kind, source, target, created_at, updated_at, deleted FROM dictionary ORDER BY id")
        .map_err(e)?;
    let dictionary = st
        .query_map([], |r| {
            Ok(SDict {
                id: r.get(0)?,
                kind: r.get(1)?,
                source: r.get(2)?,
                target: r.get(3)?,
                created_at: r.get(4)?,
                updated_at: r.get(5)?,
                deleted: r.get(6)?,
            })
        })
        .map_err(e)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(e)?;
    // Only the categories the user chose (updated_at > 0); detected ones are found again on each PC.
    let mut st = conn.prepare("SELECT exe, category, updated_at FROM app_rule WHERE updated_at > 0 ORDER BY exe").map_err(e)?;
    let apps = st
        .query_map([], |r| Ok(SApp { exe: r.get(0)?, category: r.get(1)?, updated_at: r.get(2)? }))
        .map_err(e)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(e)?;
    let mut st = conn
        .prepare(&format!(
            "SELECT id, created_at, app, category, language, raw_text, final_text, audio_ms, words, corrections,
                    total_ms, updated_at, deleted, {} FROM dictation ORDER BY created_at",
            crate::history::usage_cols()
        ))
        .map_err(e)?;
    let dictations = st
        .query_map([], |r| {
            Ok(SDictation {
                id: r.get(0)?,
                created_at: r.get(1)?,
                app: r.get(2)?,
                category: r.get(3)?,
                language: r.get(4)?,
                raw_text: r.get(5)?,
                final_text: r.get(6)?,
                audio_ms: r.get(7)?,
                words: r.get(8)?,
                corrections: r.get(9)?,
                total_ms: r.get(10)?,
                updated_at: r.get(11)?,
                deleted: r.get(12)?,
                usage: crate::history::Usage::from_row(r, 13)?,
            })
        })
        .map_err(e)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(e)?;
    let mut st = conn
        .prepare(&format!(
            "SELECT day, category, dictations, words, audio_ms, corrections, {} FROM daily_stats ORDER BY day, category",
            crate::history::usage_cols()
        ))
        .map_err(e)?;
    let stats = st
        .query_map([], |r| {
            Ok(SStat {
                day: r.get(0)?,
                category: r.get(1)?,
                dictations: r.get(2)?,
                words: r.get(3)?,
                audio_ms: r.get(4)?,
                corrections: r.get(5)?,
                usage: crate::history::Usage::from_row(r, 6)?,
            })
        })
        .map_err(e)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(e)?;
    Ok(Snapshot { v: 1, device: device.to_string(), dictionary, apps, dictations, stats, settings: Some(settings) })
}

fn hash_of(bytes: &[u8]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
}

// ---------- Merge ----------

/// Result of a sync pass.
pub struct Outcome {
    devices: usize,
    /// Data from another PC was merged.
    changed: bool,
    /// Newer shared settings from another PC, to apply.
    settings: Option<SyncedSettings>,
}

fn merge(state: &AppState, remotes: &[Snapshot]) -> Result<bool, String> {
    let (keep_history, days) = state.settings.lock().unwrap().history_days();
    let cutoff = if days > 0 { now_ms() - days as i64 * 86_400_000 } else { i64::MIN };
    let mut changed = false;
    let mut conn = state.db.lock().unwrap();
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    let e = |e: rusqlite::Error| e.to_string();
    for r in remotes {
        for d in &r.dictionary {
            let local: Option<i64> = tx
                .query_row("SELECT updated_at FROM dictionary WHERE id = ?1", [&d.id], |x| x.get(0))
                .optional()
                .map_err(e)?;
            match local {
                Some(t) if d.updated_at > t => {
                    tx.execute(
                        "UPDATE dictionary SET kind = ?2, source = ?3, target = ?4, updated_at = ?5, deleted = ?6 WHERE id = ?1",
                        params![d.id, d.kind, d.source, d.target, d.updated_at, d.deleted],
                    )
                    .map_err(e)?;
                    changed = true;
                }
                Some(_) => {}
                None => {
                    // The same word added on both PCs: keep the most recent entry only.
                    let twin: Option<(String, i64)> = tx
                        .query_row(
                            "SELECT id, updated_at FROM dictionary WHERE deleted = 0 AND lower(source) = lower(?1)",
                            [&d.source],
                            |x| Ok((x.get(0)?, x.get(1)?)),
                        )
                        .optional()
                        .map_err(e)?;
                    let remote_wins = !d.deleted
                        && twin.as_ref().is_none_or(|(id, t)| (d.updated_at, &d.id) > (*t, id));
                    if let (Some((id, _)), true) = (&twin, remote_wins) {
                        tx.execute(
                            "UPDATE dictionary SET deleted = 1, updated_at = ?2 WHERE id = ?1",
                            params![id, d.updated_at.max(now_ms())],
                        )
                        .map_err(e)?;
                    }
                    let deleted = d.deleted || !remote_wins;
                    tx.execute(
                        "INSERT INTO dictionary (id, kind, source, target, created_at, updated_at, deleted)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                        params![d.id, d.kind, d.source, d.target, d.created_at, d.updated_at, deleted],
                    )
                    .map_err(e)?;
                    changed = true;
                }
            }
        }
        for a in &r.apps {
            let n = tx
                .execute(
                    "INSERT INTO app_rule (exe, category, last_used, updated_at) VALUES (?1, ?2, 0, ?3)
                     ON CONFLICT(exe) DO UPDATE SET category = ?2, updated_at = ?3 WHERE ?3 > app_rule.updated_at",
                    params![a.exe, a.category, a.updated_at],
                )
                .map_err(e)?;
            changed |= n > 0;
        }
        for d in &r.dictations {
            let local: Option<i64> = tx
                .query_row("SELECT updated_at FROM dictation WHERE id = ?1", [&d.id], |x| x.get(0))
                .optional()
                .map_err(e)?;
            match local {
                Some(t) if d.updated_at > t => {
                    tx.execute(
                        "UPDATE dictation SET final_text = ?2, raw_text = ?3, words = ?4, updated_at = ?5, deleted = ?6 WHERE id = ?1",
                        params![d.id, d.final_text, d.raw_text, d.words, d.updated_at, d.deleted],
                    )
                    .map_err(e)?;
                    changed = true;
                }
                Some(_) => {}
                // History off here, or older than what this PC keeps: not imported.
                None if !keep_history || d.created_at < cutoff || d.deleted => {}
                None => {
                    let u = &d.usage;
                    tx.execute(
                        &format!(
                            "INSERT INTO dictation (id, created_at, app, category, language, raw_text, final_text, audio_ms,
                                 words, corrections, total_ms, updated_at, deleted, {})
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 0, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21)",
                            crate::history::usage_cols()
                        ),
                        params![
                            d.id,
                            d.created_at,
                            d.app,
                            d.category,
                            d.language,
                            d.raw_text,
                            d.final_text,
                            d.audio_ms,
                            d.words,
                            d.corrections,
                            d.total_ms,
                            d.updated_at,
                            u.priced,
                            u.mistral_audio_ms,
                            u.mistral_in,
                            u.mistral_out,
                            u.gemini_in,
                            u.gemini_out,
                            u.mistral_small_in,
                            u.mistral_small_out,
                            u.azure_audio_ms
                        ],
                    )
                    .map_err(e)?;
                    changed = true;
                }
            }
        }
        // Statistics: the other PC's own counts replace what we had for it.
        let before: i64 = tx
            .query_row("SELECT COALESCE(SUM(words + dictations), 0) FROM remote_stats WHERE device = ?1", [&r.device], |x| {
                x.get(0)
            })
            .map_err(e)?;
        tx.execute("DELETE FROM remote_stats WHERE device = ?1", [&r.device]).map_err(e)?;
        let mut after = 0;
        for s in &r.stats {
            let u = &s.usage;
            tx.execute(
                &format!(
                    "INSERT INTO remote_stats (device, day, category, dictations, words, audio_ms, corrections, {})
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
                    crate::history::usage_cols()
                ),
                params![
                    r.device,
                    s.day,
                    s.category,
                    s.dictations,
                    s.words,
                    s.audio_ms,
                    s.corrections,
                    u.priced,
                    u.mistral_audio_ms,
                    u.mistral_in,
                    u.mistral_out,
                    u.gemini_in,
                    u.gemini_out,
                    u.mistral_small_in,
                    u.mistral_small_out,
                    u.azure_audio_ms
                ],
            )
            .map_err(e)?;
            after += s.words + s.dictations + u.mistral_in + u.gemini_in + u.mistral_small_in;
        }
        changed |= before != after;
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(changed)
}

/// One full pass: write our snapshot, read the others, merge.
fn sync_cycle(state: &AppState, key: &[u8; 32]) -> Result<Outcome, String> {
    let (dir, device) = {
        let s = state.settings.lock().unwrap();
        (s.sync_dir.clone(), s.device_id.clone())
    };
    let root = root_of(&dir);
    if !root.join("meta.json").exists() {
        return Err("E:no_sync_folder".into());
    }
    fs::create_dir_all(root.join("devices")).map_err(|e| e.to_string())?;

    // 1. Send our snapshot (only when it changed).
    let bytes = serde_json::to_vec(&build_snapshot(state, &device)?).map_err(|e| e.to_string())?;
    let hash = hash_of(&bytes);
    let own = root.join("devices").join(format!("{device}.stm"));
    if hash != state.sync.lock().unwrap().last_hash || !own.exists() {
        atomic_write(&own, &encrypt(key, &bytes)?)?;
        state.sync.lock().unwrap().last_hash = hash;
    }

    // 2. Read the other devices.
    let mut remotes = Vec::new();
    let mut first_error = None;
    for entry in fs::read_dir(root.join("devices")).map_err(|e| e.to_string())?.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("stm") || path == own {
            continue;
        }
        let res = fs::read(&path)
            .map_err(|e| e.to_string())
            .and_then(|b| decrypt(key, &b))
            .and_then(|b| serde_json::from_slice::<Snapshot>(&b).map_err(|e| e.to_string()));
        match res {
            Ok(s) => remotes.push(s),
            Err(e) => first_error = first_error.or(Some(e)),
        }
    }
    if remotes.is_empty() {
        if let Some(e) = first_error {
            return Err(e);
        }
    }

    // 3. Merge rows, then pick the most recent shared settings.
    let changed = merge(state, &remotes)?;
    let local_time = state.settings.lock().unwrap().settings_updated_at;
    let settings = remotes
        .iter()
        .filter_map(|r| r.settings.clone())
        .filter(|s| s.updated_at > local_time)
        .max_by_key(|s| s.updated_at);
    Ok(Outcome { devices: remotes.len(), changed, settings })
}

fn run_guarded(app: &AppHandle, state: &Arc<AppState>) -> Result<(), String> {
    let key = {
        let mut rt = state.sync.lock().unwrap();
        if rt.busy {
            return Ok(());
        }
        rt.busy = true;
        rt.key
    };
    let result = match key {
        Some(k) => sync_cycle(state, &k),
        None => Err("E:sync_key".into()),
    };
    let out = {
        let mut rt = state.sync.lock().unwrap();
        rt.busy = false;
        match result {
            Ok(o) => {
                rt.devices = o.devices;
                rt.error.clear();
                rt.last_sync = now_ms();
                drop(rt);
                if let Some(remote) = o.settings {
                    let mut s: Settings = state.settings.lock().unwrap().clone();
                    s.apply_synced(&remote);
                    let _ = crate::apply_settings(app, s);
                }
                if o.changed {
                    state.reload_dictionary();
                    let _ = app.emit("data-changed", ());
                }
                Ok(())
            }
            Err(e) => {
                rt.error = e.clone();
                Err(e)
            }
        }
    };
    let _ = app.emit("sync-status", ());
    out
}

/// Set by the folder watcher when another device's file arrives.
static REMOTE_EVENT: AtomicBool = AtomicBool::new(false);

fn watch(root: &Path, device: &str) -> Option<RecommendedWatcher> {
    let own = format!("{device}.stm");
    let mut w = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        let Ok(ev) = res else { return };
        if matches!(ev.kind, EventKind::Access(_)) {
            return;
        }
        let foreign = ev.paths.iter().any(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            name != own && !name.ends_with(".tmp")
        });
        if foreign {
            REMOTE_EVENT.store(true, Ordering::Relaxed);
        }
    })
    .ok()?;
    w.watch(root, RecursiveMode::Recursive).ok()?;
    Some(w)
}

fn local_changes(state: &AppState) -> (u64, i64) {
    (state.db.lock().unwrap().total_changes(), state.settings.lock().unwrap().settings_updated_at)
}

/// Sends local changes after about 2 s, picks up the other PC's files about
/// 1 s after they arrive, and syncs at least every 30 s.
pub fn start_loop(app: AppHandle, state: Arc<AppState>) {
    std::thread::spawn(move || {
        let mut watcher: Option<(PathBuf, RecommendedWatcher)> = None;
        let mut seen = local_changes(&state);
        let mut due: Option<Instant> = None;
        let mut last_run = Instant::now() - Duration::from_secs(25);
        loop {
            std::thread::sleep(Duration::from_millis(500));
            let (enabled, dir, device) = {
                let s = state.settings.lock().unwrap();
                (s.sync_enabled, s.sync_dir.clone(), s.device_id.clone())
            };
            if !enabled {
                watcher = None;
                due = None;
                REMOTE_EVENT.store(false, Ordering::Relaxed);
                seen = local_changes(&state);
                continue;
            }
            let root = root_of(&dir);
            if watcher.as_ref().is_none_or(|(p, _)| p != &root) && root.join("meta.json").exists() {
                watcher = watch(&root, &device).map(|w| (root.clone(), w));
            }
            let now = Instant::now();
            let changes = local_changes(&state);
            if changes != seen {
                seen = changes;
                due = due.or(Some(now + Duration::from_secs(2)));
            }
            if REMOTE_EVENT.swap(false, Ordering::Relaxed) {
                let soon = now + Duration::from_secs(1);
                due = Some(due.map_or(soon, |d| d.min(soon)));
            }
            if due.is_some_and(|d| now >= d) || last_run.elapsed() >= Duration::from_secs(30) {
                due = None;
                last_run = Instant::now();
                let _ = run_guarded(&app, &state);
                seen = local_changes(&state);
            }
        }
    });
}

// ---------- Commands ----------

#[tauri::command]
pub fn sync_status(state: tauri::State<Arc<AppState>>) -> Status {
    let s = state.settings.lock().unwrap();
    let rt = state.sync.lock().unwrap();
    Status {
        enabled: s.sync_enabled,
        dir: if s.sync_dir.is_empty() { String::new() } else { root_of(&s.sync_dir).to_string_lossy().into_owned() },
        last_sync: rt.last_sync,
        error: rt.error.clone(),
        devices: rt.devices,
        busy: rt.busy,
    }
}

#[tauri::command]
pub async fn sync_enable(app: AppHandle, dir: String, passphrase: String) -> Result<(), String> {
    let st = app.state::<Arc<AppState>>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        if !Path::new(dir.trim()).is_dir() {
            return Err("E:dir_missing".into());
        }
        let key = setup(&dir, &passphrase)?;
        save_key(&st.dir, &key)?;
        st.sync.lock().unwrap().key = Some(key);
        {
            let mut s = st.settings.lock().unwrap();
            s.sync_enabled = true;
            s.sync_dir = dir.trim().to_string();
            s.save(&st.dir.join("settings.json")).map_err(|e| e.to_string())?;
        }
        run_guarded(&app, &st)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn sync_disable(app: AppHandle, state: tauri::State<Arc<AppState>>) -> Result<(), String> {
    {
        let mut s = state.settings.lock().unwrap();
        s.sync_enabled = false;
        s.save(&state.dir.join("settings.json")).map_err(|e| e.to_string())?;
    }
    state.sync.lock().unwrap().key = None;
    let _ = fs::remove_file(state.dir.join("sync.key"));
    let _ = app.emit("sync-status", ());
    Ok(())
}

#[tauri::command]
pub async fn sync_now(app: AppHandle) -> Result<(), String> {
    let st = app.state::<Arc<AppState>>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || run_guarded(&app, &st)).await.map_err(|e| e.to_string())?
}

#[derive(Serialize)]
pub struct DirSuggestion {
    label: String,
    path: String,
}

/// Cloud folders found on this PC.
#[tauri::command]
pub fn suggest_sync_dirs() -> Vec<DirSuggestion> {
    let mut out: Vec<DirSuggestion> = vec![];
    for var in ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"] {
        if let Ok(p) = std::env::var(var) {
            if Path::new(&p).is_dir() && !out.iter().any(|d| d.path == p) {
                out.push(DirSuggestion { label: "OneDrive".into(), path: p });
            }
        }
    }
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    let mut candidates = vec![
        PathBuf::from(&home).join("Google Drive"),
        PathBuf::from(&home).join("Google Drive").join("My Drive"),
        PathBuf::from(&home).join("Mon Drive"),
        PathBuf::from(&home).join("Dropbox"),
    ];
    for letter in ['G', 'H', 'I'] {
        candidates.push(PathBuf::from(format!("{letter}:\\My Drive")));
        candidates.push(PathBuf::from(format!("{letter}:\\Mon Drive")));
    }
    for c in candidates {
        if c.is_dir() {
            let label = if c.to_string_lossy().contains("Dropbox") { "Dropbox" } else { "Google Drive" };
            out.push(DirSuggestion { label: label.into(), path: c.to_string_lossy().into_owned() });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::{self, NewDictation};
    use std::sync::Mutex;

    fn device(shared: &Path) -> (Arc<AppState>, [u8; 32]) {
        let dir = std::env::temp_dir().join(format!("stm-sync-dev-{}", crate::db::new_id()));
        fs::create_dir_all(&dir).unwrap();
        let conn = crate::db::open(&dir.join("t.db")).unwrap();
        let mut s = Settings::default().sanitize();
        s.sync_enabled = true;
        s.sync_dir = shared.to_string_lossy().into_owned();
        let key = setup(&s.sync_dir, "phrase-secrete-test").unwrap();
        let st = Arc::new(AppState {
            dir,
            db: Mutex::new(conn),
            dictionary: Mutex::new(Default::default()),
            settings: Mutex::new(s),
            keys: Mutex::new(Default::default()),
            engine: crate::dictation::Engine::new(),
            sync: Mutex::new(Runtime::default()),
        });
        (st, key)
    }

    fn dictate(st: &AppState, text: &str) -> String {
        let d = NewDictation {
            app: Some("slack"),
            category: "messaging",
            language: Some("fr"),
            raw: text,
            text,
            audio_ms: 2000,
            total_ms: 900,
            usage: history::Usage::of("gemini", voice_core::providers::Usage { audio_ms: 0, input_tokens: 300, output_tokens: 10 }),
        };
        history::record(&st.db.lock().unwrap(), &d, true).unwrap().unwrap()
    }

    #[test]
    fn two_devices_converge() {
        let shared = std::env::temp_dir().join(format!("stm-sync-shared-{}", crate::db::new_id()));
        fs::create_dir_all(&shared).unwrap();
        let (a, ka) = device(&shared);
        let (b, kb) = device(&shared);
        // A wrong passphrase is refused.
        assert_eq!(setup(&shared.to_string_lossy(), "mauvaise-phrase").unwrap_err(), "E:pass_wrong");

        crate::db::dict_import(&a.db.lock().unwrap(), "WinPaste\nbtw -> by the way").unwrap();
        let id = dictate(&a, "Bonjour depuis A");
        sync_cycle(&a, &ka).unwrap();
        let o = sync_cycle(&b, &kb).unwrap();
        assert_eq!(o.devices, 1);
        assert!(o.changed);
        assert_eq!(crate::db::dict_list(&b.db.lock().unwrap()).unwrap().len(), 2);
        assert_eq!(history::list(&b.db.lock().unwrap(), "", None, 10).unwrap()[0].text, "Bonjour depuis A");
        // Statistics add up without counting A's dictation twice.
        dictate(&b, "Salut depuis B");
        sync_cycle(&b, &kb).unwrap();
        sync_cycle(&a, &ka).unwrap();
        assert_eq!(history::stats(&a.db.lock().unwrap()).unwrap().dictations, 2);
        assert_eq!(history::stats(&b.db.lock().unwrap()).unwrap().dictations, 2);
        assert_eq!(history::stats(&a.db.lock().unwrap()).unwrap().usage_total.gemini_in, 600);

        // B edits the text, A gets it; A erases the history, B follows.
        std::thread::sleep(Duration::from_millis(5));
        history::update_text(&b.db.lock().unwrap(), &id, "Bonjour depuis A, corrigé").unwrap();
        sync_cycle(&b, &kb).unwrap();
        sync_cycle(&a, &ka).unwrap();
        assert_eq!(history::get_text(&a.db.lock().unwrap(), &id).unwrap().unwrap(), "Bonjour depuis A, corrigé");
        std::thread::sleep(Duration::from_millis(5));
        history::clear(&a.db.lock().unwrap()).unwrap();
        sync_cycle(&a, &ka).unwrap();
        sync_cycle(&b, &kb).unwrap();
        assert!(history::list(&b.db.lock().unwrap(), "", None, 10).unwrap().is_empty());
        assert_eq!(history::stats(&b.db.lock().unwrap()).unwrap().dictations, 2);

        // The same word added on both PCs ends up once.
        crate::db::dict_upsert(&b.db.lock().unwrap(), "term", "Elementor", "").unwrap();
        std::thread::sleep(Duration::from_millis(5));
        crate::db::dict_upsert(&a.db.lock().unwrap(), "term", "elementor", "").unwrap();
        for _ in 0..2 {
            sync_cycle(&a, &ka).unwrap();
            sync_cycle(&b, &kb).unwrap();
        }
        let words = |st: &AppState| {
            crate::db::dict_list(&st.db.lock().unwrap()).unwrap().into_iter().filter(|d| d.source.eq_ignore_ascii_case("elementor")).count()
        };
        assert_eq!((words(&a), words(&b)), (1, 1));

        // Shared settings: the most recent change wins.
        {
            let mut s = a.settings.lock().unwrap();
            s.hold_ms = 500;
            s.settings_updated_at = now_ms() + 1000;
        }
        sync_cycle(&a, &ka).unwrap();
        let o = sync_cycle(&b, &kb).unwrap();
        assert_eq!(o.settings.map(|s| s.hold_ms), Some(500));
    }
}
