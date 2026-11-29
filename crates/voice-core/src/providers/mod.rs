//! Provider abstraction: speech-to-text engines and chat models are interchangeable.

pub mod gemini;
pub mod openai_compat;

use async_trait::async_trait;

use crate::audio::AudioClip;
use crate::{Error, Result};

#[derive(Debug, Clone, Default)]
pub struct TranscribeOptions {
    /// `None` = automatic detection; otherwise an ISO 639-1 code.
    pub language: Option<String>,
    /// Terms the engine should recognise (names, jargon).
    pub vocabulary: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Transcript {
    pub text: String,
    /// Language reported by the engine, when it reports one.
    pub language: Option<String>,
}

#[async_trait]
pub trait Transcriber: Send + Sync {
    fn name(&self) -> String;
    async fn transcribe(&self, clip: &AudioClip, opts: &TranscribeOptions) -> Result<Transcript>;
}

#[async_trait]
pub trait ChatModel: Send + Sync {
    fn name(&self) -> String;
    async fn complete(&self, system: &str, user: &str) -> Result<String>;
}

pub(crate) fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .expect("HTTP client")
}

/// Turns a non-success response into an [`Error::Api`] with a short body.
pub(crate) async fn check(provider: &'static str, resp: reqwest::Response) -> Result<reqwest::Response> {
    let status = resp.status();
    if status.is_success() {
        return Ok(resp);
    }
    let raw = resp.text().await.unwrap_or_default();
    // Keep the human-readable message when the body is JSON, on a single line.
    let mut body = serde_json::from_str::<serde_json::Value>(&raw)
        .ok()
        .and_then(|v| {
            let m = &v["error"]["message"];
            let m = if m.is_string() { m } else { &v["detail"] };
            let m = if m.is_string() { m } else { &v["message"] };
            m.as_str().map(str::to_string)
        })
        .unwrap_or(raw)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if body.len() > 600 {
        let mut cut = 600;
        while !body.is_char_boundary(cut) {
            cut -= 1;
        }
        body.truncate(cut);
        body.push('…');
    }
    Err(Error::Api {
        provider,
        status: status.as_u16(),
        body,
    })
}
