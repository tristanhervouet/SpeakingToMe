//! The dictation loop: hotkey → recording → providers → paste.
//!
//! Two ways to dictate:
//! - hold the trigger key while speaking (push-to-talk);
//! - double-tap it (or click the floating button) for hands-free dictation,
//!   then tap it again (or click) to finish. Escape cancels at any time.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use voice_core::audio::{self, AudioClip};
use voice_core::pipeline::{DictationSettings, Pipeline};
use voice_core::prompt::{self, Context, Level, Style, Surrounding};
use voice_core::providers::ChatModel;
use voice_core::providers::azure_speech::{MAI_MODEL, MaiTranscriber};
use voice_core::sentence::Change;
use voice_core::providers::gemini::Gemini;
use voice_core::providers::openai_compat::{OpenAiChat, OpenAiTranscriber};

use crate::audio::Recorder;
use crate::context::{self, ActiveApp};
use crate::hotkey::{self, HotkeyEvent};
use crate::secrets::Keys;
use crate::settings::Settings;
use crate::db;
use crate::{AppState, caret, insert, pill};

/// Two short taps closer than this start hands-free dictation.
const DOUBLE_TAP: Duration = Duration::from_millis(400);
/// A forgotten hands-free dictation stops by itself.
const MAX_RECORDING: Duration = Duration::from_secs(60);

/// Text read on each side of the cursor (about 500 tokens in all).
const BEFORE_CHARS: usize = 1500;
const AFTER_CHARS: usize = 300;
/// Earlier dictations into the same window stand in for a field that cannot be read.
const RECENT_FOR: Duration = Duration::from_secs(5 * 60);

pub const MISTRAL_STT_MODEL: &str = "voxtral-mini-transcribe-3-1";
pub const MISTRAL_CHAT_MODEL: &str = "mistral-medium-latest";
pub const GEMINI_MODEL: &str = "gemini-flash-latest";
/// Proofreading: as good as Medium on the bench, ten times cheaper.
pub const MISTRAL_CORRECT_MODEL: &str = "mistral-small-latest";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Hold,
    HandsFree,
}

#[derive(Debug, Clone, PartialEq)]
enum Phase {
    Idle,
    Recording {
        id: u64,
        started: Instant,
        mode: Mode,
        /// The microphone could not be opened.
        error: Option<String>,
        /// Hands-free: the trigger was pressed again, finish on its release.
        stop_on_release: bool,
        /// The app the text will go to (None: one of ours, or unknown).
        app: Option<ActiveApp>,
    },
    Processing { id: u64 },
    /// Microphone test from the settings: dictation is ignored.
    Testing,
}

pub struct Engine {
    recorder: Recorder,
    phase: Mutex<Phase>,
    session: AtomicU64,
    /// Session whose result must be thrown away (Escape during processing).
    cancelled: AtomicU64,
    /// End of the last short tap, to detect a double tap.
    last_tap: Mutex<Option<Instant>>,
    /// Built from the API keys and the engine order (its signature first),
    /// reused so HTTP connections stay warm.
    pipelines: Mutex<Option<(String, Arc<Vec<Pipeline>>)>>,
    /// Text around the cursor, read when a recording starts: (session, text).
    /// `None` inside: nothing could be read. Kept in memory only.
    field: Mutex<Option<(u64, Option<FieldText>)>>,
    /// The last dictations into one window, for fields that cannot be read.
    recent: Mutex<Option<Recent>>,
    /// A correction shown in the bubble, waiting to be applied or ignored.
    proposal: Mutex<Option<Proposal>>,
}

/// What the bubble shows: a correction, or names to add to the dictionary.
struct Proposal {
    id: u64,
    kind: Offer,
    target: Option<caret::Target>,
    shown: bool,
}

enum Offer {
    Correction {
        /// The text it was computed on, with the cursor `caret` characters in.
        old: String,
        caret: usize,
        /// The text was selected (the selection is still on while the bubble shows).
        selection: bool,
        changes: Vec<Change>,
    },
    /// Names fixed by hand after a dictation: added only if the user says so.
    Words(Vec<String>),
}

/// What the bubble shows of each change, with a little of the text around it.
#[derive(Serialize, Clone)]
struct ShownChange {
    before: String,
    old: String,
    new: String,
    after: String,
}

/// Up to this many characters of context on each side of a change.
const CONTEXT_CHARS: usize = 28;

fn shown_change(old: &str, c: &Change) -> ShownChange {
    let chars: Vec<char> = old.chars().collect();
    let from = c.start.saturating_sub(CONTEXT_CHARS);
    let mut before: String = chars[from..c.start].iter().collect();
    if from > 0 {
        // Cut on a word: drop the partial word at the start.
        before = match before.find(char::is_whitespace) {
            Some(i) => format!("…{}", before[i..].trim_start()),
            None => format!("…{before}"),
        };
        if c.start > 0 && chars[c.start - 1].is_whitespace() {
            before.push(' ');
        }
    }
    let to = (c.end + CONTEXT_CHARS).min(chars.len());
    let mut after: String = chars[c.end..to].iter().collect();
    if to < chars.len() {
        if let Some(i) = after.rfind(char::is_whitespace) {
            after.truncate(i);
        }
        after.push('…');
    }
    ShownChange { before, old: c.old.clone(), new: c.new.clone(), after }
}

#[derive(Debug, Clone)]
struct FieldText {
    surrounding: Surrounding,
    /// Read from the field itself (else rebuilt from the last dictations,
    /// and the exact spacing around the cursor is unknown).
    from_field: bool,
}

struct Recent {
    window: isize,
    at: Instant,
    text: String,
}

#[derive(Serialize, Clone)]
pub struct StateEvent {
    /// idle | listening | handsfree | processing | error
    pub state: &'static str,
    /// Error code, or a note such as `mic_fallback`.
    pub message: String,
}

#[derive(Serialize, Clone)]
pub struct ResultEvent {
    /// Id in the history, if it is kept.
    pub id: Option<String>,
    pub app: Option<String>,
    pub category: String,
    pub text: String,
    pub raw: String,
    pub language: Option<String>,
    pub audio_ms: u64,
    pub total_ms: u64,
    pub pipeline: String,
}

impl Engine {
    pub fn new() -> Self {
        Self {
            recorder: Recorder::spawn(),
            phase: Mutex::new(Phase::Idle),
            session: AtomicU64::new(0),
            cancelled: AtomicU64::new(0),
            last_tap: Mutex::new(None),
            pipelines: Mutex::new(None),
            field: Mutex::new(None),
            recent: Mutex::new(None),
            proposal: Mutex::new(None),
        }
    }

    /// Reads the text around the cursor for session `id` (call it off the UI thread).
    fn read_field(&self, id: u64, app: &ActiveApp) {
        let t = Instant::now();
        let read = caret::text_around(BEFORE_CHARS as i32 + 50, AFTER_CHARS as i32 + 50).map(|(before, after)| {
            FieldText { surrounding: Surrounding::new(&before, &after, BEFORE_CHARS, AFTER_CHARS), from_field: true }
        });
        let text = read.or_else(|| {
            let recent = self.recent.lock().unwrap();
            let r = recent.as_ref().filter(|r| r.window == app.window && r.at.elapsed() < RECENT_FOR)?;
            Some(FieldText { surrounding: Surrounding::new(&r.text, "", BEFORE_CHARS, 0), from_field: false })
        });
        // Sizes only: the text itself is never logged.
        crate::log!(
            "field text in {} ms: {}",
            t.elapsed().as_millis(),
            match &text {
                Some(f) => format!(
                    "{} chars before, {} after{}",
                    f.surrounding.before.chars().count(),
                    f.surrounding.after.chars().count(),
                    if f.from_field { "" } else { " (from the last dictations)" }
                ),
                None => "none".into(),
            }
        );
        *self.field.lock().unwrap() = Some((id, text));
    }

    /// The text read for session `id`, waiting a little if it is still being read.
    fn take_field(&self, id: u64) -> Option<FieldText> {
        let deadline = Instant::now() + Duration::from_millis(500);
        loop {
            {
                let mut field = self.field.lock().unwrap();
                match field.take() {
                    Some((i, text)) if i == id => return text,
                    Some(other) if other.0 > id => {
                        *field = Some(other);
                        return None;
                    }
                    _ => {}
                }
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Remembers a dictation pasted into `window`, for the next one.
    fn remember(&self, window: isize, text: &str) {
        let mut recent = self.recent.lock().unwrap();
        let fresh = recent.as_ref().is_some_and(|r| r.window == window && r.at.elapsed() < RECENT_FOR);
        let mut all = if fresh { recent.take().map(|r| r.text).unwrap_or_default() } else { String::new() };
        if !all.is_empty() {
            all.push(' ');
        }
        all.push_str(text);
        let cut = all.char_indices().rev().nth(BEFORE_CHARS).map_or(0, |(i, _)| i);
        *recent = Some(Recent { window, at: Instant::now(), text: all[cut..].to_string() });
    }

    /// Call after the API keys change.
    pub fn reset_pipelines(&self) {
        *self.pipelines.lock().unwrap() = None;
    }

    fn pipelines(&self, keys: &Keys, settings: &Settings) -> Arc<Vec<Pipeline>> {
        let (stt, rewrite) = (settings.stt_engines(), settings.rewrite_engines());
        let signature = format!("{stt:?}{rewrite:?}");
        let mut cache = self.pipelines.lock().unwrap();
        match cache.as_ref() {
            Some((s, p)) if *s == signature => p.clone(),
            _ => {
                let p = Arc::new(build_pipelines(keys, &stt, &rewrite));
                crate::log!("pipelines: {:?}", p.iter().map(Pipeline::name).collect::<Vec<_>>());
                *cache = Some((signature, p.clone()));
                p
            }
        }
    }

    fn set_phase(&self, p: Phase) {
        let mut phase = self.phase.lock().unwrap();
        let was = matches!(*phase, Phase::Recording { .. });
        let is = matches!(p, Phase::Recording { .. });
        let hands_free = matches!(p, Phase::Recording { mode: Mode::HandsFree, .. });
        *phase = p;
        // Music and other sounds go quiet while dictating: at once for
        // hands-free, once the hold time is reached for a held key (see
        // watch_recording), so a short press of the key changes nothing.
        if hands_free {
            crate::media::quiet();
        } else if was && !is {
            crate::media::restore();
        }
    }

    fn phase(&self) -> Phase {
        self.phase.lock().unwrap().clone()
    }

    pub fn mic_test_start(&self, app: &AppHandle, microphone: &str) -> Result<String, String> {
        {
            let mut phase = self.phase.lock().unwrap();
            if !matches!(*phase, Phase::Idle | Phase::Testing) {
                return Err("E:busy".into());
            }
            *phase = Phase::Testing;
        }
        let used = self.recorder.start(microphone).inspect_err(|_| self.set_phase(Phase::Idle))?;
        let app = app.clone();
        std::thread::spawn(move || {
            let st = app.state::<Arc<AppState>>();
            while st.engine.phase() == Phase::Testing {
                let _ = app.emit("mic-level", st.engine.recorder.level());
                std::thread::sleep(Duration::from_millis(60));
            }
            let _ = app.emit("mic-level", 0.0f32);
        });
        Ok(used)
    }

    pub fn mic_test_stop(&self) {
        let mut phase = self.phase.lock().unwrap();
        if *phase == Phase::Testing {
            self.recorder.stop();
            *phase = Phase::Idle;
        }
    }
}

/// One pipeline per speech engine, in the user's order; each tries the
/// rewrite models in the user's order. Engines without a key are skipped.
fn build_pipelines(keys: &Keys, stt: &[&str], rewrite: &[&str]) -> Vec<Pipeline> {
    let gemini = (!keys.gemini.is_empty())
        .then(|| Arc::new(Gemini::new(keys.gemini.clone(), GEMINI_MODEL, Some("minimal".into()))));
    let rewriters: Vec<Arc<dyn ChatModel>> = rewrite
        .iter()
        .filter_map(|e| -> Option<Arc<dyn ChatModel>> {
            match *e {
                "mistral" if !keys.mistral.is_empty() => {
                    Some(Arc::new(OpenAiChat::mistral(keys.mistral.clone(), MISTRAL_CHAT_MODEL)))
                }
                "gemini" => gemini.clone().map(|g| g as Arc<dyn ChatModel>),
                _ => None,
            }
        })
        .collect();
    stt.iter()
        .filter_map(|e| match *e {
            "mai" if !keys.azure.is_empty() => Some(Pipeline::TwoStep {
                transcriber: Arc::new(MaiTranscriber::regions(&keys.azure_pairs(), MAI_MODEL)),
                rewriters: rewriters.clone(),
            }),
            "voxtral" if !keys.mistral.is_empty() => Some(Pipeline::TwoStep {
                transcriber: Arc::new(OpenAiTranscriber::mistral(keys.mistral.clone(), MISTRAL_STT_MODEL)),
                rewriters: rewriters.clone(),
            }),
            "gemini" => gemini.clone().map(Pipeline::GeminiOneShot),
            _ => None,
        })
        .collect()
}

/// The category to use for this app: the user's choice, or the detected one.
fn category_for(st: &AppState, app: Option<&ActiveApp>) -> String {
    let Some(app) = app else {
        return "other".into();
    };
    let chosen = db::app_seen(&st.db.lock().unwrap(), &app.exe, app.category, app.is_browser)
        .unwrap_or_else(|_| "auto".into());
    if chosen == "auto" { app.category.to_string() } else { chosen }
}

/// Whether to read the field for this app: the option of its category is on,
/// and it is not a password manager.
fn wants_field_text(st: &AppState, app: &ActiveApp) -> bool {
    if !app.field_text_allowed() || !st.settings.lock().unwrap().styles.values().any(|c| c.use_field_text) {
        return false;
    }
    let category = category_for(st, Some(app));
    st.settings.lock().unwrap().styles.get(&category).is_some_and(|c| c.use_field_text)
}

fn dictation_settings(st: &AppState, category: &str) -> DictationSettings {
    let s = st.settings.lock().unwrap();
    let cs = s.styles.get(category).or_else(|| s.styles.get("other"));
    DictationSettings {
        style: cs.and_then(|c| Style::parse(&c.style)).unwrap_or(Style::Formal),
        level: cs.and_then(|c| Level::parse(&c.level)).unwrap_or(Level::Clean),
        language: (s.dictation_language != "auto").then(|| s.dictation_language.clone()),
        dictionary: st.dictionary.lock().unwrap().clone(),
        context: Context::parse(category),
        // Filled in once the field has been read.
        surrounding: None,
        rewrite_sentence: false,
        instructions: cs.map(|c| c.instructions.clone()).unwrap_or_default(),
        voice_commands: s.voice_commands,
    }
}

/// The last state sent, for a pill page that has just (re)loaded.
static LAST_STATE: Mutex<Option<StateEvent>> = Mutex::new(None);

pub fn current_state() -> StateEvent {
    LAST_STATE.lock().unwrap().clone().unwrap_or(StateEvent { state: "idle", message: String::new() })
}

fn emit_state(app: &AppHandle, state: &'static str, message: impl Into<String>) {
    let event = StateEvent { state, message: message.into() };
    *LAST_STATE.lock().unwrap() = Some(event.clone());
    let _ = app.emit("dictation-state", event);
}

fn go_idle(app: &AppHandle, engine: &Engine) {
    engine.set_phase(Phase::Idle);
    hotkey::set_escape_active(false);
    pill::hide(app);
    emit_state(app, "idle", "");
}

/// Shows an error in the pill for a moment, unless a new dictation starts.
fn show_error(app: &AppHandle, engine: &Engine, message: String) {
    crate::log!("error shown: {message}");
    show_message(app, engine, "error", message);
}

/// Shows a message in the pill for a moment ("error" or "info").
fn show_message(app: &AppHandle, engine: &Engine, state: &'static str, message: String) {
    engine.set_phase(Phase::Idle);
    hotkey::set_escape_active(false);
    let id = engine.session.load(Ordering::Relaxed);
    emit_state(app, state, message);
    pill::show(app);
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(3200));
        let st = app.state::<Arc<AppState>>();
        if st.engine.session.load(Ordering::Relaxed) == id && st.engine.phase() == Phase::Idle {
            pill::hide(&app);
            emit_state(&app, "idle", "");
        }
    });
}

/// The microphone the current recording uses.
static MIC_IN_USE: Mutex<Option<String>> = Mutex::new(None);

/// The microphone being recorded from, if a dictation is under way.
pub fn mic_in_use(engine: &Engine) -> Option<String> {
    matches!(engine.phase(), Phase::Recording { error: None, .. }).then(|| MIC_IN_USE.lock().unwrap().clone()).flatten()
}

/// Goes on with the dictation under way using another microphone; what was
/// already said is kept.
pub fn switch_microphone(app: &AppHandle, engine: &Engine, microphone: &str) {
    let Phase::Recording { mode, error: None, .. } = engine.phase() else {
        return;
    };
    let r = engine.recorder.switch(microphone);
    crate::log!("microphone switched: {r:?}");
    let note = match &r {
        Ok(used) if !microphone.is_empty() && used != microphone => "mic_fallback",
        Ok(_) => "",
        Err(_) => "mic_lost",
    };
    *MIC_IN_USE.lock().unwrap() = r.ok();
    // Still recording: the pill shows the new note.
    if matches!(engine.phase(), Phase::Recording { .. }) {
        emit_state(app, if mode == Mode::HandsFree { "handsfree" } else { "listening" }, note);
    }
}

/// For the log: what was found, without any content.
fn describe(target: &Option<caret::Target>) -> String {
    let size = |r: &Option<windows::Win32::Foundation::RECT>| match r {
        Some(r) => format!("{}x{}", r.right - r.left, r.bottom - r.top),
        None => "-".into(),
    };
    match target {
        Some(t) => format!("field {}, caret {}", size(&t.field), size(&t.caret)),
        None => "not found".into(),
    }
}

fn is_recording(engine: &Engine, id: u64) -> bool {
    matches!(engine.phase(), Phase::Recording { id: i, error: None, .. } if i == id)
}

/// Shows the pill (after a delay for push-to-talk), warms up the providers,
/// feeds the level meter, and stops a forgotten recording.
fn watch_recording(app: &AppHandle, id: u64, delay: Duration, note: &'static str) {
    let app = app.clone();
    std::thread::spawn(move || {
        // Find the input field while the hold time runs.
        let t = Instant::now();
        let target = caret::find();
        crate::log!("input field: {} in {} ms", describe(&target), t.elapsed().as_millis());
        pill::set_target(target);
        let st = app.state::<Arc<AppState>>();
        if let Phase::Recording { app: Some(target_app), .. } = st.engine.phase()
            && wants_field_text(&st, &target_app)
        {
            st.engine.read_field(id, &target_app);
        }
        std::thread::sleep(delay.saturating_sub(t.elapsed()));
        let st = app.state::<Arc<AppState>>();
        let Phase::Recording { mode, error: None, .. } = st.engine.phase() else {
            return;
        };
        if !is_recording(&st.engine, id) {
            return;
        }
        emit_state(&app, if mode == Mode::HandsFree { "handsfree" } else { "listening" }, note);
        pill::show(&app);
        crate::media::quiet();
        // Released in between: the end of the recording may have come first.
        if !is_recording(&st.engine, id) {
            crate::media::restore();
        }
        let keys = st.keys.lock().unwrap().clone();
        if keys.any() {
            let settings = st.settings.lock().unwrap().clone();
            let pipelines = st.engine.pipelines(&keys, &settings);
            tauri::async_runtime::spawn(async move {
                if let Some(p) = pipelines.first() {
                    p.warm().await;
                }
            });
        }
        while is_recording(&st.engine, id) {
            let _ = app.emit("mic-level", st.engine.recorder.level());
            if let Phase::Recording { started, .. } = st.engine.phase() {
                if started.elapsed() > MAX_RECORDING {
                    hotkey::inject(HotkeyEvent::Toggle);
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    });
}

fn start(app: &AppHandle, st: &AppState, mode: Mode) {
    let engine = &st.engine;
    // A new dictation closes the bubble offering names: they are not added.
    let offered = matches!(engine.proposal.lock().unwrap().as_ref(), Some(p) if matches!(p.kind, Offer::Words(_)));
    if offered {
        answer_proposal(app, st, false);
    }
    let microphone = st.settings.lock().unwrap().microphone.clone();
    let t = Instant::now();
    let opened = engine.recorder.start(&microphone);
    *MIC_IN_USE.lock().unwrap() = opened.as_ref().ok().cloned();
    crate::log!("recording started ({mode:?}) in {} ms: {opened:?}", t.elapsed().as_millis());
    let app_info = context::active_app();
    let note = match &opened {
        Ok(used) if !microphone.is_empty() && *used != microphone => "mic_fallback",
        _ => "",
    };
    let id = engine.session.fetch_add(1, Ordering::Relaxed) + 1;
    engine.set_phase(Phase::Recording {
        id,
        started: Instant::now(),
        mode,
        error: opened.err(),
        stop_on_release: false,
        app: app_info,
    });
    hotkey::set_escape_active(true);
    // The pill appears just before the hold time, so quick presses stay invisible.
    let hold = st.settings.lock().unwrap().hold_ms as u64;
    let delay = if mode == Mode::Hold { Duration::from_millis(hold.saturating_sub(40).max(80)) } else { Duration::ZERO };
    watch_recording(app, id, delay, note);
}

fn cancel(app: &AppHandle, engine: &Engine) {
    engine.recorder.stop();
    go_idle(app, engine);
}

/// Stops the recording and sends it to the providers.
fn finish(app: &AppHandle, st: &AppState) {
    let engine = &st.engine;
    let Phase::Recording { id, started, error, app: target, .. } = engine.phase() else {
        return;
    };
    let captured = engine.recorder.stop();
    crate::log!(
        "finished after {} ms, captured {:?}",
        started.elapsed().as_millis(),
        captured.as_ref().map(|c| (c.samples.len(), c.channels, c.rate, audio::peak(&c.samples)))
    );
    if let Some(e) = error {
        return show_error(app, engine, e);
    }
    let keys = st.keys.lock().unwrap().clone();
    // Downloaded languages: dictation works offline, even without a key.
    let local = st.local.available().then(|| st.local.clone());
    if !keys.any() && local.is_none() {
        return show_error(app, engine, "E:no_key".into());
    }
    let Some(c) = captured.filter(|c| !c.samples.is_empty()) else {
        return go_idle(app, engine);
    };
    let clip = match AudioClip::from_capture_trimmed(&c.samples, c.channels, c.rate) {
        Ok(Some(clip)) => clip,
        Ok(None) => return show_error(app, engine, "E:silence".into()),
        Err(e) => return show_error(app, engine, e.code().into()),
    };
    crate::log!("sending {} ms of speech", clip.duration_ms);

    engine.set_phase(Phase::Processing { id });
    emit_state(app, "processing", "");
    let category = category_for(st, target.as_ref());
    crate::log!("category: {category}");
    let mut settings = dictation_settings(st, &category);
    let (wants_field, wants_sentence) = {
        let s = st.settings.lock().unwrap();
        let cs = s.styles.get(&category).filter(|c| c.use_field_text);
        let allowed = target.as_ref().is_some_and(|a| a.field_text_allowed()) && cs.is_some();
        (allowed, allowed && cs.is_some_and(|c| c.rewrite_sentence) && settings.level != Level::Raw)
    };
    let window = target.as_ref().map(|a| a.window);
    let app_name = target.map(|a| a.exe);
    let pipelines = engine.pipelines(&keys, &st.settings.lock().unwrap().clone());
    if pipelines.is_empty() && local.is_none() {
        return show_error(app, engine, "E:no_engine".into());
    }
    // Offline recognition, used without network or when every engine fails.
    // No rewrite model: offline, they could only fail after a wait.
    let fallback = local.map(|l| Pipeline::TwoStep { transcriber: Arc::new(l), rewriters: Vec::new() });
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let start = Instant::now();
        let online = fallback.is_none()
            || tauri::async_runtime::spawn_blocking(crate::offline::is_online).await.unwrap_or(true);
        let field = if wants_field {
            let a = app.clone();
            tauri::async_runtime::spawn_blocking(move || a.state::<Arc<AppState>>().engine.take_field(id))
                .await
                .ok()
                .flatten()
        } else {
            None
        };
        settings.surrounding = field.as_ref().map(|f| f.surrounding.clone());
        // The names fixed by hand in the last dictation, still in this field.
        let learnt = match (&field, window) {
            (Some(f), Some(w)) if f.from_field && app.state::<Arc<AppState>>().settings.lock().unwrap().learn_words => {
                learn_corrections(&app, w, &f.surrounding.before)
            }
            _ => Vec::new(),
        };
        // Rewriting the sentence replaces text in the field: only with text read from it.
        settings.rewrite_sentence = wants_sentence && field.as_ref().is_some_and(|f| f.from_field);
        let mut last_error = "E:no_key";
        let mut outcome = None;
        if !online {
            crate::log!("no Internet connection: offline recognition");
        }
        for (i, p) in pipelines.iter().enumerate().filter(|_| online) {
            match p.run(&clip, &settings).await {
                Ok(r) => {
                    for f in &r.failures {
                        crate::log!("{f}");
                    }
                    crate::log!(
                        "{} ok: stt {} ms, rewrite {} ms, {} chars, usage {:?}",
                        p.name(),
                        r.stt_ms,
                        r.rewrite_ms,
                        r.final_text.chars().count(),
                        r.usage
                    );
                    outcome = Some((r, p.name(), i));
                    break;
                }
                Err(e) => {
                    crate::log!("{} failed: {e}", p.name());
                    last_error = e.code();
                }
            }
        }
        if outcome.is_none()
            && let Some(p) = &fallback
        {
            // Rewriting the field's sentence needs a model: insert at the cursor.
            let mut offline = settings.clone();
            offline.rewrite_sentence = false;
            match p.run(&clip, &offline).await {
                Ok(r) => {
                    crate::log!("{} ok: {} ms, {} chars", p.name(), r.stt_ms, r.final_text.chars().count());
                    outcome = Some((r, p.name(), usize::MAX));
                }
                Err(e) => {
                    crate::log!("{} failed: {e}", p.name());
                    if online {
                        last_error = e.code();
                    }
                }
            }
        }
        let st = app.state::<Arc<AppState>>();
        if st.engine.cancelled.load(Ordering::Relaxed) == id {
            crate::log!("result dropped: cancelled with Escape");
            return;
        }
        let Some((mut r, pipeline, used)) = outcome else {
            return show_error(&app, &st.engine, last_error.into());
        };
        if r.final_text.trim().is_empty() {
            return show_error(&app, &st.engine, "E:silence".into());
        }
        let ours = crate::our_windows(&app);
        // "Efface ça", "envoie", "corrige", said alone: done, not written.
        if let Some(action) = settings.voice_commands.then(|| voice_core::commands::action(&r.raw)).flatten() {
            crate::log!("spoken action: {action}");
            match action {
                "undo" => {
                    let done = tauri::async_runtime::spawn_blocking(move || insert::undo_last(&ours))
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()));
                    *st.engine.recent.lock().unwrap() = None;
                    return match done {
                        Ok(true) => go_idle(&app, &st.engine),
                        Ok(false) => show_message(&app, &st.engine, "info", "I:nothing_to_undo".into()),
                        Err(e) => show_error(&app, &st.engine, e),
                    };
                }
                "send" => {
                    let sent = tauri::async_runtime::spawn_blocking(move || insert::press_enter(&ours))
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()));
                    *st.engine.recent.lock().unwrap() = None;
                    return match sent {
                        Ok(()) => go_idle(&app, &st.engine),
                        Err(e) => show_error(&app, &st.engine, e),
                    };
                }
                _ => {
                    go_idle(&app, &st.engine);
                    return on_correct(&app, &st);
                }
            }
        }
        // "Plus court", "traduis en anglais", said alone: the last dictation or
        // the selection is rewritten, nothing new is written.
        if let Some(instruction) =
            settings.voice_commands.then(|| voice_core::instructions::instruction(&r.raw)).flatten()
        {
            crate::log!("spoken instruction: {instruction:?}");
            *st.engine.recent.lock().unwrap() = None;
            return transform(app.clone(), id, instruction, ours, category.clone()).await;
        }
        // Level 2: the whole sentence came back rewritten; replace what changed in it.
        let mut replaced = false;
        if let Some(sentence) = r.sentence.take() {
            let edit = sentence.edit(&r.final_text);
            if !sentence.keeps_existing(&r.final_text, &r.raw) {
                crate::log!("sentence refused: too different from the field");
            } else if edit.new == edit.old {
                crate::log!("sentence unchanged");
            } else {
                let span = caret::Span {
                    start: edit.start,
                    end: edit.end,
                    old: edit.old,
                    left: sentence.left.clone(),
                    right: sentence.right.clone(),
                };
                let ours = ours.clone();
                replaced = tauri::async_runtime::spawn_blocking(move || insert::replace(&span, &edit.new, &ours))
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
                    .inspect_err(|e| crate::log!("replace: {e}"))
                    .unwrap_or(false);
                crate::log!("sentence replaced: {replaced}");
            }
            if !replaced {
                // Insert the dictation at the cursor instead (level 1).
                settings.rewrite_sentence = false;
                let p = pipelines.get(used).or(fallback.as_ref()).expect("the pipeline used");
                match p.rewrite(&r.raw, &settings).await {
                    Ok((text, provider, usage)) => {
                        r.final_text = text;
                        r.usage.push((provider, usage));
                    }
                    Err(e) => {
                        crate::log!("rewrite again failed: {e}");
                        r.final_text = r.raw.clone();
                    }
                }
            }
        }
        // The field's text is known: add the spaces that join the dictation to it.
        let text = match field.as_ref().filter(|f| f.from_field) {
            Some(f) => {
                let (before, after) = f.surrounding.spacing(&r.final_text);
                format!("{before}{}{after}", r.final_text)
            }
            None => r.final_text.clone(),
        };
        if let Some(w) = window {
            st.engine.remember(w, &r.final_text);
        }
        let pasted = if replaced {
            Ok(())
        } else {
            tauri::async_runtime::spawn_blocking(move || insert::paste(&text, &ours))
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
        };
        crate::log!("paste: {pasted:?}");
        let total_ms = start.elapsed().as_millis() as u64;
        let id = {
            let (keep, days) = st.settings.lock().unwrap().history_days();
            let conn = st.db.lock().unwrap();
            let _ = crate::history::purge(&conn, days);
            crate::history::record(
                &conn,
                &crate::history::NewDictation {
                    app: app_name.as_deref(),
                    category: &category,
                    language: r.language.as_deref(),
                    raw: &r.raw,
                    text: &r.final_text,
                    audio_ms: clip.duration_ms,
                    total_ms,
                    usage: crate::history::Usage::of_all(&r.usage),
                },
                keep,
            )
            .inspect_err(|e| crate::log!("history: {e}"))
            .ok()
            .flatten()
        };
        let _ = app.emit(
            "dictation-result",
            ResultEvent {
                id,
                app: app_name,
                category,
                text: r.final_text,
                raw: r.raw,
                language: r.language,
                audio_ms: clip.duration_ms,
                total_ms,
                pipeline,
            },
        );
        match pasted {
            Ok(()) if !learnt.is_empty() => {
                go_idle(&app, &st.engine);
                offer_words(&app, st.engine.session.load(Ordering::Relaxed), learnt);
            }
            Ok(()) => go_idle(&app, &st.engine),
            Err(e) => show_error(&app, &st.engine, e),
        }
    });
}

fn on_pressed(app: &AppHandle, st: &AppState) {
    match st.engine.phase() {
        Phase::Idle => start(app, st, Mode::Hold),
        Phase::Recording { mode: Mode::HandsFree, error, id, started, app, .. } => {
            st.engine.set_phase(Phase::Recording { id, started, mode: Mode::HandsFree, error, stop_on_release: true, app });
        }
        other => crate::log!("pressed ignored: {other:?}"),
    }
}

fn on_released(app: &AppHandle, st: &AppState, clean: bool) {
    let engine = &st.engine;
    match engine.phase() {
        Phase::Recording { mode: Mode::Hold, started, id, error, app: target, .. } => {
            if !clean {
                *engine.last_tap.lock().unwrap() = None;
                return cancel(app, engine);
            }
            // Holding for less than this is a normal key press, not a dictation.
            let min_hold = Duration::from_millis(st.settings.lock().unwrap().hold_ms as u64);
            if started.elapsed() >= min_hold {
                return finish(app, st);
            }
            // A short tap: the second one of a double tap goes hands-free.
            let hands_free = st.settings.lock().unwrap().hands_free;
            let previous = engine.last_tap.lock().unwrap().take();
            if hands_free && previous.is_some_and(|t| t.elapsed() < DOUBLE_TAP) {
                crate::log!("double tap: hands-free");
                engine.set_phase(Phase::Recording {
                    id,
                    started,
                    mode: Mode::HandsFree,
                    error,
                    stop_on_release: false,
                    app: target,
                });
                emit_state(app, "handsfree", "");
                pill::show(app);
            } else {
                *engine.last_tap.lock().unwrap() = Some(Instant::now());
                cancel(app, engine);
            }
        }
        Phase::Recording { mode: Mode::HandsFree, stop_on_release: true, id, started, error, app: target } => {
            if clean {
                finish(app, st);
            } else {
                // The key was used for a shortcut: keep dictating.
                engine.set_phase(Phase::Recording {
                    id,
                    started,
                    mode: Mode::HandsFree,
                    error,
                    stop_on_release: false,
                    app: target,
                });
            }
        }
        _ => {}
    }
}

fn on_cancelled(app: &AppHandle, st: &AppState) {
    match st.engine.phase() {
        Phase::Recording { mode: Mode::Hold, .. } => {
            crate::log!("cancelled (another key or a click)");
            *st.engine.last_tap.lock().unwrap() = None;
            cancel(app, &st.engine);
        }
        Phase::Recording { mode: Mode::HandsFree, id, started, error, app, .. } => {
            st.engine.set_phase(Phase::Recording { id, started, mode: Mode::HandsFree, error, stop_on_release: false, app });
        }
        _ => {}
    }
}

fn on_escape(app: &AppHandle, st: &AppState) {
    if st.engine.proposal.lock().unwrap().is_some() {
        return answer_proposal(app, st, false);
    }
    match st.engine.phase() {
        Phase::Recording { .. } => {
            crate::log!("cancelled with Escape");
            cancel(app, &st.engine);
        }
        Phase::Processing { id } => {
            crate::log!("processing cancelled with Escape");
            st.engine.cancelled.store(id, Ordering::Relaxed);
            go_idle(app, &st.engine);
        }
        _ => {}
    }
}

/// The correction shortcut: proofreads the selection, or else the sentence
/// at the cursor, and replaces only the words that change.
/// Adds to the dictionary the names the user fixed by hand in the last
/// dictation pasted in `window`, as the field now shows it (`before`, the text
/// before the cursor). Returns them.
fn learn_corrections(app: &AppHandle, window: isize, before: &str) -> Vec<String> {
    let Some(pasted) = insert::pasted_in(window) else {
        return Vec::new();
    };
    let st = app.state::<Arc<AppState>>();
    let known = st.dictionary.lock().unwrap().vocabulary();
    let found = voice_core::learn::corrected_names(&pasted, before, &known);
    // Sizes only: the words themselves stay out of the log.
    if !found.is_empty() {
        crate::log!("learn: {} word(s) fixed by hand", found.len());
    }
    found
}

/// How long the bubble offering the names waits for an answer.
pub const WORDS_TIMEOUT: Duration = Duration::from_secs(10);

/// Offers to add the names fixed by hand: nothing is added unless the user
/// confirms within `WORDS_TIMEOUT`.
fn offer_words(app: &AppHandle, id: u64, words: Vec<String>) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let target = tauri::async_runtime::spawn_blocking(caret::find).await.ok().flatten();
        let st = app.state::<Arc<AppState>>();
        if st.engine.session.load(Ordering::Relaxed) != id || st.engine.phase() != Phase::Idle {
            return;
        }
        {
            let mut p = st.engine.proposal.lock().unwrap();
            if p.is_some() {
                return;
            }
            *p = Some(Proposal { id, kind: Offer::Words(words.clone()), target, shown: false });
        }
        pill::prepare_proposal(&app);
        let _ = app.emit_to("proposal", "words-proposal", words);
        let a = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1500));
            show_proposal(&a, PROPOSAL_HEIGHT);
            // The page closes it when its timer ends; this is in case it does not.
            std::thread::sleep(WORDS_TIMEOUT + Duration::from_secs(2));
            dismiss_words(&a, id);
        });
    });
}

/// Closes the bubble offering names, if it is still the one for `id`.
fn dismiss_words(app: &AppHandle, id: u64) {
    let st = app.state::<Arc<AppState>>();
    let open = matches!(st.engine.proposal.lock().unwrap().as_ref(), Some(p) if p.id == id && matches!(p.kind, Offer::Words(_)));
    if open {
        hotkey::inject(HotkeyEvent::CorrectDismiss);
    }
}

/// Adds names to the dictionary, as terms.
fn add_words(app: &AppHandle, words: &[String]) {
    let st = app.state::<Arc<AppState>>();
    {
        let conn = st.db.lock().unwrap();
        for w in words {
            if let Err(e) = crate::db::dict_upsert(&conn, "term", w, "") {
                crate::log!("learn: not saved: {e}");
            }
        }
    }
    st.reload_dictionary();
    crate::log!("learn: {} word(s) added to the dictionary", words.len());
    let _ = app.emit("data-changed", ());
}

/// What a spoken instruction applies to.
enum TransformTarget {
    Selection,
    LastDictation,
}

/// Applies a spoken instruction ("plus court", "traduis en anglais") to the
/// selected text, or else to the last dictation if it is still just before
/// the cursor, and puts the result in its place.
async fn transform(
    app: AppHandle,
    id: u64,
    instruction: voice_core::instructions::Instruction,
    ours: Vec<isize>,
    category: String,
) {
    let st = app.state::<Arc<AppState>>();
    emit_state(&app, "correcting", "");
    let o = ours.clone();
    let found = tauri::async_runtime::spawn_blocking(move || match caret::correction_target() {
        Some((sentence, true)) => Some((sentence.old(), TransformTarget::Selection)),
        _ => insert::last_dictation(&o).map(|t| (t, TransformTarget::LastDictation)),
    })
    .await
    .ok()
    .flatten();
    let Some((old, target)) = found else {
        return show_message(&app, &st.engine, "info", "I:nothing_to_transform".into());
    };
    crate::log!(
        "transform: {} chars, {}",
        old.chars().count(),
        if matches!(target, TransformTarget::Selection) { "selection" } else { "last dictation" }
    );
    let keys = st.keys.lock().unwrap().clone();
    let order: Vec<String> = st.settings.lock().unwrap().rewrite_engines().iter().map(|e| e.to_string()).collect();
    let mut models: Vec<Arc<dyn ChatModel>> = Vec::new();
    for e in &order {
        match e.as_str() {
            "mistral" if !keys.mistral.is_empty() => {
                models.push(Arc::new(OpenAiChat::mistral(keys.mistral.clone(), MISTRAL_CHAT_MODEL)))
            }
            "gemini" if !keys.gemini.is_empty() => {
                models.push(Arc::new(Gemini::new(keys.gemini.clone(), GEMINI_MODEL, Some("minimal".into()))))
            }
            _ => {}
        }
    }
    let vocabulary = st.dictionary.lock().unwrap().vocabulary();
    let system = voice_core::instructions::transform_system(&instruction, &vocabulary);
    let user = voice_core::instructions::transform_user(old.trim());
    let mut answer = None;
    let mut last_error = "E:no_key";
    for m in &models {
        match m.complete(&system, &user).await {
            Ok(out) => {
                crate::log!("transform: {} ok, usage {:?}", m.name(), out.usage);
                let provider = if m.name().starts_with("Mistral") { "mistral" } else { "gemini" };
                let usage = crate::history::Usage::of(provider, out.usage);
                if let Err(e) = crate::history::record_usage(&st.db.lock().unwrap(), &category, usage) {
                    crate::log!("transform: usage not counted: {e}");
                }
                answer = Some(prompt::clean_model_output(&out.text));
                break;
            }
            Err(e) => {
                crate::log!("{} failed: {e}", m.name());
                last_error = e.code();
            }
        }
    }
    let Some(answer) = answer.filter(|a| !a.trim().is_empty()) else {
        return show_error(&app, &st.engine, last_error.into());
    };
    if st.engine.session.load(Ordering::Relaxed) != id || st.engine.cancelled.load(Ordering::Relaxed) == id {
        crate::log!("transform: dropped, something else started");
        return;
    }
    let done = tauri::async_runtime::spawn_blocking(move || match target {
        TransformTarget::Selection => insert::replace_selection(answer.trim(), &ours).map(|()| true),
        TransformTarget::LastDictation => insert::replace_last(&answer, &ours),
    })
    .await
    .unwrap_or_else(|e| Err(e.to_string()));
    crate::log!("transform: {done:?}");
    match done {
        Ok(true) => go_idle(&app, &st.engine),
        Ok(false) => show_message(&app, &st.engine, "info", "I:nothing_to_transform".into()),
        Err(e) => show_error(&app, &st.engine, e),
    }
}

fn on_correct(app: &AppHandle, st: &AppState) {
    // Pressed again while the bubble shows: apply.
    if st.engine.proposal.lock().unwrap().is_some() {
        return answer_proposal(app, st, true);
    }
    if st.engine.phase() != Phase::Idle {
        crate::log!("correct ignored: busy");
        return;
    }
    let keys = st.keys.lock().unwrap().clone();
    if !keys.any() {
        return show_error(app, &st.engine, "E:no_key".into());
    }
    if context::active_app().is_some_and(|a| !a.field_text_allowed()) {
        return show_message(app, &st.engine, "info", "E:no_text".into());
    }
    let id = st.engine.session.fetch_add(1, Ordering::Relaxed) + 1;
    st.engine.set_phase(Phase::Processing { id });
    emit_state(app, "correcting", "");
    pill::show(app);
    let vocabulary = st.dictionary.lock().unwrap().vocabulary();
    let language = {
        let s = st.settings.lock().unwrap();
        (s.dictation_language != "auto").then(|| s.dictation_language.clone())
    };
    let category = category_for(st, context::active_app().as_ref());
    let instructions = {
        let s = st.settings.lock().unwrap();
        s.styles.get(&category).map(|c| c.instructions.clone()).unwrap_or_default()
    };
    // The rewrite order of the settings, with Mistral Small for Mistral.
    let order: Vec<String> = st.settings.lock().unwrap().rewrite_engines().iter().map(|e| e.to_string()).collect();
    let mut models: Vec<Arc<dyn ChatModel>> = Vec::new();
    for e in &order {
        match e.as_str() {
            "mistral" if !keys.mistral.is_empty() => {
                models.push(Arc::new(OpenAiChat::mistral(keys.mistral.clone(), MISTRAL_CORRECT_MODEL)))
            }
            "gemini" if !keys.gemini.is_empty() => {
                models.push(Arc::new(Gemini::new(keys.gemini.clone(), GEMINI_MODEL, Some("minimal".into()))))
            }
            _ => {}
        }
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let found = tauri::async_runtime::spawn_blocking(|| (caret::correction_target(), caret::find())).await.ok();
        let st = app.state::<Arc<AppState>>();
        let (found, target) = found.unwrap_or((None, None));
        let Some((sentence, selection)) = found else {
            return show_message(&app, &st.engine, "info", "E:no_text".into());
        };
        let old = sentence.old();
        crate::log!("correct: {} chars, selection {selection}", old.chars().count());
        let system = prompt::correct_system(language.as_deref(), &vocabulary, &instructions);
        let user = prompt::correct_user(old.trim());
        let mut answer = None;
        let mut last_error = "E:no_key";
        for m in &models {
            match m.complete(&system, &user).await {
                Ok(out) => {
                    crate::log!("{} ok, usage {:?}", m.name(), out.usage);
                    let provider = if m.name().starts_with("Mistral") { "mistral-small" } else { "gemini" };
                    let usage = crate::history::Usage::of(provider, out.usage);
                    let conn = st.db.lock().unwrap();
                    if let Err(e) = crate::history::record_usage(&conn, &category, usage) {
                        crate::log!("correct: usage not counted: {e}");
                    }
                    answer = Some(prompt::clean_model_output(&out.text));
                    break;
                }
                Err(e) => {
                    crate::log!("{} failed: {e}", m.name());
                    last_error = e.code();
                }
            }
        }
        let Some(answer) = answer else {
            return show_error(&app, &st.engine, last_error.into());
        };
        // Keep the spaces around the text as they are in the field.
        let lead = &old[..old.len() - old.trim_start().len()];
        let trail = &old[old.trim_end().len()..];
        let new = format!("{lead}{}{trail}", answer.trim());
        if new == old {
            crate::log!("correct: no mistake");
            return show_message(&app, &st.engine, "info", "I:no_mistake".into());
        }
        if !sentence.proofread_ok(&new) {
            crate::log!("correct: refused, the answer changes too much");
            return show_error(&app, &st.engine, "E:correct_refused".into());
        }
        let changes = voice_core::sentence::changes(&old, &new);
        if changes.is_empty() {
            return show_message(&app, &st.engine, "info", "I:no_mistake".into());
        }
        if st.engine.session.load(Ordering::Relaxed) != id || st.engine.cancelled.load(Ordering::Relaxed) == id {
            crate::log!("correct: dropped, something else started");
            return;
        }
        crate::log!("correct: {} change(s) shown", changes.len());
        let shown: Vec<ShownChange> = changes.iter().map(|c| shown_change(&old, c)).collect();
        let caret = sentence.left.chars().count();
        *st.engine.proposal.lock().unwrap() =
            Some(Proposal { id, kind: Offer::Correction { old, caret, selection, changes }, target, shown: false });
        // The pill makes way for the bubble; Escape now closes the bubble.
        pill::hide(&app);
        emit_state(&app, "idle", "");
        hotkey::set_escape_active(true);
        hotkey::set_proposal_open(true);
        pill::prepare_proposal(&app);
        let _ = app.emit_to("proposal", "correction-proposal", shown);
        // If the page does not report its size, show it anyway; ignore it after a while.
        let a = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1500));
            show_proposal(&a, PROPOSAL_HEIGHT);
            std::thread::sleep(PROPOSAL_TIMEOUT);
            let st = a.state::<Arc<AppState>>();
            if st.engine.proposal.lock().unwrap().as_ref().is_some_and(|p| p.id == id) {
                crate::log!("correct: bubble ignored for too long");
                hotkey::inject(HotkeyEvent::CorrectDismiss);
            }
        });
    });
}

/// Default height of the correction bubble, when its page does not say.
const PROPOSAL_HEIGHT: f64 = 180.0;
/// A correction not answered within this time is dropped.
const PROPOSAL_TIMEOUT: Duration = Duration::from_secs(90);

/// The bubble's page is drawn (or late): show it next to the field, once.
pub fn show_proposal(app: &AppHandle, height: f64) {
    let st = app.state::<Arc<AppState>>();
    let target = {
        let mut p = st.engine.proposal.lock().unwrap();
        match p.as_mut() {
            Some(p) if !p.shown => {
                p.shown = true;
                p.target
            }
            _ => return,
        }
    };
    pill::show_proposal(app, target, height.clamp(80.0, 520.0));
}

/// Applies the correction shown in the bubble, or drops it.
fn answer_proposal(app: &AppHandle, st: &AppState, apply: bool) {
    let Some(p) = st.engine.proposal.lock().unwrap().take() else {
        return;
    };
    pill::hide_proposal(app);
    hotkey::set_proposal_open(false);
    let (old, caret, selection, changes) = match p.kind {
        Offer::Words(words) => {
            if apply {
                add_words(app, &words);
            } else {
                crate::log!("learn: {} word(s) not added", words.len());
            }
            return;
        }
        Offer::Correction { old, caret, selection, changes } => (old, caret, selection, changes),
    };
    hotkey::set_escape_active(false);
    if !apply {
        crate::log!("correct: ignored");
        return go_idle(app, &st.engine);
    }
    let ours = crate::our_windows(app);
    let total = changes.len();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let done = tauri::async_runtime::spawn_blocking(move || {
            if selection && !caret::collapse_selection(&old) {
                return Ok(0);
            }
            insert::apply_changes(&old, caret, &changes, &ours)
        })
        .await
        .unwrap_or_else(|e| Err(e.to_string()));
        crate::log!("correct: applied {done:?} of {total}");
        let st = app.state::<Arc<AppState>>();
        match done {
            Ok(n) if n == total => go_idle(&app, &st.engine),
            Ok(0) => show_error(&app, &st.engine, "E:text_changed".into()),
            Ok(_) => show_error(&app, &st.engine, "E:correct_partly".into()),
            Err(e) => show_error(&app, &st.engine, e),
        }
    });
}

/// Floating button click.
fn on_toggle(app: &AppHandle, st: &AppState) {
    match st.engine.phase() {
        Phase::Idle => start(app, st, Mode::HandsFree),
        Phase::Recording { .. } => finish(app, st),
        _ => {}
    }
}

/// Runs on its own thread, one event at a time.
pub fn run_loop(app: AppHandle, rx: Receiver<HotkeyEvent>) {
    std::thread::Builder::new()
        .name("dictation".into())
        .spawn(move || {
            for ev in rx {
                let st = app.state::<Arc<AppState>>();
                match ev {
                    HotkeyEvent::Pressed => on_pressed(&app, &st),
                    HotkeyEvent::Cancelled => on_cancelled(&app, &st),
                    HotkeyEvent::Released { clean } => on_released(&app, &st, clean),
                    HotkeyEvent::Escape => on_escape(&app, &st),
                    HotkeyEvent::Toggle => on_toggle(&app, &st),
                    HotkeyEvent::Correct => on_correct(&app, &st),
                    HotkeyEvent::CorrectApply => answer_proposal(&app, &st, true),
                    HotkeyEvent::CorrectDismiss => answer_proposal(&app, &st, false),
                }
            }
        })
        .expect("dictation thread");
}
