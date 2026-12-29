//! Builds providers from environment variables (the app will use DPAPI instead).

use std::sync::Arc;

use anyhow::{Context, bail};
use serde_json::Value;
use voice_core::pipeline::Pipeline;
use voice_core::providers::azure_speech::MaiTranscriber;
use voice_core::providers::gemini::Gemini;
use voice_core::providers::openai_compat::{OpenAiChat, OpenAiTranscriber};
use voice_core::providers::{ChatModel, Transcriber};

fn var(name: &str, default: &str) -> String {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty()).unwrap_or_else(|| default.to_string())
}

fn key(name: &str) -> anyhow::Result<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .with_context(|| format!("{name} is not set (add it to .env)"))
}

pub fn mistral_key() -> anyhow::Result<String> {
    key("MISTRAL_API_KEY")
}
fn fireworks_key() -> anyhow::Result<String> {
    key("FIREWORKS_API_KEY")
}
fn gemini_key() -> anyhow::Result<String> {
    key("GEMINI_API_KEY").or_else(|_| key("GOOGLE_API_KEY")).context("GEMINI_API_KEY is not set (add it to .env)")
}

fn gemini() -> anyhow::Result<Arc<Gemini>> {
    let thinking = std::env::var("GEMINI_THINKING_LEVEL").unwrap_or_else(|_| "minimal".into());
    let thinking = (!thinking.is_empty() && thinking != "none").then_some(thinking);
    Ok(Arc::new(Gemini::new(gemini_key()?, var("GEMINI_MODEL", "gemini-flash-latest"), thinking)))
}

pub fn transcriber(name: &str) -> anyhow::Result<Arc<dyn Transcriber>> {
    Ok(match name {
        "mistral" => Arc::new(OpenAiTranscriber::mistral(
            mistral_key()?,
            var("MISTRAL_STT_MODEL", "voxtral-mini-transcribe-3-1"),
        )),
        "fireworks" => Arc::new(OpenAiTranscriber::fireworks(
            fireworks_key()?,
            var(
                "FIREWORKS_STT_URL",
                "https://audio-prod.us-virginia-1.direct.fireworks.ai/v1/audio/transcriptions",
            ),
            var("FIREWORKS_STT_MODEL", "whisper-v3-turbo"),
        )),
        "voxtral-small" => Arc::new(OpenAiTranscriber::mistral(
            mistral_key()?,
            var("MISTRAL_STT_SMALL_MODEL", "voxtral-small-transcribe-3"),
        )),
        "mai" | "mai-2.5" => Arc::new(MaiTranscriber::new(
            key("AZURE_SPEECH_ENDPOINT")?,
            key("AZURE_SPEECH_KEY")?,
            var("MAI_STT_MODEL", "MAI-Transcribe-2.5"),
        )),
        "mai-asia" => Arc::new(MaiTranscriber::new(
            key("AZURE_SPEECH_ASIA_ENDPOINT")?,
            key("AZURE_SPEECH_ASIA_KEY")?,
            var("MAI_STT_MODEL", "MAI-Transcribe-2.5"),
        )),
        "mai-2" => Arc::new(MaiTranscriber::new(
            key("AZURE_SPEECH_ENDPOINT")?,
            key("AZURE_SPEECH_KEY")?,
            "MAI-Transcribe-2",
        )),
        "gemini" => gemini()?,
        "gemini-transcribe" => Arc::new(Gemini::new(
            gemini_key()?,
            var("GEMINI_STT_MODEL", "gemini-3.5-transcribe"),
            None,
        )),
        other => bail!(
            "unknown speech-to-text provider '{other}' (mistral, voxtral-small, fireworks, mai, mai-asia, mai-2, gemini, gemini-transcribe)"
        ),
    })
}

pub fn chat(name: &str) -> anyhow::Result<Arc<dyn ChatModel>> {
    Ok(match name {
        "mistral" => Arc::new(OpenAiChat::mistral(
            mistral_key()?,
            var("MISTRAL_CHAT_MODEL", "mistral-medium-latest"),
        )),
        "fireworks" => Arc::new(OpenAiChat::fireworks(
            fireworks_key()?,
            var("FIREWORKS_CHAT_MODEL", "accounts/fireworks/models/inkling-2-mini"),
        )),
        "mistral-small" => Arc::new(OpenAiChat::mistral(
            mistral_key()?,
            var("MISTRAL_SMALL_CHAT_MODEL", "mistral-small-latest"),
        )),
        "azure" => Arc::new(OpenAiChat::azure(
            &key("AZURE_SPEECH_ENDPOINT")?,
            key("AZURE_SPEECH_KEY")?,
            var("AZURE_CHAT_DEPLOYMENT", "gpt-5.4-mini"),
        )),
        "azure-asia" => Arc::new(OpenAiChat::azure(
            &key("AZURE_SPEECH_ASIA_ENDPOINT")?,
            key("AZURE_SPEECH_ASIA_KEY")?,
            var("AZURE_CHAT_DEPLOYMENT", "gpt-5.4-mini"),
        )),
        "azure-luna" => Arc::new(OpenAiChat::azure(
            &key("AZURE_SPEECH_ENDPOINT")?,
            key("AZURE_SPEECH_KEY")?,
            var("AZURE_LUNA_DEPLOYMENT", "gpt-6-luna"),
        )),
        "azure-luna-asia" => Arc::new(OpenAiChat::azure(
            &key("AZURE_SPEECH_ASIA_ENDPOINT")?,
            key("AZURE_SPEECH_ASIA_KEY")?,
            var("AZURE_LUNA_DEPLOYMENT", "gpt-6-luna"),
        )),
        "gemini" => gemini()?,
        other => bail!(
            "unknown chat provider '{other}' (mistral, mistral-small, azure, azure-asia, azure-luna, azure-luna-asia, fireworks, gemini)"
        ),
    })
}

/// `mistral`, `fireworks+mistral`, `gemini-1shot`...
pub fn pipeline(spec: &str) -> anyhow::Result<Pipeline> {
    let spec = spec.trim();
    if spec == "gemini-1shot" {
        return Ok(Pipeline::GeminiOneShot(gemini()?));
    }
    let (stt, llm) = spec.split_once('+').unwrap_or((spec, spec));
    Ok(Pipeline::TwoStep {
        transcriber: transcriber(stt.trim())?,
        rewriters: vec![chat(llm.trim())?],
    })
}

async fn get_json(req: reqwest::RequestBuilder) -> anyhow::Result<Value> {
    let resp = req.send().await?;
    let status = resp.status();
    let body = resp.text().await?;
    if !status.is_success() {
        bail!("HTTP {status}: {}", body.chars().take(300).collect::<String>());
    }
    Ok(serde_json::from_str(&body)?)
}

fn print_ids(title: &str, ids: impl Iterator<Item = String>, keep: &[&str]) {
    let mut ids: Vec<String> = ids
        .filter(|id| keep.is_empty() || keep.iter().any(|k| id.to_lowercase().contains(k)))
        .collect();
    ids.sort();
    ids.dedup();
    println!("\n== {title} ({}) ==", ids.len());
    for id in ids {
        println!("  {id}");
    }
}

pub async fn list_models() -> anyhow::Result<()> {
    let http = reqwest::Client::new();

    match mistral_key() {
        Ok(k) => match get_json(http.get("https://api.mistral.ai/v1/models").bearer_auth(k)).await {
            Ok(v) => print_ids(
                "Mistral (voxtral, small, medium)",
                v["data"].as_array().into_iter().flatten().filter_map(|m| m["id"].as_str().map(String::from)),
                &["voxtral", "small", "medium"],
            ),
            Err(e) => println!("\n== Mistral ==\n  error: {e}"),
        },
        Err(e) => println!("\n== Mistral ==\n  {e}"),
    }

    match fireworks_key() {
        Ok(k) => match get_json(http.get("https://api.fireworks.ai/inference/v1/models").bearer_auth(k)).await {
            Ok(v) => print_ids(
                "Fireworks (serverless)",
                v["data"].as_array().into_iter().flatten().filter_map(|m| m["id"].as_str().map(String::from)),
                &[],
            ),
            Err(e) => println!("\n== Fireworks ==\n  error: {e}"),
        },
        Err(e) => println!("\n== Fireworks ==\n  {e}"),
    }

    match gemini_key() {
        Ok(k) => match get_json(
            http.get("https://generativelanguage.googleapis.com/v1beta/models?pageSize=1000")
                .header("x-goog-api-key", k),
        )
        .await
        {
            Ok(v) => print_ids(
                "Gemini (flash, transcribe, audio)",
                v["models"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|m| m["name"].as_str().map(|n| n.trim_start_matches("models/").to_string())),
                &["flash", "transcri", "audio", "speech"],
            ),
            Err(e) => println!("\n== Gemini ==\n  error: {e}"),
        },
        Err(e) => println!("\n== Gemini ==\n  {e}"),
    }
    Ok(())
}
