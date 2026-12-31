//! Offline dictation: the language downloads of the settings, and whether
//! Windows has an Internet connection.

use std::sync::Arc;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use voice_core::offline;

use crate::AppState;

/// Whether Windows reports an Internet connection (its own check, the one
/// behind the "No Internet" icon). When it cannot tell, online is assumed:
/// the online engines then fail and the offline one takes over.
pub fn is_online() -> bool {
    // STM_OFFLINE: try the offline path while connected (tests).
    if std::env::var_os("STM_OFFLINE").is_some() {
        return false;
    }
    use windows::Win32::Networking::NetworkListManager::{
        INetworkListManager, NLM_CONNECTIVITY_IPV4_INTERNET, NLM_CONNECTIVITY_IPV6_INTERNET, NetworkListManager,
    };
    use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(nlm) = CoCreateInstance::<_, INetworkListManager>(&NetworkListManager, None, CLSCTX_ALL) else {
            return true;
        };
        match nlm.GetConnectivity() {
            Ok(c) => c.0 & (NLM_CONNECTIVITY_IPV4_INTERNET.0 | NLM_CONNECTIVITY_IPV6_INTERNET.0) != 0,
            Err(_) => true,
        }
    }
}

#[derive(Serialize)]
pub struct OfflineLanguage {
    lang: String,
    installed: bool,
    /// Bytes to download (0 once installed).
    size: u64,
    /// The other languages that come in the same file.
    shared: Vec<String>,
}

#[derive(Clone, Serialize)]
struct Progress {
    lang: String,
    done: u64,
    total: u64,
}

fn dir(st: &AppState) -> std::path::PathBuf {
    st.dir.join("models")
}

#[tauri::command]
pub fn offline_languages(state: tauri::State<'_, Arc<AppState>>) -> Vec<OfflineLanguage> {
    let dir = dir(&state);
    let installed = offline::installed_languages(&dir);
    offline::PACKS
        .iter()
        .flat_map(|p| p.languages.iter().map(move |l| (p, *l)))
        .map(|(p, l)| OfflineLanguage {
            lang: l.to_string(),
            installed: installed.iter().any(|i| i == l),
            size: offline::download_size(&dir, l),
            shared: p.languages.iter().filter(|o| **o != l).map(|o| o.to_string()).collect(),
        })
        .collect()
}

/// Downloads a language; "offline-progress" events tell how far it is.
#[tauri::command]
pub async fn offline_download(app: AppHandle, lang: String) -> Result<(), String> {
    let st = app.state::<Arc<AppState>>().inner().clone();
    let dir = dir(&st);
    crate::log!("offline: downloading {lang}");
    let (a, l) = (app.clone(), lang.clone());
    let r = offline::download(&dir, &lang, move |done, total| {
        let _ = a.emit("offline-progress", Progress { lang: l.clone(), done, total });
    })
    .await;
    crate::log!("offline: download {lang}: {r:?}");
    r.map_err(|e| e.code().to_string())
}

#[tauri::command]
pub fn offline_remove(state: tauri::State<'_, Arc<AppState>>, lang: String) -> Result<(), String> {
    crate::log!("offline: removing {lang}");
    state.local.unload();
    offline::remove(&dir(&state), &lang).map_err(|e| e.code().to_string())
}
