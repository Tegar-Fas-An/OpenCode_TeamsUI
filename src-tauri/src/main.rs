use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::command;

/// Struktur file ~/.local/state/opencode/service.json
#[derive(Debug, Deserialize)]
struct ServiceConfig {
    url: String,
    password: String,
}

/// Lokasi file service.json milik user yang sedang login
fn service_config_path() -> Result<PathBuf, String> {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .map_err(|_| "Tidak bisa menemukan folder home user".to_string())?;
    Ok(PathBuf::from(home)
        .join(".local")
        .join("state")
        .join("opencode")
        .join("service.json"))
}

/// Baca password + url langsung dari service.json (tidak disimpan di source code)
fn load_service_config() -> Result<ServiceConfig, String> {
    let path = service_config_path()?;
    let raw = std::fs::read_to_string(&path).map_err(|e| {
        format!(
            "Gagal membaca {}: {}",
            path.display(),
            e
        )
    })?;
    serde_json::from_str(&raw).map_err(|e| format!("Gagal parse service.json: {}", e))
}

#[derive(Debug, Serialize, Deserialize)]
struct OpenCodeSession {
    id: String,
    #[serde(default)]
    title: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SessionsResponse {
    data: Vec<OpenCodeSession>,
}

#[command]
async fn get_sessions() -> Result<Vec<OpenCodeSession>, String> {
    let cfg = load_service_config()?;
    let client = reqwest::Client::new();
    let res = client
        .get(format!("{}/api/session", cfg.url))
        .basic_auth("opencode", Some(&cfg.password))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !res.status().is_success() {
        return Err(format!("Gagal ambil sesi: {}", res.status()));
    }

    let parsed: SessionsResponse = res.json().await.map_err(|e| e.to_string())?;
    Ok(parsed.data)
}

#[command]
async fn send_prompt(session_id: String, text: String) -> Result<String, String> {
    let cfg = load_service_config()?;
    let client = reqwest::Client::new();
    let res = client
        .post(format!("{}/api/session/{}/prompt", cfg.url, session_id))
        .basic_auth("opencode", Some(&cfg.password))
        .json(&serde_json::json!({ "text": text }))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !res.status().is_success() {
        let body = res.text().await.unwrap_or_default();
        return Err(format!("Gagal kirim prompt: {} - {}", res.status(), body));
    }

    Ok("Prompt terkirim".to_string())
}

/// Cek koneksi ke service OpenCode (dipakai untuk status bar di UI)
#[command]
async fn check_connection() -> Result<String, String> {
    let cfg = load_service_config()?;
    let client = reqwest::Client::new();
    let res = client
        .get(format!("{}/api/session", cfg.url))
        .basic_auth("opencode", Some(&cfg.password))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if res.status().is_success() {
        Ok(cfg.url)
    } else {
        Err(format!("Service merespon dengan status {}", res.status()))
    }
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_sessions,
            send_prompt,
            check_connection
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
