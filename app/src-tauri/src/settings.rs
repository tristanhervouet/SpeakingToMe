//! User settings, stored as JSON in the app data folder. API keys are not here
//! (see `secrets.rs`).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

use crate::context::CATEGORIES;

/// Style and correction level for one kind of app.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CategoryStyle {
    /// formal | casual | very-casual
    pub style: String,
    /// raw | clean | rewrite
    pub level: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    /// Interface language: auto | fr | en
    pub language: String,
    /// auto | light | dark
    pub appearance: String,
    /// Microphone name; empty = Windows default (follows device changes).
    pub microphone: String,
    /// Key to hold while speaking: lctrl | rctrl | ralt
    pub trigger: String,
    /// Language spoken: auto, or an ISO 639-1 code (fr, en, es...).
    pub dictation_language: String,
    /// Before per-app styles: kept to seed the "other" category.
    pub style: String,
    pub level: String,
    /// Style per kind of app: email, messaging, ai, document, other.
    pub styles: BTreeMap<String, CategoryStyle>,
    pub autostart: bool,
    /// True once the first-run setup is finished.
    pub onboarded: bool,
    /// Double-tap the key for hands-free dictation.
    pub hands_free: bool,
    /// Show the floating microphone button.
    pub floating_button: bool,
    /// Last position of the floating button (physical pixels).
    pub button_position: Option<(i32, i32)>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: "auto".into(),
            appearance: "auto".into(),
            microphone: String::new(),
            trigger: "lctrl".into(),
            dictation_language: "auto".into(),
            style: "formal".into(),
            level: "clean".into(),
            styles: BTreeMap::new(),
            autostart: false,
            onboarded: false,
            hands_free: true,
            floating_button: false,
            button_position: None,
        }
    }
}

pub const DICTATION_LANGUAGES: [&str; 12] =
    ["auto", "fr", "en", "es", "de", "it", "pt", "nl", "pl", "ja", "zh", "ar"];

impl Settings {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str::<Self>(&s).ok())
            .unwrap_or_default()
            .sanitize()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        std::fs::write(path, serde_json::to_string_pretty(self).unwrap_or_default())
    }

    pub fn sanitize(mut self) -> Self {
        fn keep(v: &mut String, allowed: &[&str], default: &str) {
            if !allowed.contains(&v.as_str()) {
                *v = default.into();
            }
        }
        keep(&mut self.language, &["auto", "fr", "en"], "auto");
        keep(&mut self.appearance, &["auto", "light", "dark"], "auto");
        keep(&mut self.trigger, &["lctrl", "rctrl", "ralt"], "lctrl");
        keep(&mut self.dictation_language, &DICTATION_LANGUAGES, "auto");
        keep(&mut self.style, &["formal", "casual", "very-casual"], "formal");
        keep(&mut self.level, &["raw", "clean", "rewrite"], "clean");
        self.styles.retain(|k, _| CATEGORIES.contains(&k.as_str()));
        for cat in CATEGORIES {
            let default_style = match cat {
                "messaging" | "ai" => "casual",
                "other" => self.style.as_str(),
                _ => "formal",
            };
            let default_level = if cat == "other" { self.level.as_str() } else { "clean" };
            let entry = self.styles.entry(cat.to_string()).or_insert_with(|| CategoryStyle {
                style: default_style.into(),
                level: default_level.into(),
            });
            keep(&mut entry.style, &["formal", "casual", "very-casual"], default_style);
            keep(&mut entry.level, &["raw", "clean", "rewrite"], default_level);
        }
        self.microphone = self.microphone.trim().to_string();
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_values_fall_back_to_defaults() {
        let s: Settings = serde_json::from_str(r#"{"trigger":"f13","style":"pirate","language":"fr"}"#).unwrap();
        let s = s.sanitize();
        assert_eq!(s.trigger, "lctrl");
        assert_eq!(s.style, "formal");
        assert_eq!(s.language, "fr");
        assert_eq!(s.level, "clean");
        assert_eq!(s.styles.len(), 5);
        assert_eq!(s.styles["messaging"].style, "casual");
    }
}
