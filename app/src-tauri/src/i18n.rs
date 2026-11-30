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
    pub button: &'static str,
    pub quit: &'static str,
}

pub fn tray(lang: &str) -> TrayText {
    if lang == "fr" {
        TrayText { show: "Ouvrir Speaking To Me", button: "Bouton micro flottant", quit: "Quitter" }
    } else {
        TrayText { show: "Open Speaking To Me", button: "Floating microphone button", quit: "Quit" }
    }
}
