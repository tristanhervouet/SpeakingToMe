//! Rust-side texts (tray menu). The interface is translated in `src/i18n.ts`
//! and `src/locales/`.

/// Interface languages, as stored in the settings ("auto" aside).
pub const UI_LANGUAGES: [&str; 10] = ["fr", "en", "es", "de", "it", "pt-BR", "pt-PT", "nl", "pl", "ja"];

/// Resolves the language setting ("auto", "fr", "pt-BR"…) to a supported language.
pub fn resolve(setting: &str) -> &'static str {
    UI_LANGUAGES.iter().find(|l| **l == setting).copied().unwrap_or_else(system_language)
}

/// The language Windows displays in, if the interface has it; else English.
fn system_language() -> &'static str {
    use windows::Win32::Globalization::GetUserDefaultUILanguage;
    let id = unsafe { GetUserDefaultUILanguage() };
    match id & 0x3ff {
        0x0c => "fr",
        0x0a => "es",
        0x07 => "de",
        0x10 => "it",
        // Portuguese: 0x0816 is Portugal, the other variants Brazil.
        0x16 if id == 0x0816 => "pt-PT",
        0x16 => "pt-BR",
        0x13 => "nl",
        0x15 => "pl",
        0x11 => "ja",
        _ => "en",
    }
}

pub struct TrayText {
    pub show: &'static str,
    pub language: &'static str,
    pub button: &'static str,
    pub quit: &'static str,
    /// Menu item when a new version is available; {v} is the version.
    pub update: &'static str,
    pub update_tip: &'static str,
    /// The "auto" dictation language.
    pub auto: &'static str,
}

pub fn tray(lang: &str) -> TrayText {
    match lang {
        "fr" => TrayText {
            show: "Ouvrir Speaking To Me",
            language: "Langue de dictée",
            button: "Bouton micro flottant",
            quit: "Quitter",
            update: "Installer la mise à jour {v}",
            update_tip: "Speaking To Me : mise à jour {v} disponible",
            auto: "Détection automatique",
        },
        "es" => TrayText {
            show: "Abrir Speaking To Me",
            language: "Idioma de dictado",
            button: "Botón de micrófono flotante",
            quit: "Salir",
            update: "Instalar la actualización {v}",
            update_tip: "Speaking To Me: actualización {v} disponible",
            auto: "Detección automática",
        },
        "de" => TrayText {
            show: "Speaking To Me öffnen",
            language: "Diktiersprache",
            button: "Schwebende Mikrofontaste",
            quit: "Beenden",
            update: "Update {v} installieren",
            update_tip: "Speaking To Me: Update {v} verfügbar",
            auto: "Automatisch erkennen",
        },
        "it" => TrayText {
            show: "Apri Speaking To Me",
            language: "Lingua di dettatura",
            button: "Pulsante microfono mobile",
            quit: "Esci",
            update: "Installa l'aggiornamento {v}",
            update_tip: "Speaking To Me: aggiornamento {v} disponibile",
            auto: "Rilevamento automatico",
        },
        "pt-BR" => TrayText {
            show: "Abrir o Speaking To Me",
            language: "Idioma do ditado",
            button: "Botão de microfone flutuante",
            quit: "Sair",
            update: "Instalar a atualização {v}",
            update_tip: "Speaking To Me: atualização {v} disponível",
            auto: "Detecção automática",
        },
        "pt-PT" => TrayText {
            show: "Abrir o Speaking To Me",
            language: "Idioma do ditado",
            button: "Botão de microfone flutuante",
            quit: "Sair",
            update: "Instalar a atualização {v}",
            update_tip: "Speaking To Me: atualização {v} disponível",
            auto: "Deteção automática",
        },
        "nl" => TrayText {
            show: "Speaking To Me openen",
            language: "Dicteertaal",
            button: "Zwevende microfoonknop",
            quit: "Afsluiten",
            update: "Update {v} installeren",
            update_tip: "Speaking To Me: update {v} beschikbaar",
            auto: "Automatisch herkennen",
        },
        "pl" => TrayText {
            show: "Otwórz Speaking To Me",
            language: "Język dyktowania",
            button: "Pływający przycisk mikrofonu",
            quit: "Zakończ",
            update: "Zainstaluj aktualizację {v}",
            update_tip: "Speaking To Me: dostępna aktualizacja {v}",
            auto: "Wykrywaj automatycznie",
        },
        "ja" => TrayText {
            show: "Speaking To Me を開く",
            language: "音声入力の言語",
            button: "フローティングマイクボタン",
            quit: "終了",
            update: "アップデート {v} をインストール",
            update_tip: "Speaking To Me: アップデート {v} があります",
            auto: "自動検出",
        },
        _ => TrayText {
            show: "Open Speaking To Me",
            language: "Dictation language",
            button: "Floating microphone button",
            quit: "Quit",
            update: "Install update {v}",
            update_tip: "Speaking To Me: update {v} available",
            auto: "Detect automatically",
        },
    }
}

/// Name of a dictation language for the tray menu.
pub fn language_name(code: &str, ui: &str) -> String {
    let name = match code {
        "auto" => tray(ui).auto,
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
