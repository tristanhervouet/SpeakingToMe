//! OpenAI-compatible endpoints, used by Mistral and Fireworks.

use async_trait::async_trait;
use reqwest::multipart::{Form, Part};
use serde_json::{Value, json};

use super::{
    ChatModel, Completion, TranscribeOptions, Transcriber, Transcript, Usage, audio_timeout, check, http_client,
    token_usage, warm_host,
};
use crate::audio::AudioClip;
use crate::{Error, Result};

/// How the engine receives the user's vocabulary.
#[derive(Debug, Clone, Copy)]
pub enum VocabularyMode {
    /// Mistral Voxtral: one `context_bias` field per term.
    ContextBias,
    /// Whisper: an initial `prompt` listing the terms.
    Prompt,
    None,
}

pub struct OpenAiTranscriber {
    pub provider: &'static str,
    pub url: String,
    pub api_key: String,
    pub model: String,
    pub vocabulary_mode: VocabularyMode,
    /// Extra multipart text fields (e.g. Fireworks `vad_model`).
    pub extra_fields: Vec<(String, String)>,
    http: reqwest::Client,
}

impl OpenAiTranscriber {
    pub fn new(
        provider: &'static str,
        url: impl Into<String>,
        api_key: impl Into<String>,
        model: impl Into<String>,
        vocabulary_mode: VocabularyMode,
    ) -> Self {
        Self {
            provider,
            url: url.into(),
            api_key: api_key.into(),
            model: model.into(),
            vocabulary_mode,
            extra_fields: Vec::new(),
            http: http_client(),
        }
    }

    /// Mistral Voxtral transcription.
    pub fn mistral(api_key: impl Into<String>, model: impl Into<String>) -> Self {
        Self::new(
            "Mistral",
            "https://api.mistral.ai/v1/audio/transcriptions",
            api_key,
            model,
            VocabularyMode::ContextBias,
        )
    }

    /// Fireworks Whisper transcription. `url` depends on the model (turbo has its own host).
    pub fn fireworks(api_key: impl Into<String>, url: impl Into<String>, model: impl Into<String>) -> Self {
        let mut t = Self::new("Fireworks", url, api_key, model, VocabularyMode::Prompt);
        t.extra_fields.push(("vad_model".into(), "silero".into()));
        t.extra_fields.push(("response_format".into(), "verbose_json".into()));
        t
    }
}

#[async_trait]
impl Transcriber for OpenAiTranscriber {
    fn name(&self) -> String {
        format!("{} {}", self.provider, self.model)
    }

    async fn transcribe(&self, clip: &AudioClip, opts: &TranscribeOptions) -> Result<Transcript> {
        let file = Part::bytes(clip.wav.clone())
            .file_name("audio.wav")
            .mime_str("audio/wav")?;
        let mut form = Form::new()
            .text("model", self.model.clone())
            .text("temperature", "0")
            .part("file", file);
        if let Some(lang) = &opts.language {
            form = form.text("language", lang.clone());
        }
        match self.vocabulary_mode {
            VocabularyMode::ContextBias => {
                for word in context_bias_words(&opts.vocabulary) {
                    form = form.text("context_bias", word);
                }
            }
            VocabularyMode::Prompt if !opts.vocabulary.is_empty() => {
                form = form.text("prompt", opts.vocabulary.join(", "));
            }
            _ => {}
        }
        for (k, v) in &self.extra_fields {
            form = form.text(k.clone(), v.clone());
        }

        let resp = self
            .http
            .post(&self.url)
            .bearer_auth(&self.api_key)
            .timeout(audio_timeout(clip.duration_ms))
            .multipart(form)
            .send()
            .await?;
        let body: Value = check(self.provider, resp).await?.json().await?;
        let text = body["text"]
            .as_str()
            .ok_or_else(|| Error::BadResponse(self.provider, body.to_string()))?
            .trim()
            .to_string();
        let language = body["language"].as_str().map(str::to_string);
        // Voxtral is billed per minute of audio; it reports the seconds counted.
        let seconds = body["usage"]["prompt_audio_seconds"].as_f64();
        let usage = Usage {
            audio_ms: seconds.map_or(clip.duration_ms, |s| (s * 1000.0) as u64),
            ..token_usage(&body["usage"])
        };
        Ok(Transcript { text, language, usage })
    }

    async fn warm(&self) {
        warm_host(&self.http, &self.url).await;
    }
}

/// Voxtral bias items must be single words (no spaces or commas): split
/// multi-word terms and keep the meaningful words, at most 100.
pub fn context_bias_words(vocabulary: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for term in vocabulary {
        for w in term.split(|c: char| c.is_whitespace() || c == ',') {
            let w = w.trim();
            if w.chars().count() >= 3 && !out.iter().any(|o| o.eq_ignore_ascii_case(w)) {
                out.push(w.to_string());
            }
        }
    }
    out.truncate(100);
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn bias_words_are_single_words() {
        let v = vec!["Speaking To Me".into(), "Tristan Hervouet".into(), "by the way".into(), "WinPaste".into()];
        assert_eq!(
            super::context_bias_words(&v),
            vec!["Speaking", "Tristan", "Hervouet", "the", "way", "WinPaste"]
        );
    }
}

pub struct OpenAiChat {
    pub provider: &'static str,
    pub url: String,
    pub api_key: String,
    pub model: String,
    /// Extra JSON fields merged into the request (e.g. `reasoning_effort`).
    pub extra: Value,
    http: reqwest::Client,
}

impl OpenAiChat {
    pub fn new(
        provider: &'static str,
        url: impl Into<String>,
        api_key: impl Into<String>,
        model: impl Into<String>,
    ) -> Self {
        Self {
            provider,
            url: url.into(),
            api_key: api_key.into(),
            model: model.into(),
            extra: json!({}),
            http: http_client(),
        }
    }

    pub fn mistral(api_key: impl Into<String>, model: impl Into<String>) -> Self {
        Self::new("Mistral", "https://api.mistral.ai/v1/chat/completions", api_key, model)
    }

    pub fn fireworks(api_key: impl Into<String>, model: impl Into<String>) -> Self {
        Self::new(
            "Fireworks",
            "https://api.fireworks.ai/inference/v1/chat/completions",
            api_key,
            model,
        )
    }

    /// Azure OpenAI (Foundry) v1 API: `model` is the deployment name. No
    /// reasoning, the rewrite has to be fast.
    pub fn azure(endpoint: &str, api_key: impl Into<String>, deployment: impl Into<String>) -> Self {
        let url = format!("{}/openai/v1/chat/completions", endpoint.trim_end_matches('/'));
        let mut chat = Self::new("Azure", url, api_key, deployment);
        chat.extra = json!({"reasoning_effort": "none"});
        chat
    }
}

/// `content` is a string, or a list of chunks for some models.
fn content_text(content: &Value) -> Option<String> {
    match content {
        Value::String(s) => Some(s.clone()),
        Value::Array(parts) => Some(
            parts
                .iter()
                .filter(|p| p["type"].as_str().is_none_or(|t| t == "text"))
                .filter_map(|p| p["text"].as_str())
                .collect::<Vec<_>>()
                .join(""),
        ),
        _ => None,
    }
}

#[async_trait]
impl ChatModel for OpenAiChat {
    fn name(&self) -> String {
        format!("{} {}", self.provider, self.model)
    }

    async fn complete(&self, system: &str, user: &str) -> Result<Completion> {
        let mut req = json!({
            "model": self.model,
            "temperature": 0.2,
            "messages": [
                {"role": "system", "content": system},
                {"role": "user", "content": user},
            ],
        });
        if let (Some(obj), Some(extra)) = (req.as_object_mut(), self.extra.as_object()) {
            for (k, v) in extra {
                obj.insert(k.clone(), v.clone());
            }
        }
        let resp = self
            .http
            .post(&self.url)
            .bearer_auth(&self.api_key)
            .timeout(std::time::Duration::from_secs(20))
            .json(&req)
            .send()
            .await?;
        let body: Value = check(self.provider, resp).await?.json().await?;
        let text = content_text(&body["choices"][0]["message"]["content"])
            .ok_or_else(|| Error::BadResponse(self.provider, body.to_string()))?;
        // Some reasoning models inline their thoughts.
        let text = match text.rfind("</think>") {
            Some(i) => text[i + "</think>".len()..].to_string(),
            None => text,
        };
        Ok(Completion { text, usage: token_usage(&body["usage"]) })
    }

    async fn warm(&self) {
        warm_host(&self.http, &self.url).await;
    }
}
