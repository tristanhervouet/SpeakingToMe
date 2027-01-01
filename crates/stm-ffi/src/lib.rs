//! The dictation core as the Android keyboard sees it, through UniFFI.
//!
//! Kotlin records the microphone and reads the field; everything else (the
//! providers in the user's order, the rewrite, the dictionary, the spaces
//! around the text) happens here, with the same code as on Windows.
//!
//! Prototype: the pipeline order and the models are those of the Windows app
//! (`app/src-tauri/src/dictation.rs`). Moving them into a crate shared by
//! both apps is step 0 of docs/PLAN-ANDROID.md.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use voice_core::audio::AudioClip;
use voice_core::dictionary::Dictionary;
use voice_core::offline::{self, LocalTranscriber};
use voice_core::pipeline::{DictationSettings, Pipeline};
use voice_core::prompt::{Context, Level, Style, Surrounding};
use voice_core::providers::ChatModel;
use voice_core::providers::azure_speech::{self, MAI_MODEL, MaiTranscriber};
use voice_core::providers::gemini::Gemini;
use voice_core::providers::openai_compat::{OpenAiChat, OpenAiTranscriber};

uniffi::setup_scaffolding!();

const MISTRAL_STT_MODEL: &str = "voxtral-mini-transcribe-3-1";
const MISTRAL_CHAT_MODEL: &str = "mistral-medium-latest";
const GEMINI_MODEL: &str = "gemini-flash-latest";

/// Text read on each side of the cursor (about 500 tokens in all).
const BEFORE_CHARS: usize = 1500;
const AFTER_CHARS: usize = 300;

#[derive(uniffi::Record, Clone, PartialEq)]
pub struct AzureKey {
    pub region: String,
    pub key: String,
}

#[derive(uniffi::Record, Clone, PartialEq)]
pub struct Keys {
    pub mistral: String,
    pub gemini: String,
    /// Azure Speech (MAI-Transcribe): one key per region.
    pub azure: Vec<AzureKey>,
}

impl Keys {
    fn any(&self) -> bool {
        !self.mistral.is_empty() || !self.gemini.is_empty() || !self.azure.is_empty()
    }

    /// Identifies the keys without keeping them in clear twice.
    fn signature(&self) -> String {
        let mut s = format!("{}|{}", self.mistral.len(), self.gemini.len());
        for k in &self.azure {
            s.push_str(&format!("|{}:{}", k.region, k.key.len()));
        }
        format!("{s}|{:x}", fnv(&format!("{}{}{:?}", self.mistral, self.gemini, self.azure.iter().map(|k| &k.key).collect::<Vec<_>>())))
    }
}

fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf29ce484222325, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}

#[derive(uniffi::Record, Clone)]
pub struct DictationConfig {
    /// formal | casual | very-casual
    pub style: String,
    /// raw | clean | rewrite
    pub level: String,
    /// auto, or an ISO 639-1 code.
    pub language: String,
    /// email | messaging | ai | document | other
    pub category: String,
    /// Read spoken formatting commands ("à la ligne", "virgule").
    pub voice_commands: bool,
    /// Terms and `a -> b` replacements, one per line.
    pub dictionary: String,
    /// The user's own style instructions.
    pub instructions: String,
    /// Where the offline languages are downloaded (empty: no offline recognition).
    pub offline_dir: String,
    /// Whether Android reports a working Internet connection. Without one, the
    /// downloaded languages are used straight away.
    pub online: bool,
}

/// The text around the cursor, read from the field (never stored or logged).
#[derive(uniffi::Record, Clone)]
pub struct FieldText {
    pub before: String,
    pub after: String,
}

#[derive(uniffi::Record)]
pub struct Dictation {
    /// What to insert at the cursor, spaces included.
    pub text: String,
    /// The transcript before the rewrite.
    pub raw: String,
    pub language: Option<String>,
    /// The providers that answered, for the log.
    pub pipeline: String,
    pub audio_ms: u64,
    /// Time spent by the speech engine, then by the rewrite model.
    pub stt_ms: u64,
    pub rewrite_ms: u64,
    pub total_ms: u64,
    /// The providers that answered, in order ("azure → mistral").
    pub answered: String,
    /// Providers that failed before one answered, with the reason.
    pub failures: Vec<String>,
    /// What each provider consumed, for the cost estimate.
    pub usage: Vec<ProviderUsage>,
}

/// What one provider consumed: "azure", "mistral", "gemini" or "mistral-small".
#[derive(uniffi::Record, Clone)]
pub struct ProviderUsage {
    pub provider: String,
    pub audio_ms: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum DictationError {
    /// `code` is one of the codes of the Windows app: E:no_key, E:silence,
    /// E:network, E:timeout, E:bad_key, E:quota, E:service, E:provider, E:audio.
    #[error("{code}: {detail}")]
    Failed { code: String, detail: String },
}

fn failed(code: &str, detail: impl Into<String>) -> DictationError {
    DictationError::Failed { code: code.into(), detail: detail.into() }
}

impl From<voice_core::Error> for DictationError {
    fn from(e: voice_core::Error) -> Self {
        failed(e.code(), e.to_string())
    }
}

/// One pipeline per speech engine (MAI, Voxtral, Gemini in one call), each
/// trying the rewrite models in order (Mistral, Gemini). Engines without a
/// key are skipped.
fn build_pipelines(keys: &Keys) -> Vec<Pipeline> {
    let gemini = (!keys.gemini.is_empty())
        .then(|| Arc::new(Gemini::new(keys.gemini.clone(), GEMINI_MODEL, Some("minimal".into()))));
    let mut rewriters: Vec<Arc<dyn ChatModel>> = Vec::new();
    if !keys.mistral.is_empty() {
        rewriters.push(Arc::new(OpenAiChat::mistral(keys.mistral.clone(), MISTRAL_CHAT_MODEL)));
    }
    if let Some(g) = &gemini {
        rewriters.push(g.clone());
    }
    let mut out = Vec::new();
    if !keys.azure.is_empty() {
        let pairs: Vec<(String, String)> = keys.azure.iter().map(|k| (k.region.clone(), k.key.clone())).collect();
        out.push(Pipeline::TwoStep {
            transcriber: Arc::new(MaiTranscriber::regions(&pairs, MAI_MODEL)),
            rewriters: rewriters.clone(),
        });
    }
    if !keys.mistral.is_empty() {
        out.push(Pipeline::TwoStep {
            transcriber: Arc::new(OpenAiTranscriber::mistral(keys.mistral.clone(), MISTRAL_STT_MODEL)),
            rewriters,
        });
    }
    if let Some(g) = gemini {
        out.push(Pipeline::GeminiOneShot(g));
    }
    out
}

#[derive(uniffi::Object)]
pub struct Engine {
    /// Reused so the HTTP connections stay open between dictations.
    pipelines: Mutex<Option<(String, Arc<Vec<Pipeline>>)>>,
    /// Offline recognition, kept so its model stays loaded between dictations.
    local: Mutex<Option<(String, Arc<LocalTranscriber>)>>,
}

impl Engine {
    fn pipelines(&self, keys: &Keys) -> Arc<Vec<Pipeline>> {
        let sig = keys.signature();
        let mut cached = self.pipelines.lock().unwrap();
        if let Some((s, p)) = cached.as_ref()
            && *s == sig
        {
            return p.clone();
        }
        let p = Arc::new(build_pipelines(keys));
        *cached = Some((sig, p.clone()));
        p
    }

    /// The offline pipeline, if languages are downloaded in `dir`. No rewrite
    /// model: offline, they could only fail after a wait.
    fn offline(&self, dir: &str) -> Option<Pipeline> {
        if dir.is_empty() {
            return None;
        }
        let mut local = self.local.lock().unwrap();
        let l = match local.as_ref() {
            Some((d, l)) if d == dir => l.clone(),
            _ => {
                let l = Arc::new(LocalTranscriber::new(dir));
                *local = Some((dir.to_string(), l.clone()));
                l
            }
        };
        l.available().then(|| Pipeline::TwoStep { transcriber: Arc::new(l), rewriters: Vec::new() })
    }
}

/// What a pipeline gave, as Kotlin wants it.
fn dictation(
    r: voice_core::pipeline::DictationResult,
    name: String,
    clip: &AudioClip,
    surrounding: &Option<Surrounding>,
    earlier: Vec<String>,
    start: Instant,
) -> Dictation {
    let text = match surrounding {
        Some(s) => {
            let (before, after) = s.spacing(&r.final_text);
            format!("{before}{}{after}", r.final_text)
        }
        None => r.final_text.clone(),
    };
    Dictation {
        text,
        raw: r.raw,
        language: r.language,
        pipeline: name,
        audio_ms: clip.duration_ms,
        stt_ms: r.stt_ms,
        rewrite_ms: r.rewrite_ms,
        answered: r.usage.iter().map(|(p, _)| *p).collect::<Vec<_>>().join(" → "),
        usage: r
            .usage
            .iter()
            .map(|(p, u)| ProviderUsage {
                provider: p.to_string(),
                audio_ms: u.audio_ms,
                input_tokens: u.input_tokens,
                output_tokens: u.output_tokens,
            })
            .collect(),
        failures: earlier.into_iter().chain(r.failures).collect(),
        total_ms: start.elapsed().as_millis() as u64,
    }
}

#[uniffi::export(async_runtime = "tokio")]
impl Engine {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self { pipelines: Mutex::new(None), local: Mutex::new(None) })
    }

    /// Opens the connection to the first provider while the user speaks.
    pub async fn warm(&self, keys: Keys) {
        if let Some(p) = self.pipelines(&keys).first() {
            p.warm().await;
        }
    }

    /// From the recording (16-bit little-endian mono PCM, as `AudioRecord`
    /// gives it) to the text to insert.
    pub async fn dictate(
        &self,
        pcm: Vec<u8>,
        sample_rate: u32,
        keys: Keys,
        config: DictationConfig,
        field: Option<FieldText>,
    ) -> Result<Dictation, DictationError> {
        let offline = self.offline(&config.offline_dir);
        if !keys.any() && offline.is_none() {
            return Err(failed("E:no_key", "no API key"));
        }
        let samples: Vec<f32> =
            pcm.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / i16::MAX as f32).collect();
        let clip = AudioClip::from_capture_trimmed(&samples, 1, sample_rate)?
            .ok_or_else(|| failed("E:silence", format!("no voice in {} ms of sound", samples.len() as u64 * 1000 / sample_rate.max(1) as u64)))?;
        let surrounding = field
            .map(|f| Surrounding::new(&f.before, &f.after, BEFORE_CHARS, AFTER_CHARS))
            .filter(|s| !s.is_empty());
        let settings = DictationSettings {
            style: Style::parse(&config.style).unwrap_or(Style::Formal),
            level: Level::parse(&config.level).unwrap_or(Level::Clean),
            language: (config.language != "auto" && !config.language.is_empty()).then(|| config.language.clone()),
            dictionary: Dictionary::parse(&config.dictionary),
            context: Context::parse(&config.category),
            surrounding: surrounding.clone(),
            rewrite_sentence: false,
            instructions: config.instructions.chars().take(600).collect(),
            voice_commands: config.voice_commands,
        };
        let pipelines = self.pipelines(&keys);
        if pipelines.is_empty() && offline.is_none() {
            return Err(failed("E:no_engine", "no engine for these keys"));
        }
        let start = Instant::now();
        let mut last = failed("E:no_key", "no engine answered");
        // Engines that failed before one answered: shown with the result.
        let mut earlier = Vec::new();
        // Without Internet, the downloaded languages answer straight away.
        let online = config.online || offline.is_none();
        if !online {
            earlier.push("no Internet connection: offline recognition".to_string());
        }
        for p in pipelines.iter().filter(|_| online) {
            match p.run(&clip, &settings).await {
                Ok(r) if r.final_text.trim().is_empty() => {
                    return Err(failed("E:silence", format!("{} heard nothing in {} ms", p.name(), clip.duration_ms)))
                }
                Ok(r) => return Ok(dictation(r, p.name(), &clip, &surrounding, earlier, start)),
                Err(e) => {
                    earlier.push(format!("{} failed: {e}", p.name()));
                    last = e.into();
                }
            }
        }
        if let Some(p) = offline {
            match p.run(&clip, &settings).await {
                Ok(r) if r.final_text.trim().is_empty() => {
                    return Err(failed("E:silence", format!("{} heard nothing in {} ms", p.name(), clip.duration_ms)))
                }
                Ok(r) => return Ok(dictation(r, p.name(), &clip, &surrounding, earlier, start)),
                Err(e) => {
                    earlier.push(format!("{} failed: {e}", p.name()));
                    if online {
                        last = e.into();
                    }
                }
            }
        }
        Err(last)
    }
}

/// A correction of text already written, to apply in the field.
#[derive(uniffi::Record)]
pub struct Correction {
    /// The text the correction replaces: the selection, or else the
    /// sentence around the cursor, `left` (UTF-16 units before the cursor)
    /// plus `right` (after it).
    pub selection: bool,
    pub left: u32,
    pub right: u32,
    pub old: String,
    pub new: String,
    /// Each change, as "old → new", for the user.
    pub changes: Vec<String>,
    /// The model that answered, and what it consumed.
    pub provider: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
}

const MISTRAL_CORRECT_MODEL: &str = "mistral-small-latest";
/// A longer selection is refused, as on Windows.
const MAX_SELECTION: usize = 4000;

#[uniffi::export(async_runtime = "tokio")]
impl Engine {
    /// Proofreads the selection, or else the sentence at the cursor (or the
    /// one just before it), as the correction shortcut of the Windows app.
    /// `None` when there is no mistake. Fails with E:no_text when there is
    /// nothing to correct, E:correct_refused when the answer changes too much.
    pub async fn correct(
        &self,
        keys: Keys,
        language: String,
        dictionary: String,
        instructions: String,
        field: FieldText,
        selected: String,
    ) -> Result<Option<Correction>, DictationError> {
        use voice_core::sentence::{Sentence, changes};
        let selection = !selected.trim().is_empty();
        let sentence = if selection {
            if selected.chars().count() > MAX_SELECTION {
                return Err(failed("E:no_text", "selection too long"));
            }
            Sentence { left: selected, right: String::new(), before: field.before, after: field.after }
        } else {
            let around = Surrounding::new(&field.before, &field.after, BEFORE_CHARS, AFTER_CHARS);
            Sentence::find(&around)
                .or_else(|| Sentence::previous(&around))
                .ok_or_else(|| failed("E:no_text", "no sentence at the cursor"))?
        };
        let mut models: Vec<Arc<dyn ChatModel>> = Vec::new();
        if !keys.mistral.is_empty() {
            models.push(Arc::new(OpenAiChat::mistral(keys.mistral.clone(), MISTRAL_CORRECT_MODEL)));
        }
        if !keys.gemini.is_empty() {
            models.push(Arc::new(Gemini::new(keys.gemini.clone(), GEMINI_MODEL, Some("minimal".into()))));
        }
        if models.is_empty() {
            return Err(failed("E:no_key", "no model to correct with"));
        }
        let language = (language != "auto" && !language.is_empty()).then_some(language);
        let dictionary = Dictionary::parse(&dictionary);
        let instructions: String = instructions.chars().take(600).collect();
        let old = sentence.old();
        let system = voice_core::prompt::correct_system(language.as_deref(), &dictionary.vocabulary(), &instructions);
        let user = voice_core::prompt::correct_user(old.trim());
        let mut last = failed("E:no_key", "no model answered");
        let mut answer = None;
        for m in &models {
            match m.complete(&system, &user).await {
                Ok(out) => {
                    let provider = if m.name().starts_with("Mistral") { "mistral-small" } else { "gemini" };
                    answer = Some((voice_core::prompt::clean_model_output(&out.text), provider, out.usage));
                    break;
                }
                Err(e) => last = e.into(),
            }
        }
        let (answer, provider, usage) = answer.ok_or(last)?;
        // The spaces around the text stay as they are in the field.
        let lead = &old[..old.len() - old.trim_start().len()];
        let trail = &old[old.trim_end().len()..];
        let new = format!("{lead}{}{trail}", answer.trim());
        if new == old {
            return Ok(None);
        }
        if !sentence.proofread_ok(&new) {
            return Err(failed("E:correct_refused", "the answer changes too much"));
        }
        let found = changes(&old, &new);
        if found.is_empty() {
            return Ok(None);
        }
        let utf16 = |t: &str| t.encode_utf16().count() as u32;
        Ok(Some(Correction {
            selection,
            left: utf16(&sentence.left),
            right: utf16(&sentence.right),
            changes: found
                .iter()
                .map(|c| format!("{} → {}", c.old.trim(), c.new.trim()))
                .collect(),
            old,
            new,
            provider: provider.into(),
            input_tokens: usage.input_tokens,
            output_tokens: usage.output_tokens,
        }))
    }
}

/// The text a spoken instruction ("plus court", "traduis en anglais") gave.
#[derive(uniffi::Record)]
pub struct Transformed {
    /// To put in place of the old text; its spaces around are those of the old text.
    pub text: String,
    /// The model that answered, and what it consumed.
    pub provider: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
}

#[uniffi::export(async_runtime = "tokio")]
impl Engine {
    /// Applies the spoken instruction `raw` to `text` (the selection, or the
    /// last dictation), as on Windows. Fails with E:no_text when `raw` is not
    /// an instruction or `text` is empty.
    pub async fn transform(
        &self,
        keys: Keys,
        raw: String,
        text: String,
        dictionary: String,
    ) -> Result<Transformed, DictationError> {
        let instruction = voice_core::instructions::instruction(&raw)
            .ok_or_else(|| failed("E:no_text", "not an instruction"))?;
        if text.trim().is_empty() || text.chars().count() > MAX_SELECTION {
            return Err(failed("E:no_text", "nothing to transform"));
        }
        let mut models: Vec<Arc<dyn ChatModel>> = Vec::new();
        if !keys.mistral.is_empty() {
            models.push(Arc::new(OpenAiChat::mistral(keys.mistral.clone(), MISTRAL_CHAT_MODEL)));
        }
        if !keys.gemini.is_empty() {
            models.push(Arc::new(Gemini::new(keys.gemini.clone(), GEMINI_MODEL, Some("minimal".into()))));
        }
        if models.is_empty() {
            return Err(failed("E:no_key", "no model to rewrite with"));
        }
        let vocabulary = Dictionary::parse(&dictionary).vocabulary();
        let system = voice_core::instructions::transform_system(&instruction, &vocabulary);
        let user = voice_core::instructions::transform_user(text.trim());
        let mut last = failed("E:no_key", "no model answered");
        for m in &models {
            match m.complete(&system, &user).await {
                Ok(out) => {
                    let answer = voice_core::prompt::clean_model_output(&out.text);
                    if answer.trim().is_empty() {
                        last = failed("E:service", "empty answer");
                        continue;
                    }
                    let lead = &text[..text.len() - text.trim_start().len()];
                    let trail = &text[text.trim_end().len()..];
                    let provider = if m.name().starts_with("Mistral") { "mistral" } else { "gemini" };
                    return Ok(Transformed {
                        text: format!("{lead}{}{trail}", answer.trim()),
                        provider: provider.into(),
                        input_tokens: out.usage.input_tokens,
                        output_tokens: out.usage.output_tokens,
                    });
                }
                Err(e) => last = e.into(),
            }
        }
        Err(last)
    }
}

/// Whether the whole dictation is a spoken instruction that rewrites text
/// already written ("plus court", "en liste à puces", "traduis en anglais").
/// What the keyboard proposes for the text before the cursor.
#[derive(uniffi::Record)]
pub struct WordSuggestions {
    /// The word being typed (empty: the next word is proposed).
    pub typed: String,
    /// The best first; never the typed word itself.
    pub words: Vec<String>,
    /// What the next space writes instead of a sure typo.
    pub correction: Option<String>,
}

/// A word of a text, placed in UTF-16 units as in Kotlin.
#[derive(uniffi::Record)]
pub struct CheckedWord {
    pub start: u32,
    pub length: u32,
    /// What was meant, the best first; empty when the word is right.
    pub instead: Vec<String>,
}

/// The suggestions of the keyboard, computed on the phone.
#[derive(uniffi::Object)]
pub struct WordEngine(std::sync::RwLock<suggest::Suggester>);

#[uniffi::export]
impl WordEngine {
    /// `dictionaries`: the contents of the .dict files; `rows`: the rows of letters.
    #[uniffi::constructor]
    pub fn new(dictionaries: Vec<Vec<u8>>, rows: Vec<String>) -> Arc<Self> {
        Arc::new(Self(std::sync::RwLock::new(suggest::Suggester::new(&dictionaries, &rows))))
    }

    pub fn set_rows(&self, rows: Vec<String>) {
        self.0.write().unwrap().set_rows(&rows);
    }

    /// The words of the user's own dictionary.
    pub fn set_personal(&self, words: Vec<String>) {
        self.0.write().unwrap().set_personal(&words);
    }

    pub fn suggest(&self, before: String) -> WordSuggestions {
        let s = self.0.read().unwrap().suggest(&before);
        WordSuggestions { typed: s.typed, words: s.words, correction: s.correction }
    }

    /// Reads a text for the spell checker of Android.
    pub fn check(&self, text: String) -> Vec<CheckedWord> {
        let words = self.0.read().unwrap().check(&text);
        words.into_iter().map(|w| CheckedWord { start: w.start, length: w.length, instead: w.instead }).collect()
    }

    /// A word was written after `before`: 1 typed, 2 chosen in the bar, -1 taken back.
    pub fn learn(&self, before: String, word: String, weight: f32, today: u32) {
        self.0.write().unwrap().learn(&before, &word, weight, today);
        // The long part leaves the suggestions available.
        let words = self.0.read().unwrap().personal_words();
        self.0.write().unwrap().set_personal_words(words);
    }

    /// The user put back what they had typed: never fixed again.
    pub fn refuse(&self, typed: String) {
        self.0.write().unwrap().refuse(&typed);
    }

    /// The user chose another word instead: it may be fixed again.
    pub fn accept(&self, typed: String) {
        self.0.write().unwrap().accept(&typed);
    }

    pub fn load_habits(&self, text: String, today: u32) {
        self.0.write().unwrap().load_habits(&text, today);
    }

    pub fn save_habits(&self) -> String {
        self.0.read().unwrap().save_habits()
    }
}

/// A language for offline dictation (Settings).
#[derive(uniffi::Record)]
pub struct OfflineLanguage {
    pub lang: String,
    pub installed: bool,
    /// Bytes to download (0 once installed).
    pub size: u64,
    /// The other languages in the same file.
    pub shared: Vec<String>,
}

/// The languages that can be downloaded into `dir`, and those already there.
#[uniffi::export]
pub fn offline_languages(dir: String) -> Vec<OfflineLanguage> {
    let dir = std::path::Path::new(&dir);
    let installed = offline::installed_languages(dir);
    offline::PACKS
        .iter()
        .flat_map(|p| p.languages.iter().map(move |l| (p, *l)))
        .map(|(p, l)| OfflineLanguage {
            lang: l.to_string(),
            installed: installed.iter().any(|i| i == l),
            size: offline::download_size(dir, l),
            shared: p.languages.iter().filter(|o| **o != l).map(|o| o.to_string()).collect(),
        })
        .collect()
}

/// Told how far a download is.
#[uniffi::export(with_foreign)]
pub trait DownloadProgress: Send + Sync {
    fn progress(&self, done: u64, total: u64);
}

/// Downloads a language into `dir` (checked, then unpacked).
#[uniffi::export(async_runtime = "tokio")]
pub async fn offline_download(dir: String, lang: String, progress: Arc<dyn DownloadProgress>) -> Result<(), DictationError> {
    offline::download(std::path::Path::new(&dir), &lang, move |done, total| progress.progress(done, total)).await?;
    Ok(())
}

#[uniffi::export]
impl Engine {
    /// Deletes a downloaded language (and those in the same file).
    pub fn offline_remove(&self, dir: String, lang: String) -> Result<(), DictationError> {
        if let Some((_, l)) = self.local.lock().unwrap().as_ref() {
            l.unload();
        }
        offline::remove(std::path::Path::new(&dir), &lang)?;
        Ok(())
    }
}

#[uniffi::export]
pub fn is_spoken_instruction(raw: String) -> bool {
    voice_core::instructions::instruction(&raw).is_some()
}

/// The names the user fixed by hand in the last dictation (`pasted`), still
/// at the end of the field's text before the cursor (`before`); words already
/// in the dictionary are left out. At most 3.
#[uniffi::export]
pub fn corrected_names(pasted: String, before: String, dictionary: String) -> Vec<String> {
    let known = Dictionary::parse(&dictionary).vocabulary();
    voice_core::learn::corrected_names(&pasted, &before, &known)
}

/// Checks a Mistral or Gemini key; returns it cleaned of what was pasted
/// around it (spaces, quotes, `NAME=`). Fails with E:bad_key when refused.
#[uniffi::export(async_runtime = "tokio")]
pub async fn check_key(provider: String, key: String) -> Result<String, DictationError> {
    let key = voice_core::providers::clean_key(&key);
    voice_core::providers::verify_key(&provider, &key).await?;
    Ok(key)
}

/// Accepts a key pasted with extras: spaces, quotes, or a `NAME=` prefix.
// --- Sync -------------------------------------------------------------------
// The phone joins the folder the Windows app made: same passphrase, same
// encryption. Files are reached by the app (Google Drive); only the
// cryptography is here, shared with Windows.

/// The key of the sync folder, from its `meta.json` and the passphrase.
#[uniffi::export]
pub fn sync_join(meta_json: Vec<u8>, passphrase: String) -> Result<Vec<u8>, DictationError> {
    stm_sync::join(&meta_json, &passphrase).map(|k| k.to_vec()).map_err(|e| failed(&e, "sync join"))
}

/// A device file, opened: the JSON snapshot of the device that wrote it.
#[uniffi::export]
pub fn sync_open(key: Vec<u8>, data: Vec<u8>) -> Result<String, DictationError> {
    let key: [u8; 32] = key.try_into().map_err(|_| failed("E:sync_key", "bad key"))?;
    let plain = stm_sync::decrypt(&key, &data).map_err(|e| failed(&e, "sync open"))?;
    String::from_utf8(plain).map_err(|_| failed("E:decrypt", "not text"))
}

/// This device's snapshot, sealed for the folder.
#[uniffi::export]
pub fn sync_seal(key: Vec<u8>, json: String) -> Result<Vec<u8>, DictationError> {
    let key: [u8; 32] = key.try_into().map_err(|_| failed("E:sync_key", "bad key"))?;
    stm_sync::encrypt(&key, json.as_bytes()).map_err(|e| failed(&e, "sync seal"))
}

// --- WinPaste ---------------------------------------------------------------

/// The key of a WinPaste sync folder, from its `meta.json` and the passphrase.
#[uniffi::export]
pub fn clips_join(meta_json: Vec<u8>, passphrase: String) -> Result<Vec<u8>, DictationError> {
    stm_sync::clips::join(&meta_json, &passphrase).map(|k| k.to_vec()).map_err(|e| failed(&e, "clips join"))
}

/// What waits on the phone for a computer; see `stm_sync::clips`.
#[derive(uniffi::Record)]
pub struct ClipOutbox {
    pub kept: Vec<u8>,
    pub send: Vec<u8>,
    pub mark: String,
    pub changes: bool,
}

/// What can be done to a text from the phone.
#[derive(uniffi::Enum)]
pub enum ClipAction {
    Copy,
    Pin { on: bool },
    File { folder: Option<String> },
    Edit { title: String, text: Option<String> },
    Delete,
    Restore,
}

fn clips_key(key: Vec<u8>) -> Result<[u8; 32], DictationError> {
    key.try_into().map_err(|_| failed("E:sync_key", "bad key"))
}

/// A text was copied on the phone. `own`: what waits, empty the first time; `files`: those of the computers.
#[uniffi::export]
pub fn clips_copied(key: Vec<u8>, own: Vec<u8>, files: Vec<Vec<u8>>, text: String, now: i64) -> Result<Vec<u8>, DictationError> {
    stm_sync::clips::copied(&clips_key(key)?, &own, &files, &text, now).map_err(|e| failed(&e, "clips copied"))
}

#[uniffi::export]
pub fn clips_act(key: Vec<u8>, own: Vec<u8>, files: Vec<Vec<u8>>, id: String, action: ClipAction, now: i64) -> Result<Vec<u8>, DictationError> {
    use stm_sync::clips::Action;
    let action = match action {
        ClipAction::Copy => Action::Copy,
        ClipAction::Pin { on } => Action::Pin(on),
        ClipAction::File { folder } => Action::File(folder),
        ClipAction::Edit { title, text } => Action::Edit(title, text),
        ClipAction::Delete => Action::Delete,
        ClipAction::Restore => Action::Restore,
    };
    stm_sync::clips::act(&clips_key(key)?, &own, &files, &id, action, now).map_err(|e| failed(&e, "clips act"))
}

/// The PNG in a sealed file of `blobs`.
#[uniffi::export]
pub fn clips_image(key: Vec<u8>, sealed: Vec<u8>) -> Result<Vec<u8>, DictationError> {
    stm_sync::decrypt(&clips_key(key)?, &sealed).map_err(|e| failed(&e, "clips image"))
}

/// What to keep and what to send, given the files of the computers.
#[uniffi::export]
pub fn clips_outbox(key: Vec<u8>, own: Vec<u8>, device: String, files: Vec<Vec<u8>>, now: i64) -> Result<ClipOutbox, DictationError> {
    let o = stm_sync::clips::outbox(&clips_key(key)?, &own, &device, &files, now).map_err(|e| failed(&e, "clips outbox"))?;
    Ok(ClipOutbox { kept: o.kept, send: o.send, mark: o.mark, changes: o.changes })
}

/// A text of the history: its beginning only, for the list.
#[derive(uniffi::Record)]
pub struct ClipLine {
    pub id: String,
    pub title: String,
    pub start: String,
    pub pinned: bool,
    pub filed: bool,
    /// With a formatting, which is lost if the text is changed here.
    pub rich: bool,
    /// The name of its sealed file in `blobs`, if it is an image, and its size in words.
    pub image: Option<String>,
    pub size: String,
}

#[derive(uniffi::Record)]
pub struct ClipFolder {
    pub id: String,
    pub name: String,
    /// Inside the one before it.
    pub inside: bool,
}

/// The clipboard history of WinPaste, opened and merged, in memory only.
#[derive(uniffi::Object)]
pub struct ClipBook(stm_sync::clips::Clips);

fn clip_line(c: &stm_sync::clips::Clip) -> ClipLine {
    ClipLine { id: c.id.clone(), title: c.title.clone(), start: c.text.trim().chars().take(200).collect(), pinned: c.pinned, filed: c.filed(), rich: c.rich, image: c.image.clone(), size: c.size.clone() }
}

#[uniffi::export]
impl ClipBook {
    /// `files`: the sealed `.wps` files, as they are in the folder; `own`: what waits on the phone.
    #[uniffi::constructor]
    pub fn new(key: Vec<u8>, files: Vec<Vec<u8>>, own: Vec<u8>) -> Result<Arc<Self>, DictationError> {
        stm_sync::clips::Clips::open(&clips_key(key)?, &files, &own).map(|c| Arc::new(Self(c))).map_err(|e| failed(&e, "clips open"))
    }

    pub fn count(&self) -> u32 {
        self.0.len() as u32
    }

    /// Those holding a text.
    pub fn folders(&self) -> Vec<ClipFolder> {
        self.0.folders().iter().map(|f| ClipFolder { id: f.id.clone(), name: f.name.clone(), inside: false }).collect()
    }

    pub fn all_folders(&self) -> Vec<ClipFolder> {
        self.0.all_folders().into_iter().map(|(id, name, inside)| ClipFolder { id: id.into(), name: name.into(), inside }).collect()
    }

    /// `scope`: "recent", "pinned" or "folder:<id>".
    pub fn list(&self, query: String, scope: String, limit: u32) -> Vec<ClipLine> {
        use stm_sync::clips::Scope;
        let scope = match scope.as_str() {
            "pinned" => Scope::Pinned,
            s => s.strip_prefix("folder:").map_or(Scope::Recent, Scope::Folder),
        };
        self.0.list(&query, scope, limit as usize).into_iter().map(clip_line).collect()
    }

    pub fn get(&self, id: String) -> Option<ClipLine> {
        self.0.get(&id).map(clip_line)
    }

    pub fn text(&self, id: String) -> Option<String> {
        self.0.get(&id).map(|c| c.text.clone())
    }
}

/// The dictated text with the spaces that join it to the field's text, as
/// on Windows: "phrase." + "Next" gives " Next".
#[uniffi::export]
pub fn spaced(before: String, after: String, text: String) -> String {
    let s = Surrounding { before, after };
    let (b, a) = s.spacing(&text);
    format!("{b}{text}{a}")
}

#[uniffi::export]
pub fn clean_key(key: String) -> String {
    voice_core::providers::clean_key(&key)
}

/// The region an Azure Speech key belongs to.
#[uniffi::export(async_runtime = "tokio")]
pub async fn find_azure_region(key: String) -> Result<String, DictationError> {
    Ok(azure_speech::find_region(key.trim()).await?.to_string())
}

/// Apps whose fields are never read: password managers.
const NO_FIELD_TEXT: [&str; 9] = [
    "com.agilebits.onepassword",
    "com.x8bit.bitwarden",
    "keepass2android.keepass2android",
    "com.kunzisoft.keepass.libre",
    "com.dashlane",
    "com.lastpass.lpandroid",
    "com.callpod.android_apps.keeper",
    "com.nordpass.android.app.password.manager",
    "proton.android.pass",
];

/// Whether the text of this app's fields may be read (when the user allows it).
#[uniffi::export]
pub fn field_text_allowed(package: String) -> bool {
    !NO_FIELD_TEXT.contains(&package.as_str())
}

/// "undo" or "send" when the whole dictation is that action ("efface ça", "envoie").
#[uniffi::export]
pub fn spoken_action(raw: String) -> Option<String> {
    voice_core::commands::action(&raw).map(str::to_string)
}

/// The kind of app, from its Android package name.
#[uniffi::export]
pub fn category_of_package(package: String) -> String {
    category_of(&package).to_string()
}

fn category_of(p: &str) -> &'static str {
    let any = |names: &[&str]| names.iter().any(|n| p == *n || p.starts_with(&format!("{n}.")));
    if any(&[
        "com.google.android.gm",
        "com.microsoft.office.outlook",
        "ch.protonmail.android",
        "me.proton.android.mail",
        "com.yahoo.mobile.client.android.mail",
        "com.samsung.android.email.provider",
        "com.fsck.k9",
        "net.thunderbird.android",
        "com.readdle.spark",
    ]) {
        "email"
    } else if any(&[
        "com.whatsapp",
        "org.telegram.messenger",
        "org.thoughtcrime.securesms",
        "com.facebook.orca",
        "com.slack",
        "com.discord",
        "com.microsoft.teams",
        "com.google.android.apps.messaging",
        "com.samsung.android.messaging",
        "com.linkedin.android",
        "im.vector.app",
        "com.google.android.apps.dynamite",
    ]) {
        "messaging"
    } else if any(&[
        "com.openai.chatgpt",
        "com.anthropic.claude",
        "com.google.android.apps.bard",
        "ai.perplexity.app.android",
        "ai.mistral.chat",
        "com.microsoft.copilot",
    ]) {
        "ai"
    } else if any(&[
        "com.google.android.apps.docs",
        "com.google.android.keep",
        "com.microsoft.office.word",
        "com.microsoft.office.onenote",
        "com.microsoft.office.officehubrow",
        "md.obsidian",
        "notion.id",
        "com.evernote",
        "com.samsung.android.app.notes",
    ]) {
        "document"
    } else {
        "other"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories() {
        assert_eq!(category_of_package("com.google.android.gm".into()), "email");
        assert_eq!(category_of_package("com.whatsapp.w4b".into()), "messaging");
        assert_eq!(category_of_package("com.whatsappx".into()), "other");
        assert_eq!(category_of_package("com.google.android.apps.docs.editors.docs".into()), "document");
    }

    #[test]
    fn instructions_and_names_for_the_phone() {
        assert!(is_spoken_instruction("Plus court.".into()));
        assert!(is_spoken_instruction("Transforme ça en liste à puces".into()));
        assert!(!is_spoken_instruction("J'ai fait une liste de courses hier.".into()));
        let dictionary = "Speaking To Me\nma signature => Tristan\\nSpeaking To Me".to_string();
        assert_eq!(
            corrected_names(" Je travaille avec Ervouet.".into(), "Bonjour. Je travaille avec Hervouet.".into(), dictionary.clone()),
            vec!["Hervouet".to_string()]
        );
        // Already in the dictionary: not offered again.
        assert!(corrected_names(" Merci speaking to me.".into(), "Merci Speaking To Me.".into(), dictionary).is_empty());
    }

    #[test]
    fn signature_changes_with_the_key() {
        let a = Keys { mistral: "abc".into(), gemini: String::new(), azure: vec![] };
        let b = Keys { mistral: "abd".into(), ..a.clone() };
        assert_ne!(a.signature(), b.signature());
    }
}
