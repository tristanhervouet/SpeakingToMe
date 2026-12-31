//! Offline recognition on the bench samples, with the real models.
//!
//! Ignored by default: the first run downloads French (about 39 MB) into
//! `target/tinyasr-models`. Run with:
//!   cargo test -p voice-core --release --test offline_live -- --ignored --nocapture

use std::path::PathBuf;
use std::sync::Arc;

use voice_core::audio::AudioClip;
use voice_core::offline::{self, LocalTranscriber};
use voice_core::providers::{TranscribeOptions, Transcriber};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn sample(name: &str) -> AudioClip {
    AudioClip::from_wav_bytes(&std::fs::read(root().join("bench/samples").join(name)).unwrap()).unwrap()
}

#[tokio::test]
#[ignore]
async fn downloads_french_and_recognises_it() {
    let dir = root().join("target/tinyasr-models");
    if !offline::installed_languages(&dir).contains(&"fr".to_string()) {
        offline::download(&dir, "fr", |done, total| {
            if done == total {
                println!("downloaded {total} bytes");
            }
        })
        .await
        .unwrap();
    }
    assert_eq!(offline::download_size(&dir, "de"), 0, "German comes with French");
    let local = Arc::new(LocalTranscriber::new(&dir));
    assert!(local.available());

    let opts = TranscribeOptions { language: Some("fr".into()), vocabulary: Vec::new() };
    let t = local.transcribe(&sample("court-fr.wav"), &opts).await.unwrap();
    println!("{}", t.text);
    assert_eq!(t.text, "Salut, est-ce que tu es dispo demain midi pour déjeuner?");
    assert_eq!(t.language.as_deref(), Some("fr"));

    // The dictionary's names are favoured.
    let opts = TranscribeOptions {
        language: None,
        vocabulary: vec!["Tristan Hervouet".into(), "WinPaste".into(), "Linguise".into()],
    };
    let t = local.transcribe(&sample("noms-propres.wav"), &opts).await.unwrap();
    println!("{}", t.text);
    assert!(t.text.contains("Tristan Hervouet"), "{}", t.text);
}
