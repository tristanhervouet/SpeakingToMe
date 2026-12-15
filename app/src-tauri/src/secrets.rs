//! API keys, encrypted with Windows DPAPI (tied to the Windows user account).
//! They never appear in `settings.json` and are never sent to the interface.

use serde::{Deserialize, Serialize};
use std::path::Path;

const FILE: &str = "keys.bin";

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Keys {
    pub mistral: String,
    pub gemini: String,
    /// Azure Speech (MAI-Transcribe): one key per region.
    pub azure: Vec<AzureKey>,
}

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
pub struct AzureKey {
    pub region: String,
    pub key: String,
}

impl Keys {
    pub fn get(&self, provider: &str) -> &str {
        match provider {
            "mistral" => &self.mistral,
            "gemini" => &self.gemini,
            _ => "",
        }
    }

    pub fn set(&mut self, provider: &str, value: String) -> Result<(), String> {
        match provider {
            "mistral" => self.mistral = value,
            "gemini" => self.gemini = value,
            _ => return Err("E:provider".into()),
        }
        Ok(())
    }

    pub fn any(&self) -> bool {
        !self.mistral.is_empty() || !self.gemini.is_empty() || !self.azure.is_empty()
    }

    /// Adds the key of a region, replacing the one it had.
    pub fn set_azure(&mut self, region: &str, key: String) {
        self.azure.retain(|k| k.region != region);
        self.azure.push(AzureKey { region: region.into(), key });
    }

    /// `(region, key)` pairs for the transcriber.
    pub fn azure_pairs(&self) -> Vec<(String, String)> {
        self.azure.iter().map(|k| (k.region.clone(), k.key.clone())).collect()
    }
}

pub(crate) fn dpapi(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CryptProtectData, CryptUnprotectData};
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        if protect {
            CryptProtectData(&input, None, None, None, None, 0, &mut out).ok()?;
        } else {
            CryptUnprotectData(&input, None, None, None, None, 0, &mut out).ok()?;
        }
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(out.pbData as *mut _)));
        Some(v)
    }
}

pub fn load(dir: &Path) -> Keys {
    std::fs::read(dir.join(FILE))
        .ok()
        .and_then(|blob| dpapi(&blob, false))
        .and_then(|plain| serde_json::from_slice(&plain).ok())
        .unwrap_or_default()
}

pub fn save(dir: &Path, keys: &Keys) -> Result<(), String> {
    let plain = serde_json::to_vec(keys).map_err(|e| e.to_string())?;
    let blob = dpapi(&plain, true).ok_or("E:dpapi")?;
    std::fs::write(dir.join(FILE), blob).map_err(|e| e.to_string())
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

/// The region of an Azure Speech key, found by asking each MAI region.
pub async fn azure_region(key: &str) -> Result<&'static str, String> {
    voice_core::providers::azure_speech::find_region(key).await.map_err(|e| match e {
        voice_core::Error::Api { status, .. } => format!("E:bad_key:{status}"),
        _ => "E:network".to_string(),
    })
}

/// Checks a key with a cheap authenticated call (model list).
pub async fn verify(provider: &str, key: &str) -> Result<(), String> {
    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;
    let req = match provider {
        "mistral" => http.get("https://api.mistral.ai/v1/models").bearer_auth(key),
        "gemini" => http
            .get("https://generativelanguage.googleapis.com/v1beta/models?pageSize=1")
            .header("x-goog-api-key", key),
        _ => return Err("E:provider".into()),
    };
    let resp = req.send().await.map_err(|_| "E:network".to_string())?;
    match resp.status().as_u16() {
        200..=299 => Ok(()),
        s @ (400 | 401 | 403) => Err(format!("E:bad_key:{s}")),
        s => Err(format!("HTTP {s}")),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn cleans_pasted_keys() {
        assert_eq!(super::clean_key("  abc123 \n"), "abc123");
        assert_eq!(super::clean_key("MISTRAL_API_KEY=\"abc123\""), "abc123");
        assert_eq!(super::clean_key("'abc=123'"), "abc=123");
    }

    #[test]
    fn one_azure_key_per_region() {
        let mut k = super::Keys::default();
        k.set_azure("swedencentral", "a".into());
        k.set_azure("southeastasia", "b".into());
        k.set_azure("swedencentral", "c".into());
        assert_eq!(k.azure_pairs(), vec![("southeastasia".into(), "b".into()), ("swedencentral".into(), "c".into())]);
        assert!(k.any());
    }
}
