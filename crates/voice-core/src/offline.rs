//! Offline speech recognition with Telegram's tinyasr (Apache 2.0): the
//! fallback when there is no network or every online engine fails.
//!
//! The models are not shipped: the user downloads, from the settings, the
//! languages they speak. One file serves several languages (French and
//! German, English and Spanish...). The files come from Telegram's Hugging
//! Face page at a fixed revision and are checked against their SHA-256.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use async_trait::async_trait;
use sha2::{Digest, Sha256};

use crate::audio::AudioClip;
use crate::providers::{TranscribeOptions, Transcriber, Transcript, Usage};
use crate::{Error, Result};

/// The Hugging Face revision the files and checksums below come from.
const REVISION: &str = "0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239";

/// A file to download: its name without `.gz`, its gzip size and checksum.
pub struct File {
    pub name: &'static str,
    pub size: u64,
    sha256: &'static str,
}

/// A recognition model and the languages it knows.
pub struct Pack {
    pub file: File,
    pub languages: &'static [&'static str],
}

/// Needed by every pack: voice detection, paragraphs, language detection.
const COMMON: [File; 3] = [
    File {
        name: "silero_vad.onnx",
        size: 1_936_861,
        sha256: "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13",
    },
    File {
        name: "tinypar.tpar",
        size: 714_826,
        sha256: "cc84c450dd4e4fd84932e09f1e4154cced22ce2026a2e949d26ceeca072a4d50",
    },
    File {
        name: "tinylid.bin",
        size: 3_877_996,
        sha256: "40237963d6012b31ac8a62a3efe887f0a1a1a07ed6dd99bf0b3e48b739029876",
    },
];

/// The packs of the languages the app offers for dictation.
pub const PACKS: [Pack; 7] = [
    Pack {
        file: File {
            name: "fr-de.tzf",
            size: 32_274_593,
            sha256: "bad824503ae2250abab9004e36e863746e540209e01200a2294314e185a6b226",
        },
        languages: &["fr", "de"],
    },
    Pack {
        file: File {
            name: "en-es-it-pt.tzf",
            size: 32_201_841,
            sha256: "7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20",
        },
        languages: &["en", "es", "it", "pt"],
    },
    Pack {
        file: File {
            name: "nl-sv-no-da-is-af.tzf",
            size: 38_278_216,
            sha256: "f3953e13b986071c11fc333ae6d9ca973fc0a67e9364fb5203e4ac7082e8d234",
        },
        languages: &["nl"],
    },
    Pack {
        file: File {
            name: "pl-cs-sk.tzf",
            size: 31_813_763,
            sha256: "66ecf9a7b787e9dc77e8b1eb56357e38f309101ea8c531825b34961f8da891fd",
        },
        languages: &["pl"],
    },
    Pack {
        file: File {
            name: "ja.tzf",
            size: 38_764_152,
            sha256: "a45ae9ceefd835f445129186d305162ee40a2c7603b2c8bd762e4a51cbb303d7",
        },
        languages: &["ja"],
    },
    Pack {
        file: File {
            name: "zh.tzf",
            size: 37_248_428,
            sha256: "533cd1ccf30fc6f4e0308dfa81f80f0323bacc51a927c1850a24e7a8e176bb59",
        },
        languages: &["zh"],
    },
    Pack {
        file: File {
            name: "ar.tzf",
            size: 31_288_180,
            sha256: "ab77dcb6a17fd2b4b0d0ecf1534f6b1147ab28dbabcd6e5a4c4340bdd5eeb4e3",
        },
        languages: &["ar"],
    },
];

/// Bonus given to the dictionary's words: enough to fix a name heard almost
/// right, not so much that it is heard everywhere (tested on the bench).
const VOCABULARY_SCORE: f32 = 2.5;

fn base(lang: &str) -> &str {
    lang.split(['-', '_']).next().unwrap_or(lang)
}

/// The pack that recognises this language.
pub fn pack_for(lang: &str) -> Option<&'static Pack> {
    let lang = base(lang);
    PACKS.iter().find(|p| p.languages.contains(&lang))
}

fn installed_pack(dir: &Path, pack: &Pack) -> bool {
    dir.join(pack.file.name).is_file() && COMMON.iter().all(|f| dir.join(f.name).is_file())
}

/// The languages that can be recognised offline with the files in `dir`.
pub fn installed_languages(dir: &Path) -> Vec<String> {
    PACKS
        .iter()
        .filter(|p| installed_pack(dir, p))
        .flat_map(|p| p.languages.iter().map(|l| l.to_string()))
        .collect()
}

/// What downloading this language costs: the pack, plus the shared files the
/// first time (gzip bytes).
pub fn download_size(dir: &Path, lang: &str) -> u64 {
    let Some(pack) = pack_for(lang) else { return 0 };
    let common: u64 = COMMON.iter().filter(|f| !dir.join(f.name).is_file()).map(|f| f.size).sum();
    let own = if dir.join(pack.file.name).is_file() { 0 } else { pack.file.size };
    common + own
}

/// Downloads what `lang` needs into `dir`. `progress(done, total)` is called
/// as the bytes arrive. Every file is checked, unpacked to a temporary name,
/// then renamed: an interrupted download leaves nothing half written.
pub async fn download(dir: &Path, lang: &str, progress: impl Fn(u64, u64) + Send + Sync) -> Result<()> {
    let pack = pack_for(lang).ok_or_else(|| Error::Local(format!("no offline model for {lang}")))?;
    std::fs::create_dir_all(dir).map_err(|e| Error::Local(e.to_string()))?;
    let files: Vec<&File> =
        COMMON.iter().chain([&pack.file]).filter(|f| !dir.join(f.name).is_file()).collect();
    let total: u64 = files.iter().map(|f| f.size).sum();
    let client = crate::providers::client_builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(Error::Http)?;
    let mut done = 0;
    progress(0, total);
    for f in files {
        let url =
            format!("https://huggingface.co/TelegramMessenger/TinyASR/resolve/{REVISION}/models/{}.gz", f.name);
        let mut resp = client.get(&url).send().await?;
        if !resp.status().is_success() {
            return Err(Error::Api { provider: "huggingface", status: resp.status().as_u16(), body: url });
        }
        let mut gz = Vec::with_capacity(f.size as usize);
        while let Some(chunk) = resp.chunk().await? {
            gz.extend_from_slice(&chunk);
            progress(done + gz.len() as u64, total);
        }
        done += gz.len() as u64;
        let sum: String = Sha256::digest(&gz).iter().map(|b| format!("{b:02x}")).collect();
        if sum != f.sha256 {
            return Err(Error::Local(format!("{}: checksum mismatch", f.name)));
        }
        let (dir, name) = (dir.to_path_buf(), f.name);
        tokio::task::spawn_blocking(move || unpack(&gz, &dir, name))
            .await
            .map_err(|e| Error::Local(e.to_string()))??;
    }
    progress(total, total);
    Ok(())
}

fn unpack(gz: &[u8], dir: &Path, name: &str) -> Result<()> {
    let mut raw = Vec::new();
    flate2::read::GzDecoder::new(gz).read_to_end(&mut raw).map_err(|e| Error::Local(e.to_string()))?;
    let part = dir.join(format!("{name}.part"));
    std::fs::write(&part, raw).map_err(|e| Error::Local(e.to_string()))?;
    std::fs::rename(&part, dir.join(name)).map_err(|e| Error::Local(e.to_string()))
}

/// Deletes the pack of `lang` (and the languages that share it); the shared
/// files go with the last pack.
pub fn remove(dir: &Path, lang: &str) -> Result<()> {
    let pack = pack_for(lang).ok_or_else(|| Error::Local(format!("no offline model for {lang}")))?;
    let _ = std::fs::remove_file(dir.join(pack.file.name));
    if !PACKS.iter().any(|p| dir.join(p.file.name).is_file()) {
        for f in &COMMON {
            let _ = std::fs::remove_file(dir.join(f.name));
        }
    }
    Ok(())
}

/// Recognises speech on this device with the downloaded packs. The model in
/// use stays loaded (about 120 MB of memory) until another one is needed.
pub struct LocalTranscriber {
    dir: PathBuf,
    loaded: Mutex<Option<(&'static str, Arc<tinyasr::Models>)>>,
    lid: OnceLock<Option<Arc<tinyasr::lid::Model>>>,
}

impl LocalTranscriber {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into(), loaded: Mutex::new(None), lid: OnceLock::new() }
    }

    /// Frees the model in memory (before its file is deleted).
    pub fn unload(&self) {
        *self.loaded.lock().unwrap() = None;
    }

    /// Whether at least one language is installed.
    pub fn available(&self) -> bool {
        !installed_languages(&self.dir).is_empty()
    }

    fn models(&self, pack: &'static Pack) -> Result<Arc<tinyasr::Models>> {
        let mut loaded = self.loaded.lock().unwrap();
        if let Some((name, m)) = loaded.as_ref()
            && *name == pack.file.name
        {
            return Ok(m.clone());
        }
        *loaded = None; // free the old model before loading the new one
        let d = &self.dir;
        let mut m = tinyasr::Models::load_file(d.join(pack.file.name), d.join("silero_vad.onnx"))
            .map_err(|e| Error::Local(e.to_string()))?;
        m.set_para_file(Some(&d.join("tinypar.tpar"))).map_err(|e| Error::Local(e.to_string()))?;
        m.set_threads(threads());
        let m = Arc::new(m);
        *loaded = Some((pack.file.name, m.clone()));
        Ok(m)
    }

    fn lid(&self) -> Option<Arc<tinyasr::lid::Model>> {
        if !self.dir.join("tinylid.bin").is_file() {
            return None;
        }
        self.lid
            .get_or_init(|| {
                let mut m = tinyasr::lid::Model::from_file(self.dir.join("tinylid.bin")).ok()?;
                if let Ok(vad) = std::fs::read(self.dir.join("silero_vad.onnx")) {
                    let _ = m.set_vad(&vad);
                }
                m.set_threads(threads());
                Some(Arc::new(m))
            })
            .clone()
    }

    /// The language to recognise in: the one asked for if installed, else the
    /// one heard among the installed ones.
    fn language(&self, asked: Option<&str>, pcm: &[f32]) -> Result<String> {
        let installed = installed_languages(&self.dir);
        if let Some(lang) = asked.map(base).filter(|l| installed.iter().any(|i| i == l)) {
            return Ok(lang.to_string());
        }
        match installed.as_slice() {
            [] => Err(Error::Local("no language downloaded".into())),
            [one] => Ok(one.clone()),
            many => {
                let candidates: Vec<&str> = many.iter().map(String::as_str).collect();
                let heard = self.lid().and_then(|m| m.detect(pcm, &candidates)).map(|(l, _)| base(&l).to_string());
                Ok(heard.filter(|l| installed.contains(l)).unwrap_or_else(|| many[0].clone()))
            }
        }
    }

    fn recognise(&self, pcm: &[f32], opts: &TranscribeOptions) -> Result<Transcript> {
        let lang = self.language(opts.language.as_deref(), pcm)?;
        let pack = pack_for(&lang).ok_or_else(|| Error::Local(format!("no offline model for {lang}")))?;
        let models = self.models(pack)?;
        let mut t = tinyasr::Transcription::new(&models, &lang, tinyasr::DEFAULT_BEAM).map_err(Error::Local)?;
        let words: Vec<&str> = opts.vocabulary.iter().map(String::as_str).collect();
        if !words.is_empty() {
            t.set_context_phrases(&words, VOCABULARY_SCORE);
        }
        t.push(pcm);
        t.finish();
        let mut text = String::new();
        for piece in t.by_ref() {
            let piece = join(&piece);
            if piece.is_empty() {
                continue;
            }
            // Pieces that start a paragraph begin with a line break.
            if !text.is_empty() && !piece.starts_with('\n') {
                text.push(' ');
            }
            text.push_str(&piece);
        }
        Ok(Transcript { text: text.trim().to_string(), language: Some(lang), usage: Usage::default() })
    }
}

fn threads() -> usize {
    std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 4))
}

/// The words of a piece, with spaces except where a word joins the previous one.
fn join(words: &[tinyasr::Word]) -> String {
    let mut s = String::new();
    for w in words {
        if !w.join && !s.is_empty() && !s.ends_with('\n') {
            s.push(' ');
        }
        s.push_str(&w.text);
    }
    s
}

/// 16 kHz mono samples of a clip (clips are always 16 kHz mono 16-bit).
fn samples(clip: &AudioClip) -> Result<Vec<f32>> {
    let mut r = hound::WavReader::new(std::io::Cursor::new(&clip.wav)).map_err(|e| Error::Audio(e.to_string()))?;
    let spec = r.spec();
    let mut pcm: Vec<f32> = r.samples::<i16>().map(|s| s.map(|s| s as f32 / 32768.0)).collect::<std::result::Result<_, _>>().map_err(|e| Error::Audio(e.to_string()))?;
    if spec.channels > 1 {
        pcm = crate::audio::downmix(&pcm, spec.channels);
    }
    if spec.sample_rate != tinyasr::SAMPLE_RATE {
        pcm = crate::audio::resample(&pcm, spec.sample_rate, tinyasr::SAMPLE_RATE);
    }
    Ok(pcm)
}

#[async_trait]
impl Transcriber for Arc<LocalTranscriber> {
    fn name(&self) -> String {
        "tinyasr (offline)".into()
    }

    async fn transcribe(&self, clip: &AudioClip, opts: &TranscribeOptions) -> Result<Transcript> {
        let pcm = samples(clip)?;
        let (me, opts) = (self.clone(), opts.clone());
        tokio::task::spawn_blocking(move || me.recognise(&pcm, &opts)).await.map_err(|e| Error::Local(e.to_string()))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_spoken_language_has_a_pack() {
        for lang in ["fr", "en", "es", "de", "it", "pt", "nl", "pl", "ja", "zh", "ar", "pt-BR"] {
            assert!(pack_for(lang).is_some(), "{lang}");
        }
        assert_eq!(pack_for("de").unwrap().file.name, "fr-de.tzf");
        assert!(pack_for("xx").is_none());
    }

    #[test]
    fn nothing_installed_in_an_empty_folder() {
        let dir = std::env::temp_dir().join("stm-offline-empty");
        assert!(installed_languages(&dir).is_empty());
        let first = download_size(&dir, "fr");
        assert_eq!(first, 32_274_593 + 1_936_861 + 714_826 + 3_877_996);
    }
}
