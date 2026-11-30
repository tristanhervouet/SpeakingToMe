mod audio;
mod bubble;
mod context;
mod db;
mod dictation;
mod history;
mod hotkey;
mod i18n;
mod insert;
mod log;
mod pill;
mod secrets;
mod settings;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use settings::Settings;
use tauri::menu::{CheckMenuItem, Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent, Wry};
use tauri_plugin_autostart::ManagerExt as _;

pub struct AppState {
    pub dir: PathBuf,
    pub db: Mutex<rusqlite::Connection>,
    /// Loaded from the database, refreshed after each change.
    pub dictionary: Mutex<voice_core::dictionary::Dictionary>,
    pub settings: Mutex<Settings>,
    pub keys: Mutex<secrets::Keys>,
    pub engine: dictation::Engine,
}

impl AppState {
    fn settings_path(&self) -> PathBuf {
        self.dir.join("settings.json")
    }

    fn reload_dictionary(&self) {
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

struct TrayItems {
    show: MenuItem<Wry>,
    button: CheckMenuItem<Wry>,
    quit: MenuItem<Wry>,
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
fn apply_settings(app: &AppHandle, settings: Settings) -> Result<Settings, String> {
    let state = app.state::<Arc<AppState>>();
    let mut new = settings.sanitize();
    let old = state.settings.lock().unwrap().clone();
    // Saved by the floating button itself, never by the interface.
    new.button_position = old.button_position;
    if new.autostart != old.autostart {
        let al = app.autolaunch();
        let r = if new.autostart { al.enable() } else { al.disable() };
        r.map_err(|_| "E:autostart".to_string())?;
    }
    if new.shortcut() != old.shortcut() {
        hotkey::set_shortcut(&new.shortcut());
    }
    new.save(&state.settings_path()).map_err(|e| e.to_string())?;
    *state.settings.lock().unwrap() = new.clone();
    if new.language != old.language {
        apply_tray_language(app);
    }
    if new.history != old.history {
        let (keep, days) = new.history_days();
        let conn = state.db.lock().unwrap();
        let _ = if keep { history::purge(&conn, days).map(|_| ()) } else { history::clear(&conn) };
    }
    if new.floating_button != old.floating_button || new.button_size != old.button_size {
        bubble::apply(app);
    }
    if let Some(items) = app.try_state::<TrayItems>() {
        let _ = items.button.set_checked(new.floating_button);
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
}

#[tauri::command]
fn key_status(state: St) -> KeyStatus {
    let k = state.keys.lock().unwrap();
    KeyStatus { mistral: !k.mistral.is_empty(), gemini: !k.gemini.is_empty() }
}

/// Checks the key with the provider, then stores it encrypted.
#[tauri::command]
async fn set_api_key(state: St<'_>, provider: String, key: String) -> Result<(), String> {
    let key = secrets::clean_key(&key);
    if key.is_empty() {
        return Err("E:empty".into());
    }
    secrets::verify(&provider, &key).await?;
    let mut keys = state.keys.lock().unwrap().clone();
    keys.set(&provider, key)?;
    secrets::save(&state.dir, &keys)?;
    *state.keys.lock().unwrap() = keys;
    state.engine.reset_pipelines();
    Ok(())
}

#[tauri::command]
fn remove_api_key(state: St, provider: String) -> Result<(), String> {
    let mut keys = state.keys.lock().unwrap().clone();
    keys.set(&provider, String::new())?;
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
    let ours: Vec<isize> = bubble::raw_hwnd(&app).into_iter().collect();
    insert::refocus_target(&ours);
    hotkey::inject(hotkey::HotkeyEvent::Toggle);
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
    stt_model: &'static str,
    chat_model: &'static str,
    fallback_model: &'static str,
}

#[tauri::command]
fn app_info(app: AppHandle) -> AppInfo {
    AppInfo {
        version: app.package_info().version.to_string(),
        stt_model: dictation::MISTRAL_STT_MODEL,
        chat_model: dictation::MISTRAL_CHAT_MODEL,
        fallback_model: dictation::GEMINI_MODEL,
    }
}

fn apply_tray_language(app: &AppHandle) {
    let lang = i18n::resolve(&app.state::<Arc<AppState>>().settings.lock().unwrap().language);
    let t = i18n::tray(lang);
    if let Some(items) = app.try_state::<TrayItems>() {
        let _ = items.show.set_text(t.show);
        let _ = items.button.set_text(t.button);
        let _ = items.quit.set_text(t.quit);
    }
}

fn show_main(app: &AppHandle) {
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
            let conn = db::open(&dir.join("speaking-to-me.db"))?;
            let dictionary = db::dictionary(&conn);
            let _ = history::purge(&conn, settings.history_days().1);
            let keys = secrets::load(&dir);
            let first_run = !settings.onboarded;
            let shortcut = settings.shortcut();
            let button_on = settings.floating_button;
            let lang = i18n::resolve(&settings.language);
            let state = Arc::new(AppState {
                dir,
                db: Mutex::new(conn),
                dictionary: Mutex::new(dictionary),
                settings: Mutex::new(settings),
                keys: Mutex::new(keys),
                engine: dictation::Engine::new(),
            });
            app.manage(state);

            pill::setup(app.handle());
            bubble::setup(app.handle());
            insert::start_focus_tracker();
            let (tx, rx) = std::sync::mpsc::channel();
            hotkey::start(&shortcut, tx);
            dictation::run_loop(app.handle().clone(), rx);

            let t = i18n::tray(lang);
            let show = MenuItem::with_id(app, "show", t.show, true, None::<&str>)?;
            let button = CheckMenuItem::with_id(app, "button", t.button, true, button_on, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", t.quit, true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &button, &quit])?;
            app.manage(TrayItems { show, button, quit });
            TrayIconBuilder::new()
                .icon(app.default_window_icon().unwrap().clone())
                .tooltip("Speaking To Me")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => show_main(app),
                    "button" => {
                        let mut s = app.state::<Arc<AppState>>().settings.lock().unwrap().clone();
                        s.floating_button = !s.floating_button;
                        let _ = apply_settings(app, s);
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } =
                        event
                    {
                        show_main(tray.app_handle());
                    }
                })
                .build(app)?;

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
            get_settings,
            set_settings,
            key_status,
            set_api_key,
            remove_api_key,
            list_microphones,
            mic_test_start,
            mic_test_stop,
            toggle_dictation,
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
            app_info
        ])
        .run(tauri::generate_context!())
        .expect("error while running Speaking To Me");
}
