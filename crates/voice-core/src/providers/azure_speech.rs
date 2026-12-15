//! Azure Speech "fast transcription" with MAI-Transcribe (Microsoft AI).
//!
//! One synchronous multipart request: `audio` + a `definition` JSON that
//! selects the model through `enhancedMode`. A key belongs to one region;
//! with keys in several regions, the one that answered the warm-up fastest
//! is tried first and the others take over when it fails.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use reqwest::multipart::{Form, Part};
use serde_json::{Value, json};

use super::{TranscribeOptions, Transcriber, Transcript, Usage, audio_timeout, check, http_client};
use crate::audio::AudioClip;
use crate::{Error, Result};

const API_VERSION: &str = "2025-10-15";
pub const MAI_MODEL: &str = "MAI-Transcribe-2.5";

/// Regions where MAI-Transcribe is offered.
pub const MAI_REGIONS: [&str; 9] = [
    "swedencentral",
    "westeurope",
    "northeurope",
    "southeastasia",
    "centralindia",
    "eastus",
    "centralus",
    "westus",
    "westus2",
];

/// `https://<region>.api.cognitive.microsoft.com`
pub fn regional_endpoint(region: &str) -> String {
    format!("https://{region}.api.cognitive.microsoft.com")
}

/// The region a key belongs to: it is accepted there and refused (401) elsewhere.
pub async fn find_region(key: &str) -> Result<&'static str> {
    let http = reqwest::Client::builder().timeout(Duration::from_secs(10)).build()?;
    let mut set = tokio::task::JoinSet::new();
    for region in MAI_REGIONS {
        let (http, key) = (http.clone(), key.to_string());
        set.spawn(async move {
            let url = format!("{}/speechtotext/transcriptions?api-version={API_VERSION}&top=1", regional_endpoint(region));
            let resp = http.get(url).header("Ocp-Apim-Subscription-Key", key).send().await;
            (region, resp.map(|r| r.status().as_u16()))
        });
    }
    let mut network_error = None;
    while let Some(Ok((region, status))) = set.join_next().await {
        match status {
            Ok(200..=299) => return Ok(region),
            Ok(_) => {}
            Err(e) => network_error = Some(e),
        }
    }
    Err(match network_error {
        Some(e) => Error::Http(e),
        None => Error::Api { provider: "Azure", status: 401, body: "key refused in every MAI region".into() },
    })
}

struct Region {
    name: String,
    /// `https://...` without a trailing slash.
    endpoint: String,
    key: String,
}

pub struct MaiTranscriber {
    regions: Vec<Region>,
    model: String,
    http: reqwest::Client,
    /// Indexes of `regions`, fastest first (measured by `warm`).
    order: Mutex<Vec<usize>>,
    /// Region of the last answer, for the name shown in the log.
    last: Mutex<String>,
}

impl MaiTranscriber {
    /// One resource, by its endpoint (`https://<resource>.cognitiveservices.azure.com`
    /// or a regional one).
    pub fn new(endpoint: impl Into<String>, key: impl Into<String>, model: impl Into<String>) -> Self {
        let endpoint = endpoint.into().trim_end_matches('/').to_string();
        Self::build(vec![Region { name: endpoint.clone(), endpoint, key: key.into() }], model.into())
    }

    /// Keys in one or more regions: `(region, key)`, the first preferred until measured.
    pub fn regions(keys: &[(String, String)], model: impl Into<String>) -> Self {
        let regions = keys
            .iter()
            .map(|(r, k)| Region { name: r.clone(), endpoint: regional_endpoint(r), key: k.clone() })
            .collect();
        Self::build(regions, model.into())
    }

    fn build(regions: Vec<Region>, model: String) -> Self {
        let order = (0..regions.len()).collect();
        Self { regions, model, http: http_client(), order: Mutex::new(order), last: Mutex::new(String::new()) }
    }

    async fn transcribe_in(&self, region: &Region, clip: &AudioClip, opts: &TranscribeOptions) -> Result<Transcript> {
        let mut definition = json!({
            "enhancedMode": {
                "enabled": true,
                "model": self.model,
                // Dictation wants readable text, not fillers.
                "modelOptions": { "transcribeStyle": "clean" },
            },
        });
        if let Some(lang) = &opts.language {
            definition["locales"] = json!([lang]);
        }
        if !opts.vocabulary.is_empty() {
            definition["phraseList"] = json!({ "phrases": opts.vocabulary });
        }

        let file = Part::bytes(clip.wav.clone()).file_name("audio.wav").mime_str("audio/wav")?;
        let form = Form::new().part("audio", file).text("definition", definition.to_string());
        let url = format!("{}/speechtotext/transcriptions:transcribe?api-version={API_VERSION}", region.endpoint);
        let resp = self
            .http
            .post(url)
            .header("Ocp-Apim-Subscription-Key", &region.key)
            .timeout(audio_timeout(clip.duration_ms))
            .multipart(form)
            .send()
            .await?;
        let body: Value = check("Azure", resp).await?.json().await?;
        parse(&body, clip.duration_ms)
    }
}

/// The text of a fast transcription answer.
fn parse(body: &Value, audio_ms: u64) -> Result<Transcript> {
    let texts = |field: &str| -> Vec<String> {
        body[field].as_array().into_iter().flatten().filter_map(|p| p["text"].as_str().map(str::to_string)).collect()
    };
    if !body["combinedPhrases"].is_array() && !body["phrases"].is_array() {
        return Err(Error::BadResponse("Azure", body.to_string().chars().take(300).collect()));
    }
    let mut parts = texts("combinedPhrases");
    if parts.is_empty() {
        parts = texts("phrases");
    }
    Ok(Transcript {
        text: parts.join(" ").trim().to_string(),
        language: body["phrases"][0]["locale"].as_str().map(str::to_string),
        usage: Usage { audio_ms, ..Usage::default() },
    })
}

#[async_trait]
impl Transcriber for MaiTranscriber {
    fn name(&self) -> String {
        let last = self.last.lock().unwrap();
        if last.is_empty() { format!("Azure {}", self.model) } else { format!("Azure {} ({last})", self.model) }
    }

    async fn transcribe(&self, clip: &AudioClip, opts: &TranscribeOptions) -> Result<Transcript> {
        let order = self.order.lock().unwrap().clone();
        let mut last_error = Error::MissingKey("Azure");
        for i in order {
            let region = &self.regions[i];
            match self.transcribe_in(region, clip, opts).await {
                Ok(t) => {
                    *self.last.lock().unwrap() = region.name.clone();
                    return Ok(t);
                }
                Err(e) => last_error = e,
            }
        }
        Err(last_error)
    }

    /// Opens a connection to every region and puts the fastest first.
    async fn warm(&self) {
        let mut set = tokio::task::JoinSet::new();
        for (i, r) in self.regions.iter().enumerate() {
            let (http, url) = (self.http.clone(), format!("{}/", r.endpoint));
            set.spawn(async move {
                let t = Instant::now();
                let ok = http.head(url).timeout(Duration::from_secs(5)).send().await.is_ok();
                (i, if ok { t.elapsed() } else { Duration::MAX })
            });
        }
        let mut times = Vec::new();
        while let Some(Ok(t)) = set.join_next().await {
            times.push(t);
        }
        if times.len() == self.regions.len() {
            times.sort_by_key(|&(_, d)| d);
            *self.order.lock().unwrap() = times.into_iter().map(|(i, _)| i).collect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_combined_text() {
        let body = json!({
            "durationMilliseconds": 5300,
            "combinedPhrases": [{ "text": "Salut, ça va ?" }],
            "phrases": [{ "text": "Salut, ça va ?", "locale": "fr-FR" }],
        });
        let t = parse(&body, 5300).unwrap();
        assert_eq!(t.text, "Salut, ça va ?");
        assert_eq!(t.language.as_deref(), Some("fr-FR"));
        assert_eq!(t.usage.audio_ms, 5300);
    }

    /// Live check with real keys: AZURE_SPEECH_KEY and AZURE_SPEECH_ASIA_KEY.
    /// `cargo test -p voice-core live_regions -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn live_regions() {
        let keys: Vec<String> = ["AZURE_SPEECH_KEY", "AZURE_SPEECH_ASIA_KEY"]
            .iter()
            .filter_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
            .collect();
        let mut pairs = Vec::new();
        for k in &keys {
            let region = find_region(k).await.unwrap();
            println!("key found in {region}");
            pairs.push((region.to_string(), k.clone()));
        }
        assert!(find_region("not-a-key").await.is_err());
        let wav = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../bench/samples/court-fr.wav")).unwrap();
        let clip = AudioClip::from_wav_bytes(&wav).unwrap();
        let opts = TranscribeOptions::default();

        // Listed farthest first: the warm-up must put the closest first.
        pairs.reverse();
        let t = MaiTranscriber::regions(&pairs, MAI_MODEL);
        t.warm().await;
        let start = Instant::now();
        let out = t.transcribe(&clip, &opts).await.unwrap();
        println!("{} in {} ms: {}", t.name(), start.elapsed().as_millis(), out.text);

        // A refused key first: the next region takes over.
        let mut broken = vec![("swedencentral".to_string(), "bad-key".to_string())];
        broken.extend(pairs.iter().cloned());
        let t = MaiTranscriber::regions(&broken, MAI_MODEL);
        let out = t.transcribe(&clip, &opts).await.unwrap();
        println!("after a refused key, {}: {}", t.name(), out.text);
        assert!(!out.text.is_empty());
    }

    #[test]
    fn silence_is_empty_text_and_garbage_is_an_error() {
        assert_eq!(parse(&json!({ "combinedPhrases": [] }), 1000).unwrap().text, "");
        assert!(parse(&json!({ "error": "x" }), 1000).is_err());
    }
}
