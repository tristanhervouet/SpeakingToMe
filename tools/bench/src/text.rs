//! Text-only bench (no audio): the rewrite pass with and without the text
//! already in the field, and the proofreading of existing text. Cases come
//! from `bench/text-cases.json`; each model runs them and is scored against
//! the expected text, capital letters and punctuation included.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use anyhow::Context as _;
use serde_json::Value;
use voice_core::dictionary::Dictionary;
use voice_core::prompt::{self, Level, RewriteSpec, Style, Surrounding};
use voice_core::providers::openai_compat::OpenAiChat;
use voice_core::providers::{ChatModel, Usage};

use crate::providers;

pub struct TextArgs {
    pub models: String,
    pub style: String,
    pub filter: Option<String>,
    pub cases: PathBuf,
    pub dictionary: PathBuf,
    pub out: PathBuf,
}

#[derive(Clone)]
struct Case {
    name: String,
    tag: String,
    /// Dictation: the field's text and the raw transcript. Correction: `raw` is the text to proofread.
    surrounding: Option<Surrounding>,
    raw: String,
    expected: String,
    /// Other answers that are also right (a choice the expected text does not settle).
    accept: Vec<String>,
    /// Spoken language, for the fallback command tables.
    lang: Option<String>,
}

impl Case {
    fn is_right(&self, got: &str) -> bool {
        let got = plain(got);
        got == plain(&self.expected) || self.accept.iter().any(|a| plain(a) == got)
    }
}

fn accepted(c: &Value) -> Vec<String> {
    c["accept"].as_array().into_iter().flatten().filter_map(|a| a.as_str().map(String::from)).collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// Dictation, rewrite without the field's text (today's behaviour).
    Blind,
    /// Dictation, rewrite with the field's text.
    WithContext,
    /// Proofreading of existing text.
    Correct,
    /// Dictation in the middle of a sentence, rewritten as a whole (level 2).
    Sentence,
    /// Dictation with spoken formatting commands ("à la ligne", "virgule").
    Commands,
}

impl Mode {
    fn label(self) -> &'static str {
        match self {
            Self::Blind => "dictée sans contexte",
            Self::WithContext => "dictée avec contexte",
            Self::Correct => "correction",
            Self::Sentence => "réécriture de phrase",
            Self::Commands => "commandes vocales",
        }
    }
}

struct Answer {
    text: Result<String, String>,
    ms: u64,
    usage: Usage,
}

struct Run {
    model: String,
    mode: Mode,
    answers: Vec<Answer>,
}

fn str_of(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_string()
}

fn load(path: &PathBuf, filter: Option<&str>) -> anyhow::Result<Cases> {
    let v: Value = serde_json::from_str(
        &std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?,
    )?;
    let keep = |c: &Case| filter.is_none_or(|f| c.name.contains(f));
    let dictation = v["dictation"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| Case {
            name: str_of(c, "name"),
            tag: str_of(c, "tag"),
            surrounding: Some(Surrounding::new(&str_of(c, "before"), &str_of(c, "after"), 1500, 300)),
            raw: str_of(c, "raw"),
            expected: str_of(c, "expected"),
            accept: accepted(c),
            lang: None,
        })
        .filter(keep)
        .collect();
    let correction = v["correction"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| Case {
            name: str_of(c, "name"),
            tag: str_of(c, "tag"),
            surrounding: None,
            raw: str_of(c, "text"),
            expected: str_of(c, "expected"),
            accept: accepted(c),
            lang: None,
        })
        .filter(keep)
        .collect();
    let sentence = v["sentence"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| Case {
            name: str_of(c, "name"),
            tag: str_of(c, "tag"),
            surrounding: Some(Surrounding::new(&str_of(c, "before"), &str_of(c, "after"), 1500, 300)),
            raw: str_of(c, "raw"),
            expected: str_of(c, "expected"),
            accept: accepted(c),
            lang: None,
        })
        .filter(keep)
        .collect();
    let commands = v["commands"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| Case {
            name: str_of(c, "name"),
            tag: str_of(c, "tag"),
            surrounding: None,
            raw: str_of(c, "raw"),
            expected: str_of(c, "expected"),
            accept: accepted(c),
            lang: c["lang"].as_str().map(String::from),
        })
        .filter(keep)
        .collect();
    Ok(Cases { dictation, correction, sentence, commands })
}

struct Cases {
    dictation: Vec<Case>,
    correction: Vec<Case>,
    sentence: Vec<Case>,
    commands: Vec<Case>,
}

impl Cases {
    fn of(&self, mode: Mode) -> &[Case] {
        match mode {
            Mode::Correct => &self.correction,
            Mode::Sentence => &self.sentence,
            Mode::Commands => &self.commands,
            Mode::Blind | Mode::WithContext => &self.dictation,
        }
    }
}

/// The fallback tables, without a model: what the raw level writes.
const TABLES: &str = "tables (secours)";

/// `gemini` and the `azure*` names use the models from `.env`; any other
/// name is a Mistral model.
fn chat(name: &str) -> anyhow::Result<Arc<dyn ChatModel>> {
    if name == "gemini" || name.starts_with("azure") {
        providers::chat(name)
    } else {
        Ok(Arc::new(OpenAiChat::mistral(providers::mistral_key()?, name)))
    }
}

/// US dollars per million tokens (input, output), to compare models. Check
/// https://docs.mistral.ai/models/pricing when they change.
fn price(model: &str) -> Option<(f64, f64)> {
    let m = model.to_ascii_lowercase();
    if m.contains("small") {
        Some((0.15, 0.6))
    } else if m.contains("medium") {
        Some((1.5, 7.5))
    } else if m.contains("gemini") {
        Some((0.75, 3.75))
    } else if m.starts_with("azure-luna") {
        // gpt-6-luna, Data Zone Standard, short context (Azure retail prices, Dec. 2026).
        Some((0.11, 0.6))
    } else if m.starts_with("azure") {
        // gpt-5.4-mini, Data Zone Standard (Azure retail prices, Dec. 2026).
        Some((0.82, 4.95))
    } else {
        None
    }
}

/// Word-level edit distance, case and punctuation included: "Prêt" and
/// "prêts." are different words here.
fn strict_edits(a: &str, b: &str) -> usize {
    let a: Vec<&str> = a.split_whitespace().collect();
    let b: Vec<&str> = b.split_whitespace().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let sub = prev[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            cur[j] = sub.min(prev[j] + 1).min(cur[j - 1] + 1);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

/// Typographic apostrophes and non-breaking spaces count as their plain form.
fn plain(s: &str) -> String {
    s.trim().replace(['’', 'ʼ'], "'").replace(['\u{a0}', '\u{202f}'], " ")
}

/// The transcript sent to the model: in the commands series, as the app does,
/// with the commands the tables are sure of already applied.
fn commands_input(mode: Mode, case: &Case) -> String {
    if mode == Mode::Commands { voice_core::commands::apply(&case.raw, case.lang.as_deref()) } else { case.raw.clone() }
}

async fn ask(model: &dyn ChatModel, mode: Mode, case: &Case, spec: &RewriteSpec, correct_system: &str) -> Answer {
    let start = Instant::now();
    let result = match mode {
        Mode::Correct => model.complete(correct_system, &prompt::correct_user(&case.raw)).await,
        Mode::Sentence => {
            let spec = RewriteSpec { surrounding: case.surrounding.clone(), rewrite_sentence: true, ..spec.clone() };
            model.complete(&prompt::rewrite_system(&spec), &prompt::rewrite_user(&spec, &case.raw)).await
        }
        Mode::Blind | Mode::WithContext | Mode::Commands => {
            let spec = RewriteSpec {
                surrounding: if mode == Mode::WithContext { case.surrounding.clone() } else { None },
                voice_commands: spec.voice_commands || mode == Mode::Commands,
                ..spec.clone()
            };
            model.complete(&prompt::rewrite_system(&spec), &prompt::rewrite_user(&spec, &commands_input(mode, case))).await
        }
    };
    Answer {
        ms: start.elapsed().as_millis() as u64,
        usage: result.as_ref().map(|c| c.usage).unwrap_or_default(),
        text: result
            .map(|c| {
                let text = prompt::clean_model_output(&c.text);
                match (mode, &case.surrounding) {
                    (Mode::WithContext, Some(s)) => s.insertion(&text),
                    (Mode::Sentence, Some(s)) => match voice_core::sentence::Sentence::for_dictation(s) {
                        Some(sentence) => sentence.trim_context(&text),
                        None => text,
                    },
                    // As the app does: the dictated line breaks are kept.
                    (Mode::Commands, _) => {
                        let text = voice_core::commands::keep_breaks(&commands_input(mode, case), &text);
                        let (lead, trail) = voice_core::commands::edge_breaks(&case.raw, case.lang.as_deref());
                        format!("{lead}{text}{trail}")
                    }
                    _ => text,
                }
            })
            .map_err(|e| e.to_string()),
    }
}

pub async fn run(args: TextArgs) -> anyhow::Result<()> {
    let style = Style::parse(&args.style).context("style: formal, casual or very-casual")?;
    let dictionary = std::fs::read_to_string(&args.dictionary)
        .map(|t| Dictionary::parse(&t))
        .unwrap_or_default();
    let vocabulary = dictionary.vocabulary();
    let spec = RewriteSpec {
        style,
        level: Level::Clean,
        language: None,
        vocabulary: vocabulary.clone(),
        context: None,
        surrounding: None,
        rewrite_sentence: false,
        instructions: String::new(),
        // BENCH_VOICE_COMMANDS=1: the commands rule in every series, as in the app.
        voice_commands: std::env::var("BENCH_VOICE_COMMANDS").is_ok(),
        translate_to: None,
        reply: false,
    };
    let correct_system = prompt::correct_system(None, &vocabulary, "");
    let cases = load(&args.cases, args.filter.as_deref())?;
    const MODES: [Mode; 5] = [Mode::Blind, Mode::WithContext, Mode::Correct, Mode::Sentence, Mode::Commands];
    anyhow::ensure!(MODES.iter().any(|&m| !cases.of(m).is_empty()), "no case in {}", args.cases.display());

    // One task per model and mode, the cases of a task one after the other.
    let mut tasks = Vec::new();
    for name in args.models.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let model = chat(name)?;
        for mode in MODES {
            if cases.of(mode).is_empty() {
                continue;
            }
            let (model, cases, spec, correct_system, name) =
                (model.clone(), cases.of(mode).to_vec(), spec.clone(), correct_system.clone(), name.to_string());
            tasks.push(tokio::spawn(async move {
                let mut answers = Vec::new();
                for case in &cases {
                    answers.push(ask(model.as_ref(), mode, case, &spec, &correct_system).await);
                }
                eprintln!("  {name}: {} done", mode.label());
                Run { model: name, mode, answers }
            }));
        }
    }
    eprintln!("Running {} series...", tasks.len());
    let mut runs = Vec::new();
    if !cases.commands.is_empty() {
        let answers = cases
            .commands
            .iter()
            .map(|c| Answer {
                text: Ok(voice_core::commands::apply(&c.raw, c.lang.as_deref())),
                ms: 0,
                usage: Usage::default(),
            })
            .collect();
        runs.push(Run { model: TABLES.into(), mode: Mode::Commands, answers });
    }
    for t in tasks {
        runs.push(t.await?);
    }

    let report = build_report(&args, &cases, &runs);
    std::fs::create_dir_all(&args.out)?;
    let path = args.out.join(format!("text-{}.md", chrono::Local::now().format("%Y%m%d-%H%M%S")));
    std::fs::write(&path, &report)?;
    let summary_end = report.find("\n## Détail").unwrap_or(report.len());
    println!("{}", &report[..summary_end]);
    println!("Full report: {}", path.display());
    Ok(())
}

fn build_report(args: &TextArgs, all: &Cases, runs: &[Run]) -> String {
    let cases_of = |mode: Mode| all.of(mode);
    let (dictation, correction, sentence) = (&all.dictation, &all.correction, &all.sentence);
    let mut md = String::new();
    let _ = writeln!(md, "# Speaking To Me — bench texte\n");
    let _ = writeln!(
        md,
        "{} · style {} · {} cas de dictée, {} cas de correction, {} cas de réécriture de phrase, {} cas de commandes vocales\n",
        chrono::Local::now().format("%Y-%m-%d %H:%M"),
        args.style,
        dictation.len(),
        correction.len(),
        sentence.len(),
        all.commands.len()
    );
    let _ = writeln!(md, "## Résumé\n");
    let _ = writeln!(
        md,
        "Exact : texte identique à l'attendu, ou à une variante acceptée (majuscules et ponctuation comprises). Écart : mots différents de l'attendu, \
         en % des mots attendus. Coût : pour 1 000 requêtes.\n"
    );
    let _ = writeln!(md, "| Modèle | Série | Exact | Écart | Latence médiane | Tokens entrée / sortie | Coût / 1 000 |");
    let _ = writeln!(md, "|---|---|---|---|---|---|---|");
    for r in runs {
        let cases = cases_of(r.mode);
        let (mut exact, mut edits, mut words, mut lat, mut tin, mut tout) = (0, 0, 0, vec![], 0, 0);
        for (case, a) in cases.iter().zip(&r.answers) {
            let got = a.text.as_deref().map(plain).unwrap_or_default();
            let want = plain(&case.expected);
            let right = case.is_right(&got);
            exact += usize::from(right);
            edits += if right { 0 } else { strict_edits(&want, &got) };
            words += want.split_whitespace().count().max(1);
            lat.push(a.ms);
            tin += a.usage.input_tokens;
            tout += a.usage.output_tokens;
        }
        lat.sort_unstable();
        let n = cases.len().max(1) as u64;
        let cost = price(&r.model)
            .map(|(i, o)| format!("{:.2} $", (tin as f64 * i + tout as f64 * o) / n as f64 / 1000.0))
            .unwrap_or_else(|| "—".into());
        let _ = writeln!(
            md,
            "| {} | {} | {}/{} | {:.0} % | {} ms | {} / {} | {} |",
            r.model,
            r.mode.label(),
            exact,
            cases.len(),
            edits as f64 * 100.0 / words.max(1) as f64,
            lat.get(lat.len() / 2).copied().unwrap_or(0),
            tin / n,
            tout / n,
            cost
        );
    }

    let _ = writeln!(md, "\n## Détail\n");
    for mode in [Mode::WithContext, Mode::Correct, Mode::Sentence, Mode::Commands] {
        let cases = cases_of(mode);
        if cases.is_empty() {
            continue;
        }
        let title = match mode {
            Mode::Correct => "Correction",
            Mode::Sentence => "Réécriture de phrase",
            Mode::Commands => "Commandes vocales",
            _ => "Dictée",
        };
        let _ = writeln!(md, "### {title}\n");
        for (i, case) in cases.iter().enumerate() {
            let _ = writeln!(md, "#### {} ({})\n", case.name, case.tag);
            if let Some(s) = &case.surrounding {
                let _ = writeln!(md, "- champ : `{}`‸`{}`", s.before.replace('\n', "⏎"), s.after.replace('\n', "⏎"));
            }
            let _ = writeln!(md, "- {} : `{}`", if mode == Mode::Correct { "texte" } else { "transcription" }, case.raw);
            let _ = writeln!(md, "- **attendu** : `{}`", case.expected.replace('\n', "⏎"));
            for a in &case.accept {
                let _ = writeln!(md, "- accepté aussi : `{}`", a.replace('\n', "⏎"));
            }
            for r in runs.iter().filter(|r| r.mode == mode || (mode == Mode::WithContext && r.mode == Mode::Blind)) {
                let Some(a) = r.answers.get(i) else { continue };
                let (mark, text) = match &a.text {
                    Ok(t) if case.is_right(t) => ("✅", t.clone()),
                    Ok(t) => ("❌", t.clone()),
                    Err(e) => ("⚠️", format!("ERREUR {e}")),
                };
                let label = if mode == Mode::WithContext { format!(", {}", r.mode.label()) } else { String::new() };
                // Level 2: would the app have used this sentence, or fallen back to inserting?
                let guard = match (&a.text, mode, case.surrounding.as_ref().and_then(voice_core::sentence::Sentence::for_dictation)) {
                    (Ok(t), Mode::Sentence, Some(s)) if !s.keeps_existing(t, &case.raw) => " (refusée par le garde-fou)",
                    _ => "",
                };
                let label = format!("{label}{guard}");
                let _ = writeln!(md, "- {mark} {}{label} : `{}`", r.model, text.replace('\n', "⏎"));
            }
            let _ = writeln!(md);
        }
    }
    md
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_edits_counts_case_and_punctuation() {
        assert_eq!(strict_edits("sont prêts.", "sont prêts."), 0);
        assert_eq!(strict_edits("sont prêts.", "sont prêt."), 1);
        assert_eq!(strict_edits("et la facture", "Et la facture"), 1);
        assert_eq!(plain("l’heure\u{202f}?"), "l'heure ?");
    }
}
