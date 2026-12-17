//! From an audio clip to the final text.

use std::sync::Arc;
use std::time::Instant;

use crate::audio::AudioClip;
use crate::dictionary::Dictionary;
use crate::prompt::{self, Context, Level, RewriteSpec, Style, Surrounding};
use crate::sentence::Sentence;
use crate::providers::gemini::Gemini;
use crate::providers::{ChatModel, TranscribeOptions, Transcriber, Usage};
use crate::Result;

#[derive(Debug, Clone)]
pub struct DictationSettings {
    pub style: Style,
    pub level: Level,
    /// `None` = automatic detection.
    pub language: Option<String>,
    pub dictionary: Dictionary,
    /// Kind of app the text goes to, when known.
    pub context: Option<Context>,
    /// Text already in the field around the cursor, when it could be read.
    pub surrounding: Option<Surrounding>,
    /// Rewrite the whole sentence the cursor is in (level 2).
    pub rewrite_sentence: bool,
    /// The user's own style instructions for this kind of app.
    pub instructions: String,
    /// Read spoken formatting commands ("à la ligne", "virgule").
    pub voice_commands: bool,
}

impl DictationSettings {
    fn spec(&self) -> RewriteSpec {
        RewriteSpec {
            style: self.style,
            level: self.level,
            language: self.language.clone(),
            vocabulary: self.dictionary.vocabulary(),
            context: self.context,
            surrounding: self.surrounding.clone(),
            rewrite_sentence: self.rewrite_sentence,
            instructions: self.instructions.clone(),
            voice_commands: self.voice_commands,
        }
    }
}

/// What the rewrite model receives: the transcript, with the spoken commands
/// the tables are sure of already applied (the model handles the rest).
fn model_input(spec: &RewriteSpec, raw: &str, language: Option<&str>) -> String {
    if spec.voice_commands { crate::commands::apply(raw, language) } else { raw.to_string() }
}

/// The model's answer with the line breaks that were dictated: a single
/// break stays single, and a break said at the very start or end of the
/// dictation (lost when the answer is trimmed) is put back.
fn with_dictated_breaks(spec: &RewriteSpec, raw: &str, input: &str, text: String, language: Option<&str>) -> String {
    if !spec.voice_commands || text.is_empty() {
        return text;
    }
    let text = crate::commands::keep_breaks(input, &text);
    // A sentence rewritten as a whole (level 2) replaces text already in the field.
    if spec.sentence().is_some() {
        return text;
    }
    let (lead, trail) = crate::commands::edge_breaks(raw, language);
    format!("{lead}{text}{trail}")
}

#[derive(Debug, Clone)]
pub struct DictationResult {
    /// Transcript before rewriting (equal to `final_text` for one-shot pipelines).
    pub raw: String,
    pub final_text: String,
    pub language: Option<String>,
    pub stt_ms: u64,
    pub rewrite_ms: u64,
    /// Replacements made by the dictionary after the rewrite.
    pub dictionary_fixes: usize,
    /// What each provider consumed ("azure", "mistral", "gemini"...), in call order.
    pub usage: Vec<(&'static str, Usage)>,
    /// Providers that failed before one answered (for the log).
    pub failures: Vec<String>,
    /// Level 2: `final_text` is this sentence rewritten as a whole.
    pub sentence: Option<Sentence>,
}

/// Short lowercase key of a provider, from a model name such as "Mistral voxtral".
fn provider_key(name: &str) -> &'static str {
    let n = name.to_ascii_lowercase();
    ["mistral", "gemini", "fireworks", "azure"].into_iter().find(|p| n.starts_with(p)).unwrap_or("other")
}

/// Without the text the model copied from the field, if it did.
fn strip_repeats(spec: &RewriteSpec, text: &str) -> String {
    match &spec.surrounding {
        // A whole sentence starts with the field's words on purpose.
        Some(_) if let Some(sentence) = spec.sentence() => sentence.trim_context(text),
        Some(s) => s.insertion(text),
        None => text.to_string(),
    }
}

impl DictationResult {
    pub fn total_ms(&self) -> u64 {
        self.stt_ms + self.rewrite_ms
    }
}

pub enum Pipeline {
    /// Speech-to-text engine, then a chat model for the rewrite. The rewriters
    /// are tried in order; with none, the transcript is used as it is.
    TwoStep {
        transcriber: Arc<dyn Transcriber>,
        rewriters: Vec<Arc<dyn ChatModel>>,
    },
    /// Gemini hears the audio and writes the final text in one call.
    GeminiOneShot(Arc<Gemini>),
}

impl Pipeline {
    pub fn name(&self) -> String {
        match self {
            Self::TwoStep { transcriber, rewriters } => {
                let names: Vec<String> = rewriters.iter().map(|r| r.name()).collect();
                format!("{} → {}", transcriber.name(), names.join(" | "))
            }
            Self::GeminiOneShot(g) => format!("{} (one call)", ChatModel::name(g.as_ref())),
        }
    }

    /// Opens the provider connections while the user is still speaking.
    pub async fn warm(&self) {
        match self {
            Self::TwoStep { transcriber, rewriters } => match rewriters.first() {
                Some(r) => {
                    tokio::join!(transcriber.warm(), r.warm());
                }
                None => transcriber.warm().await,
            },
            Self::GeminiOneShot(g) => g.warm_up().await,
        }
    }

    /// Rewrites a transcript again, without the audio: the fallback when a
    /// sentence rewritten as a whole (level 2) is refused.
    pub async fn rewrite(&self, raw: &str, settings: &DictationSettings) -> Result<(String, &'static str, Usage)> {
        let spec = settings.spec();
        let language = settings.language.as_deref();
        let input = model_input(&spec, raw, language);
        let (text, provider, usage) = match self {
            Self::TwoStep { rewriters, .. } => {
                let (text, provider, usage, _) = rewrite_with(rewriters, &spec, &input).await?;
                (text, provider, usage)
            }
            Self::GeminiOneShot(g) => {
                let out = g.complete(&prompt::rewrite_system(&spec), &prompt::rewrite_user(&spec, &input)).await?;
                (out.text, "gemini", out.usage)
            }
        };
        let text = strip_repeats(&spec, &prompt::clean_model_output(&text));
        let text = with_dictated_breaks(&spec, raw, &input, text, language);
        Ok((settings.dictionary.apply(&text).0, provider, usage))
    }

    pub async fn run(&self, clip: &AudioClip, settings: &DictationSettings) -> Result<DictationResult> {
        let spec = settings.spec();
        match self {
            Self::TwoStep { transcriber, rewriters } => {
                let start = Instant::now();
                let transcript = transcriber
                    .transcribe(
                        clip,
                        &TranscribeOptions {
                            language: settings.language.clone(),
                            vocabulary: spec.vocabulary.clone(),
                        },
                    )
                    .await?;
                let stt_ms = start.elapsed().as_millis() as u64;

                let start = Instant::now();
                let mut usage = vec![(provider_key(&transcriber.name()), transcript.usage)];
                let mut failures = Vec::new();
                let language = settings.language.as_deref().or(transcript.language.as_deref());
                let as_heard = || {
                    if spec.voice_commands {
                        crate::commands::apply(&transcript.text, language)
                    } else {
                        transcript.text.clone()
                    }
                };
                let rewritten = if settings.level == Level::Raw || transcript.text.is_empty() || rewriters.is_empty() {
                    as_heard()
                } else {
                    let input = model_input(&spec, &transcript.text, language);
                    // What was heard is never lost to the rewrite: when every
                    // model fails (no network) or answers nothing, the
                    // transcript goes in as it is.
                    match rewrite_with(rewriters, &spec, &input).await {
                        Ok((text, provider, u, failed)) => {
                            usage.push((provider, u));
                            failures = failed;
                            let text = strip_repeats(&spec, &prompt::clean_model_output(&text));
                            let text = with_dictated_breaks(&spec, &transcript.text, &input, text, language);
                            if text.trim().is_empty() {
                                failures.push(format!("{provider} answered nothing: transcript kept"));
                                as_heard()
                            } else {
                                text
                            }
                        }
                        Err(e) => {
                            failures.push(format!("rewrite failed ({e}): transcript kept"));
                            as_heard()
                        }
                    }
                };
                let rewrite_ms = start.elapsed().as_millis() as u64;

                let (final_text, dictionary_fixes) = settings.dictionary.apply(&rewritten);
                Ok(DictationResult {
                    raw: transcript.text,
                    final_text,
                    language: transcript.language,
                    stt_ms,
                    rewrite_ms,
                    dictionary_fixes,
                    usage,
                    failures,
                    sentence: spec.sentence(),
                })
            }
            Self::GeminiOneShot(gemini) => {
                let start = Instant::now();
                let answer = gemini.dictate(clip, &spec).await?;
                let out = strip_repeats(&spec, &prompt::clean_model_output(&answer.text));
                let stt_ms = start.elapsed().as_millis() as u64;
                let (final_text, dictionary_fixes) = settings.dictionary.apply(&out);
                Ok(DictationResult {
                    raw: out,
                    final_text,
                    language: None,
                    stt_ms,
                    rewrite_ms: 0,
                    dictionary_fixes,
                    usage: vec![("gemini", answer.usage)],
                    failures: Vec::new(),
                    sentence: spec.sentence(),
                })
            }
        }
    }
}

/// Asks each chat model in turn until one answers: (text, provider, usage,
/// the failures before it). Fails with the last error when none answers.
async fn rewrite_with(
    rewriters: &[Arc<dyn ChatModel>],
    spec: &RewriteSpec,
    raw: &str,
) -> Result<(String, &'static str, Usage, Vec<String>)> {
    let (system, user) = (prompt::rewrite_system(spec), prompt::rewrite_user(spec, raw));
    let mut failures = Vec::new();
    let mut last = crate::Error::MissingKey("rewrite");
    for r in rewriters {
        match r.complete(&system, &user).await {
            Ok(out) => return Ok((out.text, provider_key(&r.name()), out.usage, failures)),
            Err(e) => {
                failures.push(format!("{} failed: {e}", r.name()));
                last = e;
            }
        }
    }
    Err(last)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::{Completion, Transcript};
    use async_trait::async_trait;

    struct Heard;
    #[async_trait]
    impl Transcriber for Heard {
        fn name(&self) -> String { "azure test".into() }
        async fn transcribe(&self, _: &AudioClip, _: &TranscribeOptions) -> Result<Transcript> {
            Ok(Transcript { text: "bonjour à tous".into(), language: Some("fr".into()), usage: Usage::default() })
        }
    }

    /// A rewrite model that answers nothing, or fails.
    struct Model(bool);
    #[async_trait]
    impl ChatModel for Model {
        fn name(&self) -> String { "mistral test".into() }
        async fn complete(&self, _: &str, _: &str) -> Result<Completion> {
            if self.0 { Ok(Completion { text: "  ".into(), usage: Usage::default() }) } else { Err(crate::Error::MissingKey("test")) }
        }
    }

    fn settings() -> DictationSettings {
        DictationSettings {
            style: Style::Formal,
            level: Level::Clean,
            language: None,
            dictionary: Dictionary::parse(""),
            context: None,
            surrounding: None,
            rewrite_sentence: false,
            instructions: String::new(),
            voice_commands: false,
        }
    }

    #[tokio::test]
    async fn transcript_kept_when_the_rewrite_gives_nothing() {
        let clip = AudioClip::from_mono_16k(&vec![0.1; 16_000]).unwrap();
        for answers in [true, false] {
            let p = Pipeline::TwoStep { transcriber: Arc::new(Heard), rewriters: vec![Arc::new(Model(answers))] };
            let r = p.run(&clip, &settings()).await.unwrap();
            assert_eq!(r.final_text, "bonjour à tous");
            assert!(r.failures.last().unwrap().ends_with("transcript kept"));
        }
    }
}
