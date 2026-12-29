//! User settings, stored as JSON in the app data folder. API keys are not here
//! (see `secrets.rs`).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

use crate::context::CATEGORIES;
use crate::hotkey::{self, Shortcut};

/// Style and correction level for one kind of app.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CategoryStyle {
    /// formal | casual | very-casual
    pub style: String,
    /// raw | clean | rewrite
    pub level: String,
    /// Read the text already in the field so the dictated text fits in
    /// (sent to the provider with the dictation, never stored).
    #[serde(default)]
    pub use_field_text: bool,
    /// With `use_field_text`: rewrite the whole sentence being dictated
    /// into and replace it in the field, not just insert the new words.
    #[serde(default)]
    pub rewrite_sentence: bool,
    /// The user's own style instructions ("tutoyer", "sign with Tristan"...).
    #[serde(default)]
    pub instructions: String,
}

/// Longest custom instructions kept, in characters.
pub const MAX_INSTRUCTIONS: usize = 600;

/// API prices used to estimate costs, in US dollars. The providers do not
/// expose the bill to an API key, so costs are computed from what each
/// request consumed; the user can correct a price when it changes.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Prices {
    /// MAI-Transcribe (Azure Speech fast transcription), per minute of audio.
    pub azure_stt_per_min: f64,
    /// Voxtral transcription, per minute of audio.
    pub mistral_stt_per_min: f64,
    /// Mistral chat model (rewrite), per million tokens.
    pub mistral_in: f64,
    pub mistral_out: f64,
    /// Gemini, per million tokens (the audio counts as input).
    pub gemini_in: f64,
    pub gemini_out: f64,
    /// Mistral Small (the correction shortcut), per million tokens.
    pub mistral_small_in: f64,
    pub mistral_small_out: f64,
}

impl Default for Prices {
    fn default() -> Self {
        Self {
            // $0.36 an hour (list price; a promotion lowers it until the end of 2026).
            azure_stt_per_min: 0.006,
            mistral_stt_per_min: 0.0035,
            mistral_in: 1.5,
            mistral_out: 7.5,
            gemini_in: 0.75,
            gemini_out: 3.75,
            mistral_small_in: 0.15,
            mistral_small_out: 0.6,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    /// Interface language: auto, or one of `i18n::UI_LANGUAGES`
    pub language: String,
    /// auto | light | dark
    pub appearance: String,
    /// Microphone name; empty = Windows default (follows device changes).
    pub microphone: String,
    /// Key to hold while speaking: lctrl | rctrl | ralt | custom
    pub trigger: String,
    /// The user's own shortcut, used when `trigger` is "custom".
    pub custom_shortcut: Option<Shortcut>,
    /// Shortcut that corrects the selection, or the sentence at the cursor.
    pub correct_shortcut: Option<Shortcut>,
    /// How long the shortcut must be held before a dictation starts (ms).
    pub hold_ms: u32,
    /// Language spoken: auto, or an ISO 639-1 code (fr, en, es...).
    pub dictation_language: String,
    /// Languages offered by the quick switch (floating button, tray menu).
    pub favorite_languages: Vec<String>,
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
    /// Pause the music and mute other sounds while dictating (on by default).
    pub quiet_playback: bool,
    /// A short sound when the dictation starts and ends (off by default).
    pub dictation_sounds: bool,
    /// A short highlight over the text just inserted or corrected (on by default).
    pub insert_effect: bool,
    /// Spoken formatting commands: "à la ligne", "virgule"... (on by default).
    pub voice_commands: bool,
    /// Names fixed by hand after a dictation go into the dictionary (on by default).
    pub learn_words: bool,
    /// Show the floating microphone button.
    pub floating_button: bool,
    /// small | medium | large
    pub button_size: String,
    /// Opacity of the button at rest, in percent (it is opaque when in use).
    pub button_opacity: u32,
    /// How long dictated texts are kept: off | 7 | 30 | 365 | forever.
    pub history: String,
    /// Last position of the floating button (physical pixels).
    pub button_position: Option<(i32, i32)>,
    /// This PC in the sync folder.
    pub device_id: String,
    pub sync_enabled: bool,
    /// Folder kept in sync by OneDrive, Google Drive or Dropbox.
    pub sync_dir: String,
    /// Last change of the settings shared between PCs (most recent wins).
    pub settings_updated_at: i64,
    pub prices: Prices,
    /// Speech-to-text engines, in the order they are tried (see `STT_ENGINES`).
    pub stt_order: Vec<String>,
    /// Chat models that rewrite the transcript, in order (see `REWRITE_ENGINES`).
    pub rewrite_order: Vec<String>,
    /// Engines turned off in the lists above: "stt:voxtral", "rewrite:gemini"...
    pub engines_off: Vec<String>,
}

/// `mai`: Azure MAI-Transcribe; `voxtral`: Mistral; `gemini`: Gemini hears the
/// audio and writes the final text in one call (no separate rewrite).
pub const STT_ENGINES: [&str; 3] = ["mai", "voxtral", "gemini"];
pub const REWRITE_ENGINES: [&str; 2] = ["mistral", "gemini"];

/// Known engines in the saved order, each once, the missing ones at the end.
fn ordered(saved: &[String], known: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for e in saved.iter().map(String::as_str).chain(known.iter().copied()) {
        if known.contains(&e) && !out.iter().any(|o| o == e) {
            out.push(e.to_string());
        }
    }
    out
}

/// The settings that follow the user from one PC to another. The microphone,
/// the shortcut, the button and the start-up option stay on each PC.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct SyncedSettings {
    pub language: String,
    pub appearance: String,
    pub dictation_language: String,
    pub favorite_languages: Vec<String>,
    pub styles: BTreeMap<String, CategoryStyle>,
    pub hands_free: bool,
    pub hold_ms: u32,
    pub history: String,
    pub updated_at: i64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: "auto".into(),
            appearance: "auto".into(),
            microphone: String::new(),
            trigger: "lctrl".into(),
            custom_shortcut: None,
            correct_shortcut: Some(Shortcut { vk: 0x43, ctrl: true, shift: true, key_name: hotkey::key_name(0x43), ..Default::default() }),
            hold_ms: 300,
            dictation_language: "auto".into(),
            favorite_languages: vec!["auto".into(), "fr".into(), "en".into()],
            style: "formal".into(),
            level: "clean".into(),
            styles: BTreeMap::new(),
            autostart: false,
            onboarded: false,
            hands_free: true,
            quiet_playback: true,
            dictation_sounds: false,
            insert_effect: true,
            voice_commands: true,
            learn_words: true,
            floating_button: true,
            button_size: "medium".into(),
            button_opacity: 50,
            button_position: None,
            history: "forever".into(),
            device_id: String::new(),
            sync_enabled: false,
            sync_dir: String::new(),
            settings_updated_at: 0,
            prices: Prices::default(),
            stt_order: STT_ENGINES.map(String::from).to_vec(),
            rewrite_order: REWRITE_ENGINES.map(String::from).to_vec(),
            engines_off: Vec::new(),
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

    pub fn synced(&self) -> SyncedSettings {
        SyncedSettings {
            language: self.language.clone(),
            appearance: self.appearance.clone(),
            dictation_language: self.dictation_language.clone(),
            favorite_languages: self.favorite_languages.clone(),
            styles: self.styles.clone(),
            hands_free: self.hands_free,
            hold_ms: self.hold_ms,
            history: self.history.clone(),
            updated_at: self.settings_updated_at,
        }
    }

    pub fn apply_synced(&mut self, r: &SyncedSettings) {
        self.language = r.language.clone();
        self.appearance = r.appearance.clone();
        self.dictation_language = r.dictation_language.clone();
        self.favorite_languages = r.favorite_languages.clone();
        self.styles = r.styles.clone();
        self.hands_free = r.hands_free;
        self.hold_ms = r.hold_ms;
        self.history = r.history.clone();
        self.settings_updated_at = r.updated_at;
    }

    /// True if the shared settings differ (whatever their date).
    pub fn synced_differs(&self, other: &Settings) -> bool {
        let (mut a, mut b) = (self.synced(), other.synced());
        a.updated_at = 0;
        b.updated_at = 0;
        a != b
    }

    /// Days of history to keep (0 = no limit), and whether to keep any.
    pub fn history_days(&self) -> (bool, u32) {
        match self.history.as_str() {
            "off" => (false, 0),
            "forever" => (true, 0),
            d => (true, d.parse().unwrap_or(0)),
        }
    }

    /// The next favourite language after the current one.
    pub fn next_language(&self) -> String {
        let favs = &self.favorite_languages;
        let i = favs.iter().position(|l| *l == self.dictation_language).unwrap_or(0);
        favs.get((i + 1) % favs.len().max(1)).cloned().unwrap_or_else(|| "auto".into())
    }

    /// Speech engines to try, in order, without the ones turned off.
    pub fn stt_engines(&self) -> Vec<&str> {
        self.stt_order.iter().map(String::as_str).filter(|e| !self.engines_off.contains(&format!("stt:{e}"))).collect()
    }

    /// Rewrite models to try, in order, without the ones turned off.
    pub fn rewrite_engines(&self) -> Vec<&str> {
        self.rewrite_order
            .iter()
            .map(String::as_str)
            .filter(|e| !self.engines_off.contains(&format!("rewrite:{e}")))
            .collect()
    }

    /// The shortcut that starts a dictation.
    pub fn shortcut(&self) -> Shortcut {
        match self.trigger.as_str() {
            "rctrl" => Shortcut::key(hotkey::VK_RCONTROL),
            "ralt" => Shortcut::key(hotkey::VK_RMENU),
            "custom" => self.custom_shortcut.clone().unwrap_or_else(|| Shortcut::key(hotkey::VK_LCONTROL)),
            _ => Shortcut::key(hotkey::VK_LCONTROL),
        }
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
        if self.language != "auto" && !crate::i18n::UI_LANGUAGES.contains(&self.language.as_str()) {
            self.language = "auto".into();
        }
        keep(&mut self.appearance, &["auto", "light", "dark"], "auto");
        keep(&mut self.trigger, &["lctrl", "rctrl", "ralt", "custom"], "lctrl");
        if self.correct_shortcut.as_ref().is_some_and(|s| !hotkey::valid_correct_shortcut(s)) {
            self.correct_shortcut = None;
        }
        if self.trigger == "custom" && self.custom_shortcut.as_ref().is_none_or(|s| s.vk == 0) {
            self.trigger = "lctrl".into();
        }
        self.hold_ms = self.hold_ms.clamp(100, 1500);
        keep(&mut self.button_size, &["small", "medium", "large"], "medium");
        self.button_opacity = self.button_opacity.clamp(15, 100);
        keep(&mut self.history, &["off", "7", "30", "365", "forever"], "forever");
        keep(&mut self.dictation_language, &DICTATION_LANGUAGES, "auto");
        let mut favs: Vec<String> = Vec::new();
        for l in &self.favorite_languages {
            if DICTATION_LANGUAGES.contains(&l.as_str()) && !favs.contains(l) {
                favs.push(l.clone());
            }
        }
        if favs.is_empty() {
            favs = vec!["auto".into(), "fr".into(), "en".into()];
        }
        // The current language is always reachable from the quick switch.
        if !favs.contains(&self.dictation_language) {
            favs.push(self.dictation_language.clone());
        }
        favs.sort_by_key(|l| DICTATION_LANGUAGES.iter().position(|x| x == l));
        self.favorite_languages = favs;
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
                use_field_text: false,
                rewrite_sentence: false,
                instructions: String::new(),
            });
            keep(&mut entry.style, &["formal", "casual", "very-casual"], default_style);
            keep(&mut entry.level, &["raw", "clean", "rewrite"], default_level);
            let text = entry.instructions.trim();
            entry.instructions = text.chars().take(MAX_INSTRUCTIONS).collect();
        }
        let d = Prices::default();
        for (v, default) in [
            (&mut self.prices.azure_stt_per_min, d.azure_stt_per_min),
            (&mut self.prices.mistral_stt_per_min, d.mistral_stt_per_min),
            (&mut self.prices.mistral_in, d.mistral_in),
            (&mut self.prices.mistral_out, d.mistral_out),
            (&mut self.prices.gemini_in, d.gemini_in),
            (&mut self.prices.gemini_out, d.gemini_out),
            (&mut self.prices.mistral_small_in, d.mistral_small_in),
            (&mut self.prices.mistral_small_out, d.mistral_small_out),
        ] {
            if !v.is_finite() || *v < 0.0 || *v > 1000.0 {
                *v = default;
            }
        }
        self.stt_order = ordered(&self.stt_order, &STT_ENGINES);
        self.rewrite_order = ordered(&self.rewrite_order, &REWRITE_ENGINES);
        let valid = |e: &String| match e.split_once(':') {
            Some(("stt", x)) => STT_ENGINES.contains(&x),
            Some(("rewrite", x)) => REWRITE_ENGINES.contains(&x),
            _ => false,
        };
        self.engines_off.retain(valid);
        self.engines_off.sort();
        self.engines_off.dedup();
        self.microphone = self.microphone.trim().to_string();
        if self.device_id.is_empty() {
            self.device_id = crate::db::new_id();
        }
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
        assert!(!s.styles["email"].use_field_text);
    }

    #[test]
    fn engine_order_keeps_known_engines_once() {
        let s: Settings = serde_json::from_str(
            r#"{"stt_order":["voxtral","whisper","voxtral"],"engines_off":["stt:mai","rewrite:x","bad"]}"#,
        )
        .unwrap();
        let s = s.sanitize();
        assert_eq!(s.stt_order, ["voxtral", "mai", "gemini"]);
        assert_eq!(s.rewrite_order, ["mistral", "gemini"]);
        assert_eq!(s.engines_off, ["stt:mai"]);
        assert_eq!(s.stt_engines(), ["voxtral", "gemini"]);
        assert_eq!(s.rewrite_engines(), ["mistral", "gemini"]);
        // Older settings files have no order: the default one.
        let old: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(old.sanitize().stt_order, ["mai", "voxtral", "gemini"]);
    }

    #[test]
    fn field_text_option_survives_a_reload() {
        let s: Settings =
            serde_json::from_str(r#"{"styles":{"email":{"style":"formal","level":"clean","use_field_text":true}}}"#)
                .unwrap();
        let s = s.sanitize();
        assert!(s.styles["email"].use_field_text);
        assert!(!s.styles["other"].use_field_text);
        assert!(!s.styles["email"].rewrite_sentence);
    }
}
