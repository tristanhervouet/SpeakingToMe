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
    /// Opens the connection ahead of time (TLS handshake) while the user speaks.
    async fn warm(&self) {}
}

#[async_trait]
pub trait ChatModel: Send + Sync {
    fn name(&self) -> String;
    async fn complete(&self, system: &str, user: &str) -> Result<String>;
    async fn warm(&self) {}
}

/// Time allowed for a request about `audio_ms` of speech: generous, but a
/// stuck request must leave time for the fallback provider.
pub fn audio_timeout(audio_ms: u64) -> std::time::Duration {
    std::time::Duration::from_millis(12_000 + audio_ms / 2)
}

/// Any cheap request to the host, to open the connection; the answer is ignored.
pub(crate) async fn warm_host(http: &reqwest::Client, url: &str) {
    if let Ok(mut u) = reqwest::Url::parse(url) {
        u.set_path("/");
        u.set_query(None);
        let _ = http.head(u).timeout(std::time::Duration::from_secs(5)).send().await;
    }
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
