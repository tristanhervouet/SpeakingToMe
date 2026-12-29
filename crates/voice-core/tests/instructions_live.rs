//! Spoken instructions against the real rewrite model (Mistral Medium, as in
//! the app). They call the API, so they are ignored by default:
//!
//!   cargo test -p voice-core --test instructions_live -- --ignored
//!
//! The key comes from MISTRAL_API_KEY, or from the .env file at the repo root.

use std::sync::Arc;

use async_trait::async_trait;
use voice_core::audio::AudioClip;
use voice_core::dictionary::Dictionary;
use voice_core::instructions::{Instruction, instruction, transform_system, transform_user};
use voice_core::pipeline::{DictationSettings, Pipeline};
use voice_core::prompt::{Context, Level, Style, Surrounding, clean_model_output};
use voice_core::providers::openai_compat::OpenAiChat;
use voice_core::providers::{ChatModel, TranscribeOptions, Transcriber, Transcript, Usage};

fn key() -> String {
    if let Ok(k) = std::env::var("MISTRAL_API_KEY") {
        return k;
    }
    let env = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../.env")).expect("no .env");
    env.lines()
        .find_map(|l| l.strip_prefix("MISTRAL_API_KEY="))
        .map(|k| k.trim().trim_matches('"').to_string())
        .expect("MISTRAL_API_KEY not in .env")
}

fn model() -> OpenAiChat {
    OpenAiChat::mistral(key(), "mistral-medium-latest")
}

/// What the app does for "plus court" & co.: the instruction recognised from
/// the words spoken, then applied to the text.
async fn apply(said: &str, text: &str) -> String {
    let instruction = instruction(said).unwrap_or_else(|| panic!("not an instruction: {said}"));
    let out = model().complete(&transform_system(&instruction, &[]), &transform_user(text)).await.unwrap();
    let out = clean_model_output(&out.text);
    println!("--- {said}\n{out}");
    out
}

const SHOPPING: &str = "Est-ce que tu pourrais faire des courses et acheter des gâteaux, des légumes et de la viande ?";

fn items(out: &str) -> Vec<&str> {
    out.lines().filter(|l| l.trim_start().starts_with("- ")).collect()
}

#[tokio::test]
#[ignore]
async fn a_bulleted_list() {
    for said in ["En liste à puces.", "Transforme ça en liste à puces.", "Mets-le sous forme de liste."] {
        let out = apply(said, SHOPPING).await;
        let items = items(&out);
        assert!(items.len() >= 3, "{said}: three items expected\n{out}");
        for item in &items {
            assert!(!item.trim_end().ends_with(['?', ',', ';']), "{said}: punctuation left on an item\n{out}");
        }
        assert!(!out.to_lowercase().contains("liste à puces"), "{said}: the instruction was written\n{out}");
        assert!(out.contains("gâteaux") && out.contains("légumes") && out.contains("viande"));
        // The question that introduces the items is kept, as a line of its own.
        let intro = out.lines().next().unwrap_or("");
        assert!(!intro.starts_with("- ") && intro.trim_end().ends_with(':'), "{said}: introduction lost\n{out}");
    }
}

#[tokio::test]
#[ignore]
async fn shorter() {
    let text = "Je voulais simplement te dire que, malheureusement, à cause des embouteillages qui sont vraiment \
                très importants ce matin sur l'autoroute, je risque d'arriver avec un peu de retard à la réunion.";
    let out = apply("Plus court.", text).await;
    assert!(out.chars().count() < text.chars().count() * 3 / 4, "not much shorter\n{out}");
    assert!(out.to_lowercase().contains("retard"));
}

#[tokio::test]
#[ignore]
async fn more_formal() {
    let out = apply("Rends ça plus formel.", "Salut, tu peux m'envoyer le fichier ce soir ?").await;
    assert!(out.to_lowercase().contains("vous"), "formal French uses vous\n{out}");
    assert!(out.trim_end().ends_with('?'), "the question mark is kept\n{out}");
    assert!(!out.to_lowercase().starts_with("salut"));
}

#[tokio::test]
#[ignore]
async fn upper_case() {
    let out = apply("Mets tout en majuscules.", "Réunion demain à 15h avec Paul.").await;
    assert_eq!(out.trim(), "RÉUNION DEMAIN À 15H AVEC PAUL.", "{out}");
}

#[tokio::test]
#[ignore]
async fn translated_afterwards() {
    assert_eq!(instruction("Traduis en anglais."), Some(Instruction::Translate("English")));
    let out = apply("Traduis en anglais.", "Je préfère les téléphones Apple aux téléphones Android.").await;
    let low = out.to_lowercase();
    assert!(low.contains("prefer") && low.contains("apple") && low.contains("android"), "{out}");
    assert!(!low.contains("préfère"));
}

/// Hears a fixed text, as the speech-to-text engine would.
struct Says(&'static str);
#[async_trait]
impl Transcriber for Says {
    fn name(&self) -> String {
        "azure test".into()
    }
    async fn transcribe(&self, _: &AudioClip, _: &TranscribeOptions) -> voice_core::Result<Transcript> {
        Ok(Transcript { text: self.0.into(), language: Some("fr".into()), usage: Usage::default() })
    }
}

async fn dictate(heard: &'static str) -> String {
    dictate_in(heard, None, None).await
}

async fn dictate_in(heard: &'static str, context: Option<Context>, field: Option<Surrounding>) -> String {
    let p = Pipeline::TwoStep { transcriber: Arc::new(Says(heard)), rewriters: vec![Arc::new(model())] };
    let settings = DictationSettings {
        style: Style::Formal,
        level: Level::Clean,
        language: None,
        dictionary: Dictionary::parse(""),
        context,
        surrounding: field,
        rewrite_sentence: false,
        instructions: String::new(),
        voice_commands: true,
    };
    let clip = AudioClip::from_mono_16k(&vec![0.1; 16_000]).unwrap();
    let out = p.run(&clip, &settings).await.unwrap().final_text;
    println!("--- {heard}\n{out}");
    out
}

#[tokio::test]
#[ignore]
async fn translated_while_dictating() {
    for heard in [
        "En anglais, je préfère les téléphones Apple aux téléphones Android.",
        "En anglais : je préfère les téléphones Apple aux téléphones Android.",
        "Traduis en anglais je préfère les téléphones Apple aux téléphones Android.",
    ] {
        let out = dictate(heard).await;
        let low = out.to_lowercase();
        assert!(low.contains("prefer") && low.contains("apple"), "{heard}\n{out}");
        assert!(!low.contains("anglais") && !low.contains("english"), "the request was written\n{out}");
    }
}

#[tokio::test]
#[ignore]
async fn not_translated_without_asking() {
    let out = dictate("Je préfère les téléphones Apple aux téléphones Android.").await;
    assert!(out.contains("préfère"), "{out}");
}

#[tokio::test]
#[ignore]
async fn a_reply_in_a_chat() {
    let out = dictate_in("Réponds que je serai en retard de dix minutes.", Some(Context::Messaging), None).await;
    let low = out.to_lowercase();
    assert!(low.contains("retard") && (low.contains("10") || low.contains("dix")), "{out}");
    assert!(!low.contains("réponds") && !low.starts_with("que "), "the request was written\n{out}");
    assert!(out.chars().count() < 160, "a chat reply stays short\n{out}");
}

#[tokio::test]
#[ignore]
async fn a_reply_to_a_quoted_email() {
    let field = Surrounding::new(
        "",
        "\n\nDe : Sarah Martin\nObjet : Réunion\n\nBonjour,\nPouvez-vous me confirmer votre présence jeudi à 10h ?\nCordialement,\nSarah",
        1500,
        300,
    );
    let out = dictate_in("Réponds que c'est d'accord pour jeudi.", Some(Context::Email), Some(field)).await;
    let low = out.to_lowercase();
    assert!(low.contains("sarah"), "greets the sender\n{out}");
    assert!(out.contains("\n\n"), "paragraphs of an email\n{out}");
    assert!(low.contains("jeudi"), "{out}");
    assert!(!low.contains("tu "), "keeps vous\n{out}");
    assert!(!low.contains("pouvez-vous me confirmer"), "the quoted email is not repeated\n{out}");
}

#[tokio::test]
#[ignore]
async fn a_reply_in_the_language_of_the_email() {
    let field = Surrounding::new("", "\n\nFrom: John\nHi, are you joining the call tomorrow?\nThanks, John", 1500, 300);
    let out = dictate_in("Réponds que oui, je serai là.", Some(Context::Email), Some(field)).await;
    let low = out.to_lowercase();
    assert!(low.contains("john") && (low.contains("i'll") || low.contains("i will")), "written in English\n{out}");
}

#[tokio::test]
#[ignore]
async fn a_reply_asked_in_another_language() {
    let out = dictate_in("Réponds en anglais que je serai en retard.", Some(Context::Messaging), None).await;
    assert!(out.to_lowercase().contains("late"), "{out}");
}
