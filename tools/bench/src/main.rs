//! Phase 0 bench: record dictation samples and compare speech-to-text providers.
//!
//!   cargo run -p bench -- ui        (recording + comparison page)
//!   cargo run -p bench -- devices
//!   cargo run -p bench -- record rdv-mardi
//!   cargo run -p bench -- models
//!   cargo run -p bench -- run --pipelines mistral,fireworks,gemini,gemini-1shot
//!   cargo run -p bench -- text --models mistral-medium-latest,mistral-small-latest

mod providers;
mod record;
mod run;
mod text;
mod ui;

use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(about = "Speaking To Me — phase 0 provider bench")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Open the recording and comparison page in the browser.
    Ui {
        #[arg(long, default_value_t = 7878)]
        port: u16,
        /// Do not open the browser.
        #[arg(long)]
        no_open: bool,
    },
    /// List microphones.
    Devices,
    /// Record a sample from the microphone (Enter to stop), then type the expected text.
    Record {
        /// Sample name (file name without extension).
        name: String,
        /// Part of the microphone name; default microphone if omitted.
        #[arg(long)]
        device: Option<String>,
        #[arg(long, default_value = "bench/samples")]
        dir: PathBuf,
    },
    /// List the models available with your API keys.
    Models,
    /// Run every sample through the selected pipelines and write a report.
    Run {
        /// Comma-separated pipelines. `name` uses the same provider for both steps,
        /// `stt+chat` mixes them (e.g. `fireworks+mistral`), `gemini-1shot` does a single call.
        #[arg(long, default_value = "mistral,fireworks,gemini,gemini-1shot")]
        pipelines: String,
        /// `auto`, or an ISO 639-1 code (fr, en...).
        #[arg(long, default_value = "auto")]
        lang: String,
        /// formal, casual or very-casual.
        #[arg(long, default_value = "formal")]
        style: String,
        /// raw, clean or rewrite.
        #[arg(long, default_value = "clean")]
        level: String,
        /// Runs per sample and pipeline; the median latency is reported.
        #[arg(long, default_value_t = 1)]
        repeat: usize,
        /// Only samples whose name contains this text.
        #[arg(long)]
        filter: Option<String>,
        #[arg(long, default_value = "bench/samples")]
        samples: PathBuf,
        #[arg(long, default_value = "bench/dictionary.txt")]
        dictionary: PathBuf,
        #[arg(long, default_value = "bench/results")]
        out: PathBuf,
    },
    /// Text-only cases (no audio): dictation with and without the field's text,
    /// and proofreading of existing text.
    Text {
        /// Comma-separated Mistral model names, or `gemini`.
        #[arg(long, default_value = "mistral-medium-latest,mistral-small-latest")]
        models: String,
        /// formal, casual or very-casual.
        #[arg(long, default_value = "formal")]
        style: String,
        /// Only cases whose name contains this text.
        #[arg(long)]
        filter: Option<String>,
        #[arg(long, default_value = "bench/text-cases.json")]
        cases: PathBuf,
        #[arg(long, default_value = "bench/dictionary.txt")]
        dictionary: PathBuf,
        #[arg(long, default_value = "bench/results")]
        out: PathBuf,
    },
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Keys come from .env (ignored by git) or the environment.
    let _ = dotenvy::dotenv();
    let cli = Cli::parse();
    match cli.command {
        Command::Ui { port, no_open } => ui::serve(port, !no_open).await,
        Command::Devices => record::list_devices(),
        Command::Record { name, device, dir } => record::record(&name, device.as_deref(), &dir),
        Command::Models => providers::list_models().await,
        Command::Text { models, style, filter, cases, dictionary, out } => {
            text::run(text::TextArgs { models, style, filter, cases, dictionary, out }).await
        }
        Command::Run {
            pipelines,
            lang,
            style,
            level,
            repeat,
            filter,
            samples,
            dictionary,
            out,
        } => {
            run::run(run::RunArgs {
                pipelines,
                lang,
                style,
                level,
                repeat: repeat.max(1),
                filter,
                samples,
                dictionary,
                out,
            })
            .await
        }
    }
}
