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
        }
    }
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
    /// Provider that did the work ("mistral", "gemini"...) and what it consumed.
    pub provider: &'static str,
    pub usage: Usage,
    /// Level 2: `final_text` is this sentence rewritten as a whole.
    pub sentence: Option<Sentence>,
}

/// Short lowercase key of a provider, from a model name such as "Mistral voxtral".
fn provider_key(name: &str) -> &'static str {
    let n = name.to_ascii_lowercase();
    ["mistral", "gemini", "fireworks"].into_iter().find(|p| n.starts_with(p)).unwrap_or("other")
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
    /// Speech-to-text engine, then a chat model for the rewrite.
    TwoStep {
        transcriber: Arc<dyn Transcriber>,
        rewriter: Arc<dyn ChatModel>,
    },
    /// Gemini hears the audio and writes the final text in one call.
    GeminiOneShot(Arc<Gemini>),
}

impl Pipeline {
    pub fn name(&self) -> String {
        match self {
            Self::TwoStep { transcriber, rewriter } => {
                format!("{} → {}", transcriber.name(), rewriter.name())
            }
            Self::GeminiOneShot(g) => format!("{} (one call)", ChatModel::name(g.as_ref())),
        }
    }

    /// Opens the provider connections while the user is still speaking.
    pub async fn warm(&self) {
        match self {
            Self::TwoStep { transcriber, rewriter } => {
                tokio::join!(transcriber.warm(), rewriter.warm());
            }
            Self::GeminiOneShot(g) => g.warm_up().await,
        }
    }

    /// Rewrites a transcript again, without the audio: the fallback when a
    /// sentence rewritten as a whole (level 2) is refused.
    pub async fn rewrite(&self, raw: &str, settings: &DictationSettings) -> Result<(String, Usage)> {
        let spec = settings.spec();
        let model: &dyn ChatModel = match self {
            Self::TwoStep { rewriter, .. } => rewriter.as_ref(),
            Self::GeminiOneShot(g) => g.as_ref(),
        };
        let out = model.complete(&prompt::rewrite_system(&spec), &prompt::rewrite_user(&spec, raw)).await?;
        let text = strip_repeats(&spec, &prompt::clean_model_output(&out.text));
        Ok((settings.dictionary.apply(&text).0, out.usage))
    }

    pub async fn run(&self, clip: &AudioClip, settings: &DictationSettings) -> Result<DictationResult> {
        let spec = settings.spec();
        match self {
            Self::TwoStep { transcriber, rewriter } => {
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
                let mut usage = transcript.usage;
                let rewritten = if settings.level == Level::Raw || transcript.text.is_empty() {
                    transcript.text.clone()
                } else {
                    let out = rewriter
                        .complete(&prompt::rewrite_system(&spec), &prompt::rewrite_user(&spec, &transcript.text))
                        .await?;
                    usage += out.usage;
                    strip_repeats(&spec, &prompt::clean_model_output(&out.text))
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
                    provider: provider_key(&transcriber.name()),
                    usage,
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
                    provider: "gemini",
                    usage: answer.usage,
                    sentence: spec.sentence(),
                })
            }
        }
    }
}
