//! Rust-side texts (tray menu). The interface is translated in `src/i18n.ts`.

/// Resolves the language setting ("auto", "fr", "en") to a supported language.
pub fn resolve(setting: &str) -> &'static str {
    match setting {
        "fr" => "fr",
        "en" => "en",
        _ => system_language(),
    }
}

/// French if Windows displays in French, English otherwise.
fn system_language() -> &'static str {
    use windows::Win32::Globalization::GetUserDefaultUILanguage;
    let id = unsafe { GetUserDefaultUILanguage() };
    if id & 0x3ff == 0x0c { "fr" } else { "en" }
}

pub struct TrayText {
    pub show: &'static str,
    pub language: &'static str,
    pub button: &'static str,
    pub quit: &'static str,
    /// Menu item when a new version is available; {v} is the version.
    pub update: &'static str,
    pub update_tip: &'static str,
}

pub fn tray(lang: &str) -> TrayText {
    if lang == "fr" {
        TrayText {
            show: "Ouvrir Speaking To Me",
            language: "Langue de dictée",
            button: "Bouton micro flottant",
            quit: "Quitter",
            update: "Installer la mise à jour {v}",
            update_tip: "Speaking To Me : mise à jour {v} disponible",
        }
    } else {
        TrayText {
            show: "Open Speaking To Me",
            language: "Dictation language",
            button: "Floating microphone button",
            quit: "Quit",
            update: "Install update {v}",
            update_tip: "Speaking To Me: update {v} available",
        }
    }
}

/// Name of a dictation language for the tray menu.
pub fn language_name(code: &str, ui: &str) -> String {
    let name = match code {
        "auto" => return if ui == "fr" { "Détection automatique".into() } else { "Detect automatically".into() },
        "fr" => "Français",
        "en" => "English",
        "es" => "Español",
        "de" => "Deutsch",
        "it" => "Italiano",
        "pt" => "Português",
        "nl" => "Nederlands",
        "pl" => "Polski",
        "ja" => "日本語",
        "zh" => "中文",
        "ar" => "العربية",
        other => other,
    };
    name.to_string()
}
