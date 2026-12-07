//! Google Gemini (AI Studio key), through `generateContent`.

use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;
use base64::Engine;
use serde_json::{Value, json};

use super::{
    ChatModel, Completion, TranscribeOptions, Transcriber, Transcript, Usage, audio_timeout, check, http_client,
    warm_host,
};
use crate::audio::AudioClip;
use crate::prompt;
use crate::{Error, Result};

const PROVIDER: &str = "Gemini";
const HOST: &str = "https://generativelanguage.googleapis.com/";

pub struct Gemini {
    pub api_key: String,
    pub model: String,
    /// Sent as `thinkingConfig.thinkingLevel` to keep latency low. Dropped
    /// automatically if the model rejects it.
    pub thinking_level: Option<String>,
    thinking_rejected: AtomicBool,
    http: reqwest::Client,
}

impl Gemini {
    pub fn new(api_key: impl Into<String>, model: impl Into<String>, thinking_level: Option<String>) -> Self {
        Self {
            api_key: api_key.into(),
            model: model.into(),
            thinking_level,
            thinking_rejected: AtomicBool::new(false),
            http: http_client(),
        }
    }

    fn audio_part(clip: &AudioClip) -> Value {
        json!({"inline_data": {
            "mime_type": "audio/wav",
            "data": base64::engine::general_purpose::STANDARD.encode(&clip.wav),
        }})
    }

    /// One `generateContent` call; returns the text of the first candidate.
    pub async fn generate(&self, system: &str, parts: Vec<Value>) -> Result<Completion> {
        self.generate_within(system, parts, std::time::Duration::from_secs(25)).await
    }

    async fn generate_within(
        &self,
        system: &str,
        parts: Vec<Value>,
        timeout: std::time::Duration,
    ) -> Result<Completion> {
        let url = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent",
            self.model
        );
        let mut req = json!({
            "contents": [{"role": "user", "parts": parts}],
            "generationConfig": {"temperature": 0.2},
        });
        // Dedicated transcription models refuse a system instruction.
        if !system.is_empty() {
            req["system_instruction"] = json!({"parts": [{"text": system}]});
        }
        let use_thinking = self.thinking_level.is_some() && !self.thinking_rejected.load(Ordering::Relaxed);
        if use_thinking {
            req["generationConfig"]["thinkingConfig"] =
                json!({"thinkingLevel": self.thinking_level.as_deref().unwrap_or("minimal")});
        }

        let resp = self
            .http
            .post(&url)
            .header("x-goog-api-key", &self.api_key)
            .timeout(timeout)
            .json(&req)
            .send()
            .await?;
        let resp = match check(PROVIDER, resp).await {
            Err(Error::Api { status: 400, body, .. }) if use_thinking && body.contains("hinking") => {
                // This model does not accept the thinking level: retry once without it.
                self.thinking_rejected.store(true, Ordering::Relaxed);
                req["generationConfig"]
                    .as_object_mut()
                    .map(|c| c.remove("thinkingConfig"));
                let resp = self
                    .http
                    .post(&url)
                    .header("x-goog-api-key", &self.api_key)
                    .json(&req)
                    .send()
                    .await?;
                check(PROVIDER, resp).await?
            }
            other => other?,
        };

        let body: Value = resp.json().await?;
        let m = &body["usageMetadata"];
        let count = |k: &str| m[k].as_u64().unwrap_or(0);
        let usage = Usage {
            audio_ms: 0,
            input_tokens: count("promptTokenCount"),
            output_tokens: count("candidatesTokenCount") + count("thoughtsTokenCount"),
        };
        let Some(parts) = body["candidates"][0]["content"]["parts"].as_array() else {
            // No candidate: blocked prompt, or empty answer for silence.
            if body["candidates"][0]["finishReason"].as_str() == Some("STOP") {
                return Ok(Completion { text: String::new(), usage });
            }
            return Err(Error::BadResponse(PROVIDER, body.to_string()));
        };
        let text = parts
            .iter()
            .filter(|p| !p["thought"].as_bool().unwrap_or(false))
            .filter_map(|p| p["text"].as_str())
            .collect::<Vec<_>>()
            .join("");
        Ok(Completion { text, usage })
    }

    /// Audio straight to final text, in one call.
    pub async fn dictate(&self, clip: &AudioClip, spec: &prompt::RewriteSpec) -> Result<Completion> {
        self.generate_within(
            &prompt::one_shot_system(spec),
            vec![Self::audio_part(clip), json!({"text": prompt::one_shot_user(spec)})],
            audio_timeout(clip.duration_ms),
        )
        .await
    }

    pub async fn warm_up(&self) {
        warm_host(&self.http, HOST).await;
    }
}

#[async_trait]
impl Transcriber for Gemini {
    fn name(&self) -> String {
        format!("{PROVIDER} {}", self.model)
    }

    async fn transcribe(&self, clip: &AudioClip, opts: &TranscribeOptions) -> Result<Transcript> {
        if self.model.contains("transcribe") {
            // Dedicated model: audio only, plus the vocabulary as a hint.
            let mut parts = vec![Self::audio_part(clip)];
            if !opts.vocabulary.is_empty() {
                parts.push(json!({"text": format!("Vocabulary: {}", opts.vocabulary.join(", "))}));
            }
            let c = self.generate_within("", parts, audio_timeout(clip.duration_ms)).await?;
            return Ok(Transcript { text: c.text.trim().to_string(), language: None, usage: c.usage });
        }
        let c = self
            .generate_within(
                &prompt::transcribe_system(opts.language.as_deref(), &opts.vocabulary),
                vec![Self::audio_part(clip), json!({"text": "Transcribe this audio."})],
                audio_timeout(clip.duration_ms),
            )
            .await?;
        Ok(Transcript {
            text: c.text.trim().to_string(),
            language: None,
            usage: c.usage,
        })
    }

    async fn warm(&self) {
        self.warm_up().await;
    }
}

#[async_trait]
impl ChatModel for Gemini {
    fn name(&self) -> String {
        format!("{PROVIDER} {}", self.model)
    }

    async fn complete(&self, system: &str, user: &str) -> Result<Completion> {
        self.generate(system, vec![json!({"text": user})]).await
    }

    async fn warm(&self) {
        self.warm_up().await;
    }
}
