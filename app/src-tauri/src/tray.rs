//! The tray icon and its menu: open, dictation language (favourites),
//! floating button, quit. The menu is rebuilt when the settings change.

use std::sync::Arc;

use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

use crate::{AppState, i18n};

const ID: &str = "main";

fn build_menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let s = app.state::<Arc<AppState>>().settings.lock().unwrap().clone();
    let lang = i18n::resolve(&s.language);
    let t = i18n::tray(lang);
    let show = MenuItem::with_id(app, "show", t.show, true, None::<&str>)?;
    let langs = Submenu::with_id(app, "langs", t.language, true)?;
    for code in &s.favorite_languages {
        let item = CheckMenuItem::with_id(
            app,
            format!("lang:{code}"),
            i18n::language_name(code, lang),
            true,
            *code == s.dictation_language,
            None::<&str>,
        )?;
        langs.append(&item)?;
    }
    let button = CheckMenuItem::with_id(app, "button", t.button, true, s.floating_button, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", t.quit, true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    Menu::with_items(app, &[&show, &langs, &button, &sep, &quit])
}

/// Rebuilds the menu (language, checked items) after a settings change.
pub fn refresh(app: &AppHandle) {
    if let (Some(tray), Ok(menu)) = (app.tray_by_id(ID), build_menu(app)) {
        let _ = tray.set_menu(Some(menu));
    }
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let menu = build_menu(app)?;
    TrayIconBuilder::with_id(ID)
        .icon(app.default_window_icon().unwrap().clone())
        .tooltip("Speaking To Me")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            let id = event.id.as_ref();
            let mut s = app.state::<Arc<AppState>>().settings.lock().unwrap().clone();
            match id {
                "show" => crate::show_main(app),
                "button" => {
                    s.floating_button = !s.floating_button;
                    let _ = crate::apply_settings(app, s);
                }
                "quit" => app.exit(0),
                _ => {
                    if let Some(code) = id.strip_prefix("lang:") {
                        s.dictation_language = code.to_string();
                        let _ = crate::apply_settings(app, s);
                    }
                }
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                crate::show_main(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}
