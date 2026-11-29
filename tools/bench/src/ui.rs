//! Local web page to record samples and run the comparison (127.0.0.1 only).

use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Value, json};
use tokio::sync::Mutex;
use voice_core::audio::AudioClip;

use crate::run::{self, RunArgs};

const PAGE: &str = include_str!("ui.html");

struct AppState {
    root: PathBuf,
    /// Only one comparison at a time.
    running: Mutex<()>,
}

impl AppState {
    fn samples(&self) -> PathBuf {
        self.root.join("bench").join("samples")
    }
}

type Shared = Arc<AppState>;
type ApiResult<T> = Result<T, (StatusCode, String)>;

fn bad(msg: impl Into<String>) -> (StatusCode, String) {
    (StatusCode::BAD_REQUEST, msg.into())
}

fn internal(e: impl std::fmt::Display) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

/// Sample names are used as file names: letters, digits, `-` and `_` only.
fn check_name(name: &str) -> ApiResult<()> {
    let ok = !name.is_empty()
        && name.len() <= 60
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if ok { Ok(()) } else { Err(bad("nom invalide (lettres, chiffres, - et _)")) }
}

/// Workspace root, whatever the current directory is.
fn workspace_root() -> PathBuf {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest
        .ancestors()
        .nth(2)
        .map(PathBuf::from)
        .unwrap_or(manifest)
}

pub async fn serve(port: u16, open_browser: bool) -> anyhow::Result<()> {
    let root = workspace_root();
    let _ = dotenvy::from_path(root.join(".env"));
    std::fs::create_dir_all(root.join("bench").join("samples"))?;
    let state = Arc::new(AppState {
        root,
        running: Mutex::new(()),
    });

    let app = Router::new()
        .route("/", get(|| async { Html(PAGE) }))
        .route("/api/status", get(status))
        .route("/api/samples", get(list_samples))
        .route(
            "/api/samples/{name}",
            post(save_audio).delete(delete_sample),
        )
        .route("/api/samples/{name}/audio", get(get_audio))
        .route("/api/samples/{name}/expected", post(save_expected))
        .route("/api/run", post(run_bench))
        .layer(axum::extract::DefaultBodyLimit::max(64 * 1024 * 1024))
        .with_state(state);

    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let listener = tokio::net::TcpListener::bind(addr).await?;
    let url = format!("http://localhost:{port}");
    println!("Speaking To Me bench: {url}  (Ctrl+C to stop)");
    if open_browser {
        let _ = std::process::Command::new("cmd").args(["/C", "start", "", &url]).spawn();
    }
    axum::serve(listener, app).await?;
    Ok(())
}

async fn status() -> Json<Value> {
    let set = |k: &str| std::env::var(k).map(|v| !v.trim().is_empty()).unwrap_or(false);
    Json(json!({
        "mistral": set("MISTRAL_API_KEY"),
        "fireworks": set("FIREWORKS_API_KEY"),
        "gemini": set("GEMINI_API_KEY") || set("GOOGLE_API_KEY"),
    }))
}

async fn list_samples(State(st): State<Shared>) -> ApiResult<Json<Value>> {
    let mut out = Vec::new();
    let dir = st.samples();
    let entries = std::fs::read_dir(&dir).map_err(internal)?;
    for e in entries.flatten() {
        let p = e.path();
        if !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("wav")) {
            continue;
        }
        let name = p.file_stem().unwrap().to_string_lossy().to_string();
        let duration_ms = std::fs::read(&p)
            .ok()
            .and_then(|b| AudioClip::from_wav_bytes(&b).ok())
            .map(|c| c.duration_ms)
            .unwrap_or(0);
        let expected = std::fs::read_to_string(p.with_extension("txt")).unwrap_or_default();
        out.push(json!({"name": name, "duration_ms": duration_ms, "expected": expected.trim()}));
    }
    Ok(Json(Value::Array(out)))
}

/// Body: a WAV file at any rate; stored as 16 kHz mono.
async fn save_audio(State(st): State<Shared>, Path(name): Path<String>, body: Bytes) -> ApiResult<Json<Value>> {
    check_name(&name)?;
    let clip = AudioClip::from_wav_bytes(&body).map_err(|e| bad(e.to_string()))?;
    std::fs::write(st.samples().join(format!("{name}.wav")), &clip.wav).map_err(internal)?;
    Ok(Json(json!({"duration_ms": clip.duration_ms})))
}

async fn save_expected(State(st): State<Shared>, Path(name): Path<String>, body: String) -> ApiResult<StatusCode> {
    check_name(&name)?;
    let path = st.samples().join(format!("{name}.txt"));
    if body.trim().is_empty() {
        let _ = std::fs::remove_file(path);
    } else {
        std::fs::write(path, body.trim()).map_err(internal)?;
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn get_audio(State(st): State<Shared>, Path(name): Path<String>) -> ApiResult<Response> {
    check_name(&name)?;
    let bytes = std::fs::read(st.samples().join(format!("{name}.wav")))
        .map_err(|_| (StatusCode::NOT_FOUND, "introuvable".to_string()))?;
    Ok(([(header::CONTENT_TYPE, "audio/wav")], bytes).into_response())
}

async fn delete_sample(State(st): State<Shared>, Path(name): Path<String>) -> ApiResult<StatusCode> {
    check_name(&name)?;
    let _ = std::fs::remove_file(st.samples().join(format!("{name}.wav")));
    let _ = std::fs::remove_file(st.samples().join(format!("{name}.txt")));
    Ok(StatusCode::NO_CONTENT)
}

async fn run_bench(State(st): State<Shared>, Json(req): Json<Value>) -> ApiResult<Json<Value>> {
    let Ok(_guard) = st.running.try_lock() else {
        return Err((StatusCode::CONFLICT, "une comparaison est déjà en cours".into()));
    };
    let s = |k: &str, d: &str| req[k].as_str().filter(|v| !v.is_empty()).unwrap_or(d).to_string();
    let args = RunArgs {
        pipelines: s("pipelines", "mistral,fireworks,gemini,gemini-1shot"),
        lang: s("lang", "auto"),
        style: s("style", "formal"),
        level: s("level", "clean"),
        repeat: req["repeat"].as_u64().unwrap_or(1).clamp(1, 5) as usize,
        filter: None,
        samples: st.samples(),
        dictionary: st.root.join("bench").join("dictionary.txt"),
        out: st.root.join("bench").join("results"),
    };
    let (report, path) = run::execute(&args).await.map_err(|e| bad(format!("{e:#}")))?;
    Ok(Json(json!({"report": report, "path": path.display().to_string()})))
}
