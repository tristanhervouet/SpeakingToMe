//! Provider abstraction: speech-to-text engines and chat models are interchangeable.

pub mod azure_speech;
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
    pub usage: Usage,
}

/// What a request consumed, as reported by the provider (to estimate costs).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    /// Audio billed by the minute (speech-to-text engines priced by duration).
    pub audio_ms: u64,
    pub input_tokens: u64,
    /// Including the model's thinking tokens.
    pub output_tokens: u64,
}

impl std::ops::AddAssign for Usage {
    fn add_assign(&mut self, o: Self) {
        self.audio_ms += o.audio_ms;
        self.input_tokens += o.input_tokens;
        self.output_tokens += o.output_tokens;
    }
}

/// Answer of a chat model.
#[derive(Debug, Clone)]
pub struct Completion {
    pub text: String,
    pub usage: Usage,
}

/// Token counts of an OpenAI-style `usage` object.
pub(crate) fn token_usage(u: &serde_json::Value) -> Usage {
    Usage {
        audio_ms: 0,
        input_tokens: u["prompt_tokens"].as_u64().unwrap_or(0),
        output_tokens: u["completion_tokens"].as_u64().unwrap_or(0),
    }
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
    async fn complete(&self, system: &str, user: &str) -> Result<Completion>;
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

/// A client builder that can reach the providers on every platform.
pub(crate) fn client_builder() -> reqwest::ClientBuilder {
    let builder = reqwest::Client::builder();
    // reqwest checks certificates with the platform verifier, which on
    // Android needs a Java context set up through JNI. The keyboard does not
    // need the user's own certificates: Mozilla's root store is enough.
    #[cfg(target_os = "android")]
    let builder = {
        let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
        let mut tls = rustls::ClientConfig::builder().with_root_certificates(roots).with_no_client_auth();
        tls.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
        builder.tls_backend_preconfigured(tls)
    };
    builder
}

pub(crate) fn http_client() -> reqwest::Client {
    client_builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .expect("HTTP client")
}

/// Accepts a key pasted with extras: spaces, quotes, or a whole
/// `MISTRAL_API_KEY=...` line from a `.env` file.
pub fn clean_key(raw: &str) -> String {
    let mut k = raw.trim();
    if let Some((name, value)) = k.split_once('=') {
        if !name.is_empty() && name.chars().all(|c| c.is_ascii_uppercase() || c == '_') {
            k = value.trim();
        }
    }
    k.trim_matches(|c| c == '"' || c == '\'' || c == '`').trim().to_string()
}

/// Checks a Mistral or Gemini key with a cheap authenticated call (the model
/// list). A refused key is an [`Error::Api`] with its status (401 or 403).
pub async fn verify_key(provider: &str, key: &str) -> Result<()> {
    let http = client_builder().timeout(std::time::Duration::from_secs(15)).build()?;
    let (name, req) = match provider {
        "mistral" => ("Mistral", http.get("https://api.mistral.ai/v1/models").bearer_auth(key)),
        "gemini" => (
            "Gemini",
            http.get("https://generativelanguage.googleapis.com/v1beta/models?pageSize=1").header("x-goog-api-key", key),
        ),
        _ => return Err(crate::Error::BadResponse("key check", format!("unknown provider {provider}"))),
    };
    let resp = req.send().await?;
    // Gemini answers 400 to a malformed key: a refusal all the same.
    let status = resp.status().as_u16();
    if status == 400 {
        return Err(crate::Error::Api { provider: name, status: 401, body: "key refused".into() });
    }
    check(name, resp).await.map(|_| ())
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
