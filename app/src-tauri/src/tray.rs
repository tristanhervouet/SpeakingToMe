//! The tray icon and its menu: open, dictation language (favourites),
//! floating button, quit. The menu is rebuilt when the settings change.

use std::sync::{Arc, Mutex};

use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, Wry};

use crate::{AppState, i18n};

const ID: &str = "main";

/// Version of the update found by the app, if any.
static UPDATE: Mutex<Option<String>> = Mutex::new(None);

/// The app icon with an orange dot in the bottom-right corner.
fn badged_icon(base: &Image) -> Image<'static> {
    let (w, h) = (base.width() as i32, base.height() as i32);
    let mut rgba = base.rgba().to_vec();
    let r = w.min(h) as f32 * 0.24;
    let (cx, cy) = (w as f32 - r - 0.5, h as f32 - r - 0.5);
    let border = (w.min(h) as f32 * 0.06).max(1.0);
    for y in 0..h {
        for x in 0..w {
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            let color = if d <= r - border {
                [249, 115, 22]
            } else if d <= r {
                [255, 255, 255]
            } else {
                continue;
            };
            // Soft edge over one pixel.
            let alpha = (r + 0.5 - d).clamp(0.0, 1.0);
            let i = ((y * w + x) * 4) as usize;
            for c in 0..3 {
                rgba[i + c] = (color[c] as f32 * alpha + rgba[i + c] as f32 * (1.0 - alpha)) as u8;
            }
            rgba[i + 3] = (255.0 * alpha + rgba[i + 3] as f32 * (1.0 - alpha)) as u8;
        }
    }
    Image::new_owned(rgba, w as u32, h as u32)
}

/// Shows or removes the orange dot and the "Install update" menu item.
pub fn set_update(app: &AppHandle, version: Option<String>) {
    if *UPDATE.lock().unwrap() == version {
        return;
    }
    *UPDATE.lock().unwrap() = version.clone();
    let Some(tray) = app.tray_by_id(ID) else { return };
    let base = app.default_window_icon().unwrap().clone();
    let lang = i18n::resolve(&app.state::<Arc<AppState>>().settings.lock().unwrap().language);
    let tip = match &version {
        Some(v) => i18n::tray(lang).update_tip.replace("{v}", v),
        None => "Speaking To Me".into(),
    };
    let _ = tray.set_icon(Some(if version.is_some() { badged_icon(&base) } else { base }));
    let _ = tray.set_tooltip(Some(tip));
    refresh(app);
}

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
    let menu = Menu::with_items(app, &[&show, &langs, &button, &sep, &quit])?;
    if let Some(v) = UPDATE.lock().unwrap().clone() {
        let update = MenuItem::with_id(app, "update", t.update.replace("{v}", &v), true, None::<&str>)?;
        menu.prepend_items(&[&update, &PredefinedMenuItem::separator(app)?])?;
    }
    Ok(menu)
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
                "update" => {
                    // The interface holds the update found: it installs it.
                    crate::show_main(app);
                    let _ = app.emit("install-update", ());
                }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badge_is_drawn_in_the_corner() {
        let blue = [20u8, 80, 200, 255].repeat(32 * 32);
        let img = badged_icon(&Image::new(&blue, 32, 32));
        let px = |x: usize, y: usize| img.rgba()[(y * 32 + x) * 4..][..4].to_vec();
        assert_eq!(px(26, 26), vec![249, 115, 22, 255]);
        assert_eq!(px(8, 8), vec![20, 80, 200, 255]);
        assert_eq!(px(31, 0), vec![20, 80, 200, 255]);
    }
}
