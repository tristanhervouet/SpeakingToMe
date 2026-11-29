//! The dictation loop: hotkey → recording → providers → paste.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use voice_core::audio::{self, AudioClip};
use voice_core::dictionary::Dictionary;
use voice_core::pipeline::{DictationSettings, Pipeline};
use voice_core::prompt::{Level, Style};
use voice_core::providers::gemini::Gemini;
use voice_core::providers::openai_compat::{OpenAiChat, OpenAiTranscriber};

use crate::audio::Recorder;
use crate::hotkey::HotkeyEvent;
use crate::secrets::Keys;
use crate::settings::Settings;
use crate::{AppState, insert, pill};

/// Holding the key for less than this is a normal Ctrl press, not a dictation.
const MIN_HOLD: Duration = Duration::from_millis(300);
/// The pill appears only after this delay, so quick Ctrl presses stay invisible.
const PILL_DELAY: Duration = Duration::from_millis(250);
/// Below this peak level the recording is treated as silence.
const SILENCE_PEAK: f32 = 0.01;

pub const MISTRAL_STT_MODEL: &str = "voxtral-mini-transcribe-3";
pub const MISTRAL_CHAT_MODEL: &str = "mistral-medium-latest";
pub const GEMINI_MODEL: &str = "gemini-flash-latest";

#[derive(Debug, Clone, PartialEq)]
enum Phase {
    Idle,
    Recording { id: u64, started: Instant, error: Option<String> },
    Processing,
    /// Microphone test from the settings: push-to-talk is ignored.
    Testing,
}

pub struct Engine {
    recorder: Recorder,
    phase: Mutex<Phase>,
    session: AtomicU64,
    /// Built from the API keys, reused so HTTP connections stay warm.
    pipelines: Mutex<Option<Arc<Vec<Pipeline>>>>,
}

#[derive(Serialize, Clone)]
pub struct StateEvent {
    /// idle | listening | processing | error
    pub state: &'static str,
    pub message: String,
}

#[derive(Serialize, Clone)]
pub struct ResultEvent {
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
            pipelines: Mutex::new(None),
        }
    }

    /// Call after the API keys change.
    pub fn reset_pipelines(&self) {
        *self.pipelines.lock().unwrap() = None;
    }

    fn pipelines(&self, keys: &Keys) -> Arc<Vec<Pipeline>> {
        let mut cache = self.pipelines.lock().unwrap();
        cache.get_or_insert_with(|| Arc::new(build_pipelines(keys))).clone()
    }

    pub fn mic_test_start(&self, app: &AppHandle, microphone: &str) -> Result<String, String> {
        {
            let mut phase = self.phase.lock().unwrap();
            if !matches!(*phase, Phase::Idle | Phase::Testing) {
                return Err("E:busy".into());
            }
            *phase = Phase::Testing;
        }
        let used = self.recorder.start(microphone).inspect_err(|_| {
            *self.phase.lock().unwrap() = Phase::Idle;
        })?;
        let app = app.clone();
        std::thread::spawn(move || {
            let st = app.state::<Arc<AppState>>();
            while *st.engine.phase.lock().unwrap() == Phase::Testing {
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

/// Mistral first (fastest and most accurate in the bench), Gemini as fallback.
fn build_pipelines(keys: &Keys) -> Vec<Pipeline> {
    let mut out = Vec::new();
    if !keys.mistral.is_empty() {
        out.push(Pipeline::TwoStep {
            transcriber: Arc::new(OpenAiTranscriber::mistral(keys.mistral.clone(), MISTRAL_STT_MODEL)),
            rewriter: Arc::new(OpenAiChat::mistral(keys.mistral.clone(), MISTRAL_CHAT_MODEL)),
        });
    }
    if !keys.gemini.is_empty() {
        out.push(Pipeline::GeminiOneShot(Arc::new(Gemini::new(
            keys.gemini.clone(),
            GEMINI_MODEL,
            Some("minimal".into()),
        ))));
    }
    out
}

fn dictation_settings(s: &Settings) -> DictationSettings {
    DictationSettings {
        style: Style::parse(&s.style).unwrap_or(Style::Formal),
        level: Level::parse(&s.level).unwrap_or(Level::Clean),
        language: (s.dictation_language != "auto").then(|| s.dictation_language.clone()),
        dictionary: Dictionary::parse(""),
    }
}

fn emit_state(app: &AppHandle, state: &'static str, message: impl Into<String>) {
    let _ = app.emit("dictation-state", StateEvent { state, message: message.into() });
}

/// Shows an error in the pill for a moment, unless a new dictation starts.
fn show_error(app: &AppHandle, message: String) {
    crate::log!("error shown: {message}");
    let st = app.state::<Arc<AppState>>();
    let id = st.engine.session.load(Ordering::Relaxed);
    emit_state(app, "error", message);
    pill::show(app);
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(2800));
        let st = app.state::<Arc<AppState>>();
        if st.engine.session.load(Ordering::Relaxed) == id && *st.engine.phase.lock().unwrap() == Phase::Idle {
            pill::hide(&app);
            emit_state(&app, "idle", "");
        }
    });
}

fn go_idle(app: &AppHandle, engine: &Engine) {
    *engine.phase.lock().unwrap() = Phase::Idle;
    pill::hide(app);
    emit_state(app, "idle", "");
}

fn on_pressed(app: &AppHandle, st: &AppState) {
    let engine = &st.engine;
    let phase = engine.phase.lock().unwrap().clone();
    if phase != Phase::Idle {
        crate::log!("pressed ignored, busy: {phase:?}");
        return;
    }
    let microphone = st.settings.lock().unwrap().microphone.clone();
    let started = Instant::now();
    let opened = engine.recorder.start(&microphone);
    crate::log!("recording started in {} ms: {opened:?}", started.elapsed().as_millis());
    let error = opened.err();
    let id = engine.session.fetch_add(1, Ordering::Relaxed) + 1;
    *engine.phase.lock().unwrap() = Phase::Recording { id, started: Instant::now(), error };

    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(PILL_DELAY);
        let st = app.state::<Arc<AppState>>();
        let recording = |st: &AppState| {
            matches!(&*st.engine.phase.lock().unwrap(), Phase::Recording { id: i, error: None, .. } if *i == id)
        };
        if !recording(&st) {
            return;
        }
        emit_state(&app, "listening", "");
        pill::show(&app);
        while recording(&st) {
            let _ = app.emit("mic-level", st.engine.recorder.level());
            std::thread::sleep(Duration::from_millis(50));
        }
    });
}

fn on_cancelled(app: &AppHandle, st: &AppState) {
    crate::log!("cancelled (another key or a click)");
    let recording = matches!(*st.engine.phase.lock().unwrap(), Phase::Recording { .. });
    if recording {
        st.engine.recorder.stop();
        go_idle(app, &st.engine);
    }
}

fn on_released(app: &AppHandle, st: &AppState, clean: bool) {
    let engine = &st.engine;
    let Phase::Recording { started, error, .. } = engine.phase.lock().unwrap().clone() else {
        return;
    };
    let captured = engine.recorder.stop();
    crate::log!(
        "released clean={clean} after {} ms, captured {:?}",
        started.elapsed().as_millis(),
        captured.as_ref().map(|c| (c.samples.len(), c.channels, c.rate, audio::peak(&c.samples)))
    );
    if !clean || started.elapsed() < MIN_HOLD {
        go_idle(app, engine);
        return;
    }
    if let Some(e) = error {
        *engine.phase.lock().unwrap() = Phase::Idle;
        show_error(app, e);
        return;
    }
    let keys = st.keys.lock().unwrap().clone();
    if !keys.any() {
        *engine.phase.lock().unwrap() = Phase::Idle;
        show_error(app, "E:no_key".into());
        return;
    }
    let Some(c) = captured.filter(|c| !c.samples.is_empty()) else {
        go_idle(app, engine);
        return;
    };
    if audio::peak(&c.samples) < SILENCE_PEAK {
        *engine.phase.lock().unwrap() = Phase::Idle;
        show_error(app, "E:silence".into());
        return;
    }
    let clip = match AudioClip::from_capture(&c.samples, c.channels, c.rate) {
        Ok(clip) => clip,
        Err(e) => {
            *engine.phase.lock().unwrap() = Phase::Idle;
            show_error(app, e.to_string());
            return;
        }
    };

    *engine.phase.lock().unwrap() = Phase::Processing;
    emit_state(app, "processing", "");
    let settings = dictation_settings(&st.settings.lock().unwrap());
    let pipelines = engine.pipelines(&keys);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let start = Instant::now();
        let mut last_error = String::from("E:no_key");
        let mut outcome = None;
        for p in pipelines.iter() {
            match p.run(&clip, &settings).await {
                Ok(r) => {
                    crate::log!("{} ok: stt {} ms, rewrite {} ms, {} chars", p.name(), r.stt_ms, r.rewrite_ms, r.final_text.chars().count());
                    outcome = Some((r, p.name()));
                    break;
                }
                Err(e) => {
                    crate::log!("{} failed: {e}", p.name());
                    last_error = e.to_string();
                }
            }
        }
        let st = app.state::<Arc<AppState>>();
        match outcome {
            Some((r, _)) if r.final_text.trim().is_empty() => {
                *st.engine.phase.lock().unwrap() = Phase::Idle;
                show_error(&app, "E:silence".into());
            }
            Some((r, pipeline)) => {
                let text = r.final_text.clone();
                let pasted = tauri::async_runtime::spawn_blocking(move || insert::paste(&text))
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()));
                let _ = app.emit(
                    "dictation-result",
                    ResultEvent {
                        text: r.final_text,
                        raw: r.raw,
                        language: r.language,
                        audio_ms: clip.duration_ms,
                        total_ms: start.elapsed().as_millis() as u64,
                        pipeline,
                    },
                );
                crate::log!("paste: {pasted:?}");
                match pasted {
                    Ok(()) => go_idle(&app, &st.engine),
                    Err(e) => {
                        *st.engine.phase.lock().unwrap() = Phase::Idle;
                        show_error(&app, e);
                    }
                }
            }
            None => {
                *st.engine.phase.lock().unwrap() = Phase::Idle;
                show_error(&app, last_error);
            }
        }
    });
}

/// Runs on its own thread, one hotkey event at a time.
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
                }
            }
        })
        .expect("dictation thread");
}
