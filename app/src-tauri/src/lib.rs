mod audio;
mod bubble;
mod context;
mod db;
mod caret;
mod dictation;
mod flash;
mod history;
mod hotkey;
mod i18n;
mod insert;
mod log;
mod media;
mod menu;
mod offline;
mod pill;
mod secrets;
mod settings;
mod sync;
mod tray;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use settings::Settings;
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_autostart::ManagerExt as _;

pub struct AppState {
    pub dir: PathBuf,
    pub db: Mutex<rusqlite::Connection>,
    /// Loaded from the database, refreshed after each change.
    pub dictionary: Mutex<voice_core::dictionary::Dictionary>,
    pub settings: Mutex<Settings>,
    pub keys: Mutex<secrets::Keys>,
    pub engine: dictation::Engine,
    /// Offline recognition with the downloaded languages (in `dir/models`).
    pub local: Arc<voice_core::offline::LocalTranscriber>,
    pub sync: Mutex<sync::Runtime>,
}

impl AppState {
    fn settings_path(&self) -> PathBuf {
        self.dir.join("settings.json")
    }

    pub(crate) fn reload_dictionary(&self) {
        let d = db::dictionary(&self.db.lock().unwrap());
        *self.dictionary.lock().unwrap() = d;
    }
}

fn db_err(e: rusqlite::Error) -> String {
    format!("E:db:{e}")
}

#[tauri::command]
fn dict_list(state: St) -> Result<Vec<db::DictEntry>, String> {
    db::dict_list(&state.db.lock().unwrap()).map_err(db_err)
}

#[tauri::command]
fn dict_add(state: St, kind: String, source: String, target: String) -> Result<bool, String> {
    let added = db::dict_upsert(&state.db.lock().unwrap(), &kind, &source, &target).map_err(db_err)?;
    state.reload_dictionary();
    Ok(added)
}

#[tauri::command]
fn dict_import(state: St, text: String) -> Result<usize, String> {
    let n = db::dict_import(&state.db.lock().unwrap(), &text).map_err(db_err)?;
    state.reload_dictionary();
    Ok(n)
}

#[tauri::command]
fn dict_update(state: St, id: String, kind: String, source: String, target: String) -> Result<bool, String> {
    let ok = db::dict_update(&state.db.lock().unwrap(), &id, &kind, &source, &target).map_err(db_err)?;
    state.reload_dictionary();
    Ok(ok)
}

#[tauri::command]
fn dict_delete(state: St, id: String) -> Result<(), String> {
    db::dict_delete(&state.db.lock().unwrap(), &id).map_err(db_err)?;
    state.reload_dictionary();
    Ok(())
}

/// The interface found a new version (or none): orange dot on the tray icon.
#[tauri::command]
fn set_update_available(app: AppHandle, version: Option<String>) {
    tray::set_update(&app, version);
}

#[tauri::command]
fn history_list(state: St, query: String, before: Option<i64>) -> Result<Vec<history::Item>, String> {
    history::list(&state.db.lock().unwrap(), &query, before, 100).map_err(db_err)
}

/// Saves an edited text; returns the new words, to offer adding them to the dictionary.
#[tauri::command]
fn history_update(state: St, id: String, text: String) -> Result<Vec<String>, String> {
    let added = history::update_text(&state.db.lock().unwrap(), &id, text.trim()).map_err(db_err)?;
    let dict = state.dictionary.lock().unwrap();
    let known = dict.vocabulary();
    Ok(added.into_iter().filter(|w| !known.iter().any(|k| k.eq_ignore_ascii_case(w))).collect())
}

#[tauri::command]
fn history_delete(state: St, id: String) -> Result<(), String> {
    history::delete(&state.db.lock().unwrap(), &id).map_err(db_err)
}

#[tauri::command]
fn history_clear(state: St) -> Result<(), String> {
    history::clear(&state.db.lock().unwrap()).map_err(db_err)
}

/// Types a past dictation again in the app the user was last in.
#[tauri::command]
async fn history_paste(app: AppHandle, state: St<'_>, id: String) -> Result<(), String> {
    let text = history::get_text(&state.db.lock().unwrap(), &id).map_err(db_err)?.ok_or("E:not_found")?;
    let mut ours: Vec<isize> = bubble::raw_hwnd(&app).into_iter().collect();
    if let Some(w) = app.get_webview_window("main") {
        if let Ok(h) = w.hwnd() {
            ours.push(h.0 as isize);
        }
    }
    tauri::async_runtime::spawn_blocking(move || insert::paste(&text, &ours))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn stats(state: St) -> Result<history::Stats, String> {
    history::stats(&state.db.lock().unwrap()).map_err(db_err)
}

#[tauri::command]
fn apps_list(state: St) -> Result<Vec<db::AppRule>, String> {
    db::app_list(&state.db.lock().unwrap()).map_err(db_err)
}

#[tauri::command]
fn app_set_category(state: St, exe: String, category: String) -> Result<(), String> {
    if category != "auto" && !context::CATEGORIES.contains(&category.as_str()) {
        return Err("E:category".into());
    }
    db::app_set_category(&state.db.lock().unwrap(), &exe, &category).map_err(db_err)
}

type St<'a> = State<'a, Arc<AppState>>;

#[tauri::command]
fn get_settings(state: St) -> Settings {
    state.settings.lock().unwrap().clone()
}

#[tauri::command]
fn set_settings(app: AppHandle, settings: Settings) -> Result<Settings, String> {
    apply_settings(&app, settings)
}

/// Saves new settings and applies what changed; every window is told.
pub(crate) fn apply_settings(app: &AppHandle, settings: Settings) -> Result<Settings, String> {
    let state = app.state::<Arc<AppState>>();
    let mut new = settings.sanitize();
    let old = state.settings.lock().unwrap().clone();
    // Saved by the floating button and the sync, never by the interface.
    new.button_position = old.button_position;
    new.device_id = old.device_id.clone();
    new.sync_enabled = old.sync_enabled;
    new.sync_dir = old.sync_dir.clone();
    // Shared settings changed here: they become the most recent for the other PCs.
    if new.synced_differs(&old) && new.settings_updated_at <= old.settings_updated_at {
        new.settings_updated_at = db::now_ms();
    }
    if new.autostart != old.autostart {
        let al = app.autolaunch();
        let r = if new.autostart { al.enable() } else { al.disable() };
        r.map_err(|_| "E:autostart".to_string())?;
    }
    media::set_enabled(new.quiet_playback, new.dictation_sounds);
    flash::set_enabled(new.insert_effect);
    if new.correct_shortcut != old.correct_shortcut {
        hotkey::set_correct_shortcut(new.correct_shortcut.as_ref());
    }
    if new.shortcut() != old.shortcut() {
        hotkey::set_shortcut(&new.shortcut());
    }
    new.save(&state.settings_path()).map_err(|e| e.to_string())?;
    *state.settings.lock().unwrap() = new.clone();

    if new.history != old.history {
        let (keep, days) = new.history_days();
        let conn = state.db.lock().unwrap();
        let _ = if keep { history::purge(&conn, days).map(|_| ()) } else { history::clear(&conn) };
    }
    if new.floating_button != old.floating_button || new.button_size != old.button_size {
        bubble::apply(app);
    }
    if new.language != old.language
        || new.floating_button != old.floating_button
        || new.dictation_language != old.dictation_language
        || new.favorite_languages != old.favorite_languages
    {
        tray::refresh(app);
    }
    let _ = app.emit("settings-changed", &new);
    Ok(new)
}

/// Waits for the user to press the new dictation shortcut (Escape cancels).
#[tauri::command]
async fn capture_shortcut() -> Option<hotkey::Shortcut> {
    tauri::async_runtime::spawn_blocking(|| hotkey::capture(std::time::Duration::from_secs(15)))
        .await
        .ok()
        .flatten()
}

/// Puts the floating button back at the bottom centre of the screen.
#[tauri::command]
fn reset_button_position(app: AppHandle) {
    {
        let state = app.state::<Arc<AppState>>();
        let mut s = state.settings.lock().unwrap();
        s.button_position = None;
        let _ = s.save(&state.settings_path());
    }
    bubble::apply(&app);
}

#[derive(Serialize)]
struct KeyStatus {
    mistral: bool,
    gemini: bool,
    /// Regions with an Azure Speech key.
    azure: Vec<String>,
}

#[tauri::command]
fn key_status(state: St) -> KeyStatus {
    let k = state.keys.lock().unwrap();
    KeyStatus {
        mistral: !k.mistral.is_empty(),
        gemini: !k.gemini.is_empty(),
        azure: k.azure.iter().map(|a| a.region.clone()).collect(),
    }
}

/// Checks the key with the provider, then stores it encrypted.
#[tauri::command]
async fn set_api_key(state: St<'_>, provider: String, key: String) -> Result<(), String> {
    let key = secrets::clean_key(&key);
    if key.is_empty() {
        return Err("E:empty".into());
    }
    let keys = if provider == "azure" {
        let region = secrets::azure_region(&key).await?;
        let mut keys = state.keys.lock().unwrap().clone();
        keys.set_azure(region, key);
        keys
    } else {
        secrets::verify(&provider, &key).await?;
        let mut keys = state.keys.lock().unwrap().clone();
        keys.set(&provider, key)?;
        keys
    };
    secrets::save(&state.dir, &keys)?;
    *state.keys.lock().unwrap() = keys;
    state.engine.reset_pipelines();
    Ok(())
}

#[tauri::command]
/// `provider` is "mistral", "gemini" or "azure:<region>".
fn remove_api_key(state: St, provider: String) -> Result<(), String> {
    let mut keys = state.keys.lock().unwrap().clone();
    match provider.strip_prefix("azure:") {
        Some(region) => keys.azure.retain(|k| k.region != region),
        None => keys.set(&provider, String::new())?,
    }
    secrets::save(&state.dir, &keys)?;
    *state.keys.lock().unwrap() = keys;
    state.engine.reset_pipelines();
    Ok(())
}

/// Restarts the app after an update was installed.
#[tauri::command]
fn restart_app(app: AppHandle) {
    app.restart();
}

/// Floating button click. The click may have taken the focus from the app
/// the user was typing in: give it back at once.
#[tauri::command]
fn toggle_dictation(app: AppHandle) {
    let ours = our_windows(&app);
    insert::refocus_target(&ours);
    hotkey::inject(hotkey::HotkeyEvent::Toggle);
}

/// Our windows that a click can activate: the focus must go back to the
/// app the user is typing in.
pub(crate) fn our_windows(app: &AppHandle) -> Vec<isize> {
    let proposal = app.get_webview_window("proposal").and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize);
    bubble::raw_hwnd(app).into_iter().chain(menu::raw_hwnd(app)).chain(proposal).collect()
}

/// The correction bubble's page is drawn, `height` logical pixels high.
#[tauri::command]
fn proposal_ready(app: AppHandle, height: f64) {
    dictation::show_proposal(&app, height);
}

/// Buttons of the correction bubble.
#[tauri::command]
fn proposal_answer(apply: bool) {
    hotkey::inject(if apply { hotkey::HotkeyEvent::CorrectApply } else { hotkey::HotkeyEvent::CorrectDismiss });
}

/// Where the visible pill is inside its window (logical pixels).
#[tauri::command]
fn pill_box(x: f64, y: f64, width: f64, height: f64) {
    pill::set_box([x, y, width, height]);
}

/// The microphone menu's page has its size: show it next to its anchor.
#[tauri::command]
fn menu_size(app: AppHandle, width: f64, height: f64) {
    menu::resize(&app, width, height);
}

/// The microphone being recorded from, during a dictation.
#[tauri::command]
fn mic_in_use(state: St) -> Option<String> {
    dictation::mic_in_use(&state.engine)
}

/// Picked in the microphone menu: saved, and used at once if a dictation
/// is under way.
#[tauri::command]
fn select_microphone(app: AppHandle, microphone: String) -> Result<(), String> {
    insert::refocus_target(&our_windows(&app));
    let mut s = app.state::<Arc<AppState>>().settings.lock().unwrap().clone();
    if s.microphone != microphone {
        s.microphone = microphone.clone();
        apply_settings(&app, s)?;
    }
    let st = app.state::<Arc<AppState>>();
    dictation::switch_microphone(&app, &st.engine, &microphone);
    Ok(())
}

/// State for the pill page when it (re)loads.
#[tauri::command]
fn pill_state() -> dictation::StateEvent {
    dictation::current_state()
}

/// The pill page answers each show, proving it is alive.
#[tauri::command]
fn pill_answer(n: u64) {
    pill::answered(n);
}

#[tauri::command]
fn list_microphones() -> audio::Microphones {
    audio::list()
}

#[tauri::command]
fn mic_test_start(app: AppHandle, state: St, microphone: String) -> Result<String, String> {
    state.engine.mic_test_start(&app, &microphone)
}

#[tauri::command]
fn mic_test_stop(state: St) {
    state.engine.mic_test_stop();
}

#[derive(Serialize)]
struct AppInfo {
    version: String,
    /// Model behind each engine of the settings: "stt:mai", "rewrite:gemini"...
    models: std::collections::BTreeMap<&'static str, &'static str>,
}

#[tauri::command]
fn app_info(app: AppHandle) -> AppInfo {
    AppInfo {
        version: app.package_info().version.to_string(),
        models: [
            ("stt:mai", voice_core::providers::azure_speech::MAI_MODEL),
            ("stt:voxtral", dictation::MISTRAL_STT_MODEL),
            ("stt:gemini", dictation::GEMINI_MODEL),
            ("rewrite:mistral", dictation::MISTRAL_CHAT_MODEL),
            ("rewrite:gemini", dictation::GEMINI_MODEL),
        ]
        .into(),
    }
}

/// Quick language switch (floating button): moves to the next favourite.
#[tauri::command]
fn cycle_language(app: AppHandle) -> Result<String, String> {
    let mut s = app.state::<Arc<AppState>>().settings.lock().unwrap().clone();
    s.dictation_language = s.next_language();
    Ok(apply_settings(&app, s)?.dictation_language)
}

pub(crate) fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Tauri registers for raw keyboard input by default, and Windows then
        // never calls this process's low-level keyboard hook (push-to-talk).
        .device_event_filter(tauri::DeviceEventFilter::Always)
        // One instance at a time: launching again opens the existing window.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main(app)))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, None))
        .setup(|app| {
            // STM_DATA_DIR: separate data (tests, demos).
            let dir = match std::env::var_os("STM_DATA_DIR") {
                Some(d) => PathBuf::from(d),
                None => app.path().app_data_dir()?,
            };
            std::fs::create_dir_all(&dir)?;
            log::init(&dir);
            crate::log!("Speaking To Me {} started", app.package_info().version);
            let settings = Settings::load(&dir.join("settings.json"));
            // Keeps the id of this PC from one launch to the next.
            let _ = settings.save(&dir.join("settings.json"));
            let sync_key = if settings.sync_enabled { sync::load_key(&dir) } else { None };
            let conn = db::open(&dir.join("speaking-to-me.db"))?;
            let dictionary = db::dictionary(&conn);
            let _ = history::purge(&conn, settings.history_days().1);
            let keys = secrets::load(&dir);
            let first_run = !settings.onboarded;
            // A reinstall (not an update) removes the start with Windows: put it back.
            if settings.autostart && !app.autolaunch().is_enabled().unwrap_or(true) {
                let r = app.autolaunch().enable();
                crate::log!("start with Windows was missing, restored: {}", r.is_ok());
            }
            let shortcut = settings.shortcut();
            hotkey::set_correct_shortcut(settings.correct_shortcut.as_ref());
            media::set_enabled(settings.quiet_playback, settings.dictation_sounds);
            flash::set_enabled(settings.insert_effect);
            let local = Arc::new(voice_core::offline::LocalTranscriber::new(dir.join("models")));
            let state = Arc::new(AppState {
                dir,
                db: Mutex::new(conn),
                dictionary: Mutex::new(dictionary),
                settings: Mutex::new(settings),
                keys: Mutex::new(keys),
                engine: dictation::Engine::new(),
                local,
                sync: Mutex::new(sync::Runtime::with_key(sync_key)),
            });
            app.manage(state);

            pill::setup(app.handle());
            flash::setup(app.handle());
            #[cfg(debug_assertions)]
            flash::start_test();
            bubble::setup(app.handle());
            menu::setup(app.handle());
            insert::start_focus_tracker();
            sync::start_loop(app.handle().clone(), app.state::<Arc<AppState>>().inner().clone());
            let (tx, rx) = std::sync::mpsc::channel();
            hotkey::start(&shortcut, tx);
            dictation::run_loop(app.handle().clone(), rx);

            tray::create(app.handle())?;

            if let Some(w) = app.get_webview_window("main") {
                let win = w.clone();
                // Closing the window keeps dictation running in the tray.
                w.on_window_event(move |e| {
                    if let WindowEvent::CloseRequested { api, .. } = e {
                        api.prevent_close();
                        let _ = win.hide();
                    }
                });
            }
            // First run, or launched by the installer: show the window.
            if first_run || std::env::args().any(|a| a == "--show") {
                show_main(app.handle());
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            set_update_available,
            get_settings,
            set_settings,
            key_status,
            set_api_key,
            remove_api_key,
            list_microphones,
            mic_test_start,
            mic_test_stop,
            toggle_dictation,
            pill_state,
            pill_answer,
            proposal_ready,
            proposal_answer,
            pill_box,
            menu_size,
            mic_in_use,
            select_microphone,
            cycle_language,
            sync::sync_status,
            sync::sync_enable,
            sync::sync_disable,
            sync::sync_now,
            sync::suggest_sync_dirs,
            restart_app,
            capture_shortcut,
            reset_button_position,
            dict_list,
            dict_add,
            dict_import,
            dict_update,
            dict_delete,
            apps_list,
            history_list,
            history_update,
            history_delete,
            history_clear,
            history_paste,
            stats,
            app_set_category,
            app_info,
            offline::offline_languages,
            offline::offline_download,
            offline::offline_remove
        ])
        .build(tauri::generate_context!())
        .expect("error while running Speaking To Me")
        .run(|_, event| {
            // Quitting in the middle of a dictation: give the sound back.
            if let tauri::RunEvent::Exit = event {
                media::restore_and_wait();
            }
        });
}
