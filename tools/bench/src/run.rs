//! Runs every sample through each pipeline and writes a Markdown report.

use std::fmt::Write as _;
use std::path::PathBuf;

use anyhow::{Context, bail};
use voice_core::audio::AudioClip;
use voice_core::dictionary::Dictionary;
use voice_core::metrics;
use voice_core::pipeline::{DictationResult, DictationSettings, Pipeline};
use voice_core::prompt::{Level, Style};

use crate::providers;

pub struct RunArgs {
    pub pipelines: String,
    pub lang: String,
    pub style: String,
    pub level: String,
    pub repeat: usize,
    pub filter: Option<String>,
    pub samples: PathBuf,
    pub dictionary: PathBuf,
    pub out: PathBuf,
}

struct Sample {
    name: String,
    clip: AudioClip,
    expected: Option<String>,
}

struct Outcome {
    result: Result<DictationResult, String>,
    /// Median over repeats.
    stt_ms: u64,
    rewrite_ms: u64,
}

fn load_samples(dir: &PathBuf, filter: Option<&str>) -> anyhow::Result<Vec<Sample>> {
    let mut out = Vec::new();
    let entries = std::fs::read_dir(dir).with_context(|| format!("cannot read {}", dir.display()))?;
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav")))
        .collect();
    paths.sort();
    for path in paths {
        let name = path.file_stem().unwrap().to_string_lossy().to_string();
        if filter.is_some_and(|f| !name.contains(f)) {
            continue;
        }
        let clip = AudioClip::from_wav_bytes(&std::fs::read(&path)?)
            .with_context(|| format!("cannot read {}", path.display()))?;
        let expected = std::fs::read_to_string(path.with_extension("txt"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        out.push(Sample { name, clip, expected });
    }
    Ok(out)
}

fn median(mut v: Vec<u64>) -> u64 {
    v.sort_unstable();
    v.get(v.len() / 2).copied().unwrap_or(0)
}

fn pct(x: f64) -> String {
    format!("{:.0} %", x * 100.0)
}

/// Runs the bench, writes the report, returns its Markdown and path.
pub async fn execute(args: &RunArgs) -> anyhow::Result<(String, PathBuf)> {
    let style = Style::parse(&args.style).context("style: formal, casual or very-casual")?;
    let level = Level::parse(&args.level).context("level: raw, clean or rewrite")?;
    let language = (args.lang != "auto").then(|| args.lang.clone());
    let dictionary = std::fs::read_to_string(&args.dictionary)
        .map(|t| Dictionary::parse(&t))
        .unwrap_or_default();
    let settings = DictationSettings {
        style,
        level,
        language,
        dictionary,
        context: None,
        surrounding: None,
        rewrite_sentence: false,
        instructions: String::new(),
        voice_commands: true,
    };

    let samples = load_samples(&args.samples, args.filter.as_deref())?;
    if samples.is_empty() {
        bail!(
            "no .wav sample in {} — record some with `cargo run -p bench -- record <name>`",
            args.samples.display()
        );
    }

    let mut pipelines: Vec<(String, Pipeline)> = Vec::new();
    for spec in args.pipelines.split(',').filter(|s| !s.trim().is_empty()) {
        match providers::pipeline(spec) {
            Ok(p) => pipelines.push((spec.trim().to_string(), p)),
            Err(e) => eprintln!("⚠  skipping pipeline '{}': {e}", spec.trim()),
        }
    }
    if pipelines.is_empty() {
        bail!("no usable pipeline (check the API keys in .env)");
    }

    println!(
        "{} sample(s) × {} pipeline(s), language={}, style={}, level={}, repeat={}\n",
        samples.len(),
        pipelines.len(),
        args.lang,
        args.style,
        args.level,
        args.repeat
    );

    // outcomes[pipeline][sample]
    let mut outcomes: Vec<Vec<Outcome>> = Vec::new();
    for (spec, pipeline) in &pipelines {
        println!("▶ {spec}: {}", pipeline.name());
        let mut row = Vec::new();
        for s in &samples {
            let mut last: Result<DictationResult, String> = Err("not run".into());
            let (mut stt, mut rw) = (Vec::new(), Vec::new());
            for _ in 0..args.repeat {
                last = pipeline.run(&s.clip, &settings).await.map_err(|e| e.to_string());
                match &last {
                    Ok(r) => {
                        stt.push(r.stt_ms);
                        rw.push(r.rewrite_ms);
                    }
                    Err(_) => break,
                }
            }
            match &last {
                Ok(r) => println!(
                    "  {:<24} {:>5} ms  (stt {} + rewrite {})  {}",
                    s.name,
                    median(stt.clone()) + median(rw.clone()),
                    median(stt.clone()),
                    median(rw.clone()),
                    r.final_text.chars().take(70).collect::<String>()
                ),
                Err(e) => println!("  {:<24} ERROR {e}", s.name),
            }
            row.push(Outcome {
                result: last,
                stt_ms: median(stt),
                rewrite_ms: median(rw),
            });
        }
        outcomes.push(row);
        println!();
    }

    let report = build_report(args, &samples, &pipelines, &outcomes);
    std::fs::create_dir_all(&args.out)?;
    let path = args
        .out
        .join(format!("report-{}.md", chrono::Local::now().format("%Y%m%d-%H%M%S")));
    std::fs::write(&path, &report)?;
    Ok((report, path))
}

pub async fn run(args: RunArgs) -> anyhow::Result<()> {
    let (report, path) = execute(&args).await?;
    // Console summary = the report's summary table.
    let summary_end = report.find("\n## Samples").unwrap_or(report.len());
    println!("{}", &report[..summary_end]);
    println!("Full report: {}", path.display());
    Ok(())
}

fn build_report(
    args: &RunArgs,
    samples: &[Sample],
    pipelines: &[(String, Pipeline)],
    outcomes: &[Vec<Outcome>],
) -> String {
    let mut md = String::new();
    let _ = writeln!(md, "# Speaking To Me — provider bench\n");
    let _ = writeln!(
        md,
        "{} — language `{}`, style `{}`, level `{}`, {} run(s) per sample (median latency).\n",
        chrono::Local::now().format("%Y-%m-%d %H:%M"),
        args.lang,
        args.style,
        args.level,
        args.repeat
    );
    let has_ref = samples.iter().any(|s| s.expected.is_some());
    let _ = writeln!(md, "## Summary\n");
    let _ = writeln!(
        md,
        "| Pipeline | OK | Avg total | Avg STT | Avg rewrite | ms per audio s |{}",
        if has_ref { " WER raw | WER final |" } else { "" }
    );
    let _ = writeln!(md, "|---|---|---|---|---|---|{}", if has_ref { "---|---|" } else { "" });
    for ((spec, _), row) in pipelines.iter().zip(outcomes) {
        let ok: Vec<(&Sample, &Outcome, &DictationResult)> = samples
            .iter()
            .zip(row)
            .filter_map(|(s, o)| o.result.as_ref().ok().map(|r| (s, o, r)))
            .collect();
        let n = ok.len().max(1) as f64;
        let avg = |f: &dyn Fn(&Outcome) -> u64| ok.iter().map(|(_, o, _)| f(o) as f64).sum::<f64>() / n;
        let audio_s: f64 = ok.iter().map(|(s, _, _)| s.clip.duration_ms as f64 / 1000.0).sum();
        let total_ms: f64 = ok.iter().map(|(_, o, _)| (o.stt_ms + o.rewrite_ms) as f64).sum();
        if ok.is_empty() {
            let _ = writeln!(md, "| {spec} | 0/{} | — | — | — | — |{}", samples.len(), if has_ref { " — | — |" } else { "" });
            continue;
        }
        let _ = write!(
            md,
            "| {spec} | {}/{} | {:.0} ms | {:.0} ms | {:.0} ms | {:.0} |",
            ok.len(),
            samples.len(),
            avg(&|o| o.stt_ms + o.rewrite_ms),
            avg(&|o| o.stt_ms),
            avg(&|o| o.rewrite_ms),
            if audio_s > 0.0 { total_ms / audio_s } else { 0.0 }
        );
        if has_ref {
            let refd: Vec<_> = ok.iter().filter_map(|(s, _, r)| s.expected.as_ref().map(|e| (e, r))).collect();
            let m = refd.len().max(1) as f64;
            let raw = refd.iter().map(|(e, r)| metrics::wer(e, &r.raw)).sum::<f64>() / m;
            let fin = refd.iter().map(|(e, r)| metrics::wer(e, &r.final_text)).sum::<f64>() / m;
            let _ = write!(md, " {} | {} |", pct(raw), pct(fin));
        }
        let _ = writeln!(md);
    }
    let _ = writeln!(
        md,
        "\nWER = word error rate against the expected text (lower is better; punctuation and case ignored).\n"
    );

    let _ = writeln!(md, "## Samples\n");
    for (i, s) in samples.iter().enumerate() {
        let _ = writeln!(md, "### {} ({:.1} s)\n", s.name, s.clip.duration_ms as f64 / 1000.0);
        if let Some(e) = &s.expected {
            let _ = writeln!(md, "**Expected:** {e}\n");
        }
        for ((spec, _), row) in pipelines.iter().zip(outcomes) {
            let o = &row[i];
            match &o.result {
                Ok(r) => {
                    let wer = s
                        .expected
                        .as_ref()
                        .map(|e| format!(", WER {}", pct(metrics::wer(e, &r.final_text))))
                        .unwrap_or_default();
                    let lang = r.language.as_deref().map(|l| format!(", lang {l}")).unwrap_or_default();
                    let _ = writeln!(
                        md,
                        "- **{spec}** — {} ms (STT {} + rewrite {}){wer}{lang}, {} dictionary fix(es)",
                        o.stt_ms + o.rewrite_ms,
                        o.stt_ms,
                        o.rewrite_ms,
                        r.dictionary_fixes
                    );
                    if r.raw != r.final_text {
                        let _ = writeln!(md, "  - raw: {}", r.raw);
                    }
                    let _ = writeln!(md, "  - final: {}", r.final_text);
                }
                Err(e) => {
                    let _ = writeln!(md, "- **{spec}** — ERROR: {e}");
                }
            }
        }
        let _ = writeln!(md);
    }
    md
}
