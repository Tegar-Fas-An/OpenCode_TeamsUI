use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::ipc::Channel;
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
    let raw = std::fs::read_to_string(&path)
        .map_err(|e| format!("Gagal membaca {}: {}", path.display(), e))?;
    serde_json::from_str(&raw).map_err(|e| format!("Gagal parse service.json: {}", e))
}

// ---------- Types yang dikirim ke frontend ----------

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SessionInfo {
    pub id: String,
    pub title: Option<String>,
    #[serde(default)]
    pub directory: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SessionsResponse {
    data: Vec<SessionInfo>,
}

#[derive(Debug, Serialize)]
struct SessionItem {
    id: String,
    title: String,
}

#[derive(Debug, Serialize)]
struct MessagePart {
    kind: String,
    text: String,
    #[serde(default)]
    tool_name: Option<String>,
    #[serde(default)]
    tool_input: Option<String>,
    #[serde(default)]
    tool_output: Option<String>,
}

#[derive(Debug, Serialize)]
struct ChatMessage {
    id: String,
    role: String,
    parts: Vec<MessagePart>,
    created: i64,
    /// true kalau assistant sudah selesai memproses (finish != null)
    finished: bool,
}

#[derive(Debug, Deserialize)]
struct RawContentPart {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    call: Option<RawToolCall>,
    #[serde(default)]
    state: Option<RawToolState>,
    #[serde(default)]
    name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawToolCall {
    #[serde(default)]
    tool: Option<String>,
    #[serde(default)]
    state: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct RawToolState {
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    input: Option<serde_json::Value>,
    #[serde(default)]
    content: Option<Vec<RawContentPart>>,
}

/// Ekstrak teks dari content array tool output (type: text)
fn extract_tool_output(content: &[RawContentPart]) -> String {
    content
        .iter()
        .filter(|p| p.kind == "text")
        .filter_map(|p| p.text.as_ref())
        .cloned()
        .collect::<Vec<_>>()
        .join("\n")
}

#[derive(Debug, Deserialize)]
struct RawMessage {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    time: RawTime,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    content: Option<Vec<RawContentPart>>,
    #[serde(default)]
    finish: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
struct RawTime {
    #[serde(default)]
    created: Option<i64>,
    #[serde(default)]
    completed: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct MessagesResponse {
    data: Vec<RawMessage>,
}

// ---------- Model ----------

#[derive(Debug, Deserialize)]
struct ModelsResponse {
    data: Vec<ModelInfo>,
}

#[derive(Debug, Deserialize, Serialize)]
struct ModelInfo {
    id: String,
    #[serde(rename = "providerID")]
    provider_id: String,
    #[serde(default)]
    name: Option<String>,
}

#[derive(Debug, Serialize)]
struct ModelOption {
    id: String,
    provider_id: String,
    name: String,
}

// ---------- Realtime event stream ----------

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type")]
pub enum ServerEvent {
    /// Delta teks streaming dari assistant
    TextDelta {
        session_id: String,
        message_id: String,
        text: String,
    },
    /// Assistant mulai berpikir (reasoning)
    ReasoningDelta {
        session_id: String,
        message_id: String,
        text: String,
    },
    /// Tool dipanggil
    ToolCalled {
        session_id: String,
        message_id: String,
        tool: String,
        input: String,
    },
    /// Tool selesai
    ToolSuccess {
        session_id: String,
        message_id: String,
        tool: String,
    },
    /// Tool gagal
    ToolFailed {
        session_id: String,
        message_id: String,
        tool: String,
    },
    /// Step baru dimulai (thinking / working)
    StepStarted {
        session_id: String,
        message_id: String,
        agent: String,
    },
    /// Step selesai
    StepEnded {
        session_id: String,
        message_id: String,
    },
    /// Sesi selesai memproses (idle / execution succeeded / failed) - frontend reload pesan
    SessionIdle {
        session_id: String,
    },
    /// Sesi mulai memproses
    ExecutionStarted {
        session_id: String,
    },
    /// Sesi di-fork
    SessionForked {
        session_id: String,
    },
    /// Sesi di-rename
    SessionRenamed {
        session_id: String,
        title: String,
    },
    /// Event lain (debug)
    Other {
        event_type: String,
    },
}

/// Parse satu event mentah dari SSE stream menjadi ServerEvent
fn parse_event(raw: &serde_json::Value) -> Option<ServerEvent> {
    let event_type = raw.get("type")?.as_str()?;
    let data = raw.get("data")?;

    let session_id = data
        .get("sessionID")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    match event_type {
        "session.text.delta" => Some(ServerEvent::TextDelta {
            session_id,
            message_id: data.get("assistantMessageID").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            text: data.get("delta").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        }),
        "session.reasoning.delta" => Some(ServerEvent::ReasoningDelta {
            session_id,
            message_id: data.get("assistantMessageID").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            text: data.get("delta").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        }),
        "session.tool.called" => {
            let tool = data
                .get("native")
                .and_then(|n| n.get("tool"))
                .and_then(|t| t.as_str())
                .unwrap_or("tool")
                .to_string();
            let input = data
                .get("input")
                .map(|v| v.to_string())
                .unwrap_or_default();
            Some(ServerEvent::ToolCalled {
                session_id,
                message_id: data.get("assistantMessageID").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                tool,
                input,
            })
        }
        "session.tool.success" => Some(ServerEvent::ToolSuccess {
            session_id,
            message_id: data.get("assistantMessageID").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            tool: data
                .get("native")
                .and_then(|n| n.get("tool"))
                .and_then(|t| t.as_str())
                .unwrap_or("tool")
                .to_string(),
        }),
        "session.tool.failed" => Some(ServerEvent::ToolFailed {
            session_id,
            message_id: data.get("assistantMessageID").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            tool: data
                .get("native")
                .and_then(|n| n.get("tool"))
                .and_then(|t| t.as_str())
                .unwrap_or("tool")
                .to_string(),
        }),
        "session.step.started" => Some(ServerEvent::StepStarted {
            session_id,
            message_id: data.get("assistantMessageID").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            agent: data.get("agent").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        }),
        "session.step.ended" => Some(ServerEvent::StepEnded {
            session_id,
            message_id: data.get("assistantMessageID").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        }),
        "session.idle" | "session.execution.succeeded" | "session.execution.failed" => {
            Some(ServerEvent::SessionIdle { session_id })
        }
        "session.execution.started" => Some(ServerEvent::ExecutionStarted { session_id }),
        "session.forked" => Some(ServerEvent::SessionForked { session_id }),
        "session.renamed" => Some(ServerEvent::SessionRenamed {
            session_id,
            title: data.get("title").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        }),
        _ => Some(ServerEvent::Other {
            event_type: event_type.to_string(),
        }),
    }
}

/// Subscribe ke /api/event (SSE) dan forward event ke channel frontend
#[command]
async fn subscribe_events(channel: Channel<ServerEvent>) -> Result<(), String> {
    let cfg = load_service_config()?;
    let client = reqwest::Client::new();

    let res = client
        .get(format!("{}/api/event", cfg.url))
        .basic_auth("opencode", Some(&cfg.password))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !res.status().is_success() {
        return Err(format!("Gagal subscribe event: {}", res.status()));
    }

    let mut stream = res.bytes_stream();
    use futures_util::StreamExt;

    // Buffer untuk event SSE yang terpotong antar chunk TCP
    let mut buf = String::new();

    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| e.to_string())?;
        buf.push_str(&String::from_utf8_lossy(&chunk));

        // Event SSE dipisahkan oleh baris kosong ("\n\n")
        while let Some(pos) = buf.find("\n\n") {
            let raw_event = buf[..pos].to_string();
            buf.drain(..pos + 2);

            // Ambil payload dari baris "data: ..."
            for line in raw_event.lines() {
                let Some(payload) = line.strip_prefix("data: ") else {
                    continue;
                };
                let Ok(json) = serde_json::from_str::<serde_json::Value>(payload) else {
                    continue;
                };
                if let Some(evt) = parse_event(&json) {
                    if channel.send(evt).is_err() {
                        return Ok(()); // frontend sudah close
                    }
                }
            }
        }
    }

    Ok(())
}

// ---------- Commands ----------

#[command]
async fn get_sessions() -> Result<Vec<SessionItem>, String> {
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
    Ok(parsed
        .data
        .into_iter()
        .map(|s| SessionItem {
            id: s.id,
            title: s.title.unwrap_or_else(|| "(tanpa judul)".to_string()),
        })
        .collect())
}

#[command]
async fn get_messages(session_id: String) -> Result<Vec<ChatMessage>, String> {
    let cfg = load_service_config()?;
    let client = reqwest::Client::new();
    let res = client
        .get(format!("{}/api/session/{}/message", cfg.url, session_id))
        .basic_auth("opencode", Some(&cfg.password))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !res.status().is_success() {
        return Err(format!("Gagal ambil pesan: {}", res.status()));
    }

    let parsed: MessagesResponse = res.json().await.map_err(|e| e.to_string())?;

    let mut out: Vec<ChatMessage> = Vec::new();
    for m in parsed.data {
        // Hanya tampilkan pesan user & assistant, lewati event lain (idle, model-switched, dll.)
        if m.kind != "user" && m.kind != "assistant" {
            continue;
        }

        let role = m.kind.clone();
        let mut parts: Vec<MessagePart> = Vec::new();

        if role == "user" {
            if let Some(t) = m.text {
                if !t.trim().is_empty() {
                    parts.push(MessagePart { kind: "text".into(), text: t, tool_name: None, tool_input: None, tool_output: None });
                }
            }
        } else {
            // Assistant: ekstrak semua parts (text, reasoning, tool) supaya detail proses terlihat
            if let Some(content) = m.content {
                for p in content {
                    match p.kind.as_str() {
                        "text" => {
                            if let Some(t) = p.text {
                                if !t.trim().is_empty() {
                                    parts.push(MessagePart { kind: "text".into(), text: t, tool_name: None, tool_input: None, tool_output: None });
                                }
                            }
                        }
                        "reasoning" => {
                            if let Some(t) = p.text {
                                if !t.trim().is_empty() {
                                    parts.push(MessagePart { kind: "reasoning".into(), text: t, tool_name: None, tool_input: None, tool_output: None });
                                }
                            }
                        }
                        "tool" => {
                            // Nama tool: part.name langsung, fallback ke call.tool
                            let tool_name = p
                                .name
                                .clone()
                                .or_else(|| p.call.as_ref().and_then(|c| c.tool.clone()));
                            // Input tool
                            let tool_input = p
                                .state
                                .as_ref()
                                .and_then(|s| s.input.as_ref())
                                .map(|v| v.to_string())
                                .or_else(|| {
                                    p.call
                                        .as_ref()
                                        .and_then(|c| c.state.as_ref())
                                        .map(|v| v.to_string())
                                });
                            // Output tool (shell result, dll.)
                            let tool_output = p
                                .state
                                .as_ref()
                                .and_then(|s| s.content.as_ref())
                                .map(|c| extract_tool_output(c))
                                .filter(|s| !s.trim().is_empty());

                            parts.push(MessagePart {
                                kind: "tool".into(),
                                text: tool_name.clone().unwrap_or_else(|| "tool".to_string()),
                                tool_name,
                                tool_input,
                                tool_output,
                            });
                        }
                        _ => {}
                    }
                }
            }
        }

        // Lewati pesan tanpa teks (mis. pesan assistant yang cuma reasoning)
        if parts.is_empty() {
            continue;
        }

        out.push(ChatMessage {
            id: m.id,
            role,
            parts,
            created: m.time.created.unwrap_or(0),
            finished: m.finish.is_some() || m.time.completed.is_some(),
        });
    }

    // Urutkan dari lama ke baru supaya muncul seperti percakapan
    out.sort_by_key(|m| m.created);
    Ok(out)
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
        let status = res.status();
        let body = res.text().await.unwrap_or_default();
        return Err(format!("Gagal kirim prompt: {} - {}", status, body));
    }

    Ok("Prompt terkirim".to_string())
}

/// Hentikan proses yang sedang berjalan di sesi
#[command]
async fn interrupt_session(session_id: String) -> Result<(), String> {
    let cfg = load_service_config()?;
    let client = reqwest::Client::new();
    let res = client
        .post(format!("{}/api/session/{}/interrupt", cfg.url, session_id))
        .basic_auth("opencode", Some(&cfg.password))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !res.status().is_success() {
        let status = res.status();
        let body = res.text().await.unwrap_or_default();
        return Err(format!("Gagal interrupt: {} - {}", status, body));
    }

    Ok(())
}

/// Fork sesi saat ini
#[command]
async fn fork_session(session_id: String) -> Result<String, String> {
    let cfg = load_service_config()?;
    let client = reqwest::Client::new();
    // Endpoint butuh body JSON (boleh object kosong) - tanpa body malah 400 "Expected object"
    let res = client
        .post(format!("{}/api/session/{}/fork", cfg.url, session_id))
        .basic_auth("opencode", Some(&cfg.password))
        .json(&serde_json::json!({}))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !res.status().is_success() {
        let status = res.status();
        let body = res.text().await.unwrap_or_default();
        return Err(format!("Gagal fork: {} - {}", status, body));
    }

    let json: serde_json::Value = res.json().await.map_err(|e| e.to_string())?;
    let new_id = json
        .get("data")
        .and_then(|d| d.get("id"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    if new_id.is_empty() {
        return Err("Respons fork tidak berisi id sesi baru".to_string());
    }

    Ok(new_id)
}

/// Undo seperti OpenCode Desktop: stage revert ke pesan user terakhir, lalu commit.
/// Mengembalikan teks pesan user tersebut supaya bisa dimasukkan lagi ke kolom input.
#[command]
async fn revert_session(session_id: String) -> Result<String, String> {
    let cfg = load_service_config()?;
    let client = reqwest::Client::new();

    // 1. Ambil daftar pesan, cari pesan user TERAKHIR yang sudah selesai
    let res = client
        .get(format!("{}/api/session/{}/message", cfg.url, session_id))
        .basic_auth("opencode", Some(&cfg.password))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !res.status().is_success() {
        return Err(format!("Gagal ambil pesan untuk revert: {}", res.status()));
    }

    let parsed: MessagesResponse = res.json().await.map_err(|e| e.to_string())?;

    // Pesan diurutkan baru->lama oleh API; cari user message pertama (terbaru)
    let last_user_msg = parsed
        .data
        .iter()
        .find(|m| m.kind == "user")
        .ok_or("Tidak ada pesan user untuk di-revert")?;

    // Simpan teks pesan user supaya bisa dikembalikan ke kolom input
    let restored_text = last_user_msg.text.clone().unwrap_or_default();

    // 2. Stage revert ke messageID tersebut
    let stage_res = client
        .post(format!("{}/api/session/{}/revert/stage", cfg.url, session_id))
        .basic_auth("opencode", Some(&cfg.password))
        .json(&serde_json::json!({ "messageID": last_user_msg.id }))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !stage_res.status().is_success() {
        let status = stage_res.status();
        let body = stage_res.text().await.unwrap_or_default();
        return Err(format!("Gagal stage revert: {} - {}", status, body));
    }

    // 3. Commit revert
    let commit_res = client
        .post(format!("{}/api/session/{}/revert/commit", cfg.url, session_id))
        .basic_auth("opencode", Some(&cfg.password))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !commit_res.status().is_success() {
        let status = commit_res.status();
        let body = commit_res.text().await.unwrap_or_default();
        return Err(format!("Gagal commit revert: {} - {}", status, body));
    }

    Ok(restored_text)
}

/// Daftar model yang tersedia
#[command]
async fn get_models() -> Result<Vec<ModelOption>, String> {
    let cfg = load_service_config()?;
    let client = reqwest::Client::new();
    let res = client
        .get(format!("{}/api/model", cfg.url))
        .basic_auth("opencode", Some(&cfg.password))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !res.status().is_success() {
        return Err(format!("Gagal ambil model: {}", res.status()));
    }

    let parsed: ModelsResponse = res.json().await.map_err(|e| e.to_string())?;
    Ok(parsed
        .data
        .into_iter()
        .map(|m| ModelOption {
            name: m.name.unwrap_or_else(|| m.id.clone()),
            id: m.id,
            provider_id: m.provider_id,
        })
        .collect())
}

/// Ganti model yang dipakai sesi
#[command]
async fn set_session_model(
    session_id: String,
    model_id: String,
    provider_id: String,
) -> Result<(), String> {
    let cfg = load_service_config()?;
    let client = reqwest::Client::new();
    let res = client
        .post(format!("{}/api/session/{}/model", cfg.url, session_id))
        .basic_auth("opencode", Some(&cfg.password))
        .json(&serde_json::json!({
            "model": {
                "id": model_id,
                "providerID": provider_id
            }
        }))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !res.status().is_success() {
        let status = res.status();
        let body = res.text().await.unwrap_or_default();
        return Err(format!("Gagal ganti model: {} - {}", status, body));
    }

    Ok(())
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
            get_messages,
            send_prompt,
            interrupt_session,
            fork_session,
            revert_session,
            get_models,
            set_session_model,
            subscribe_events,
            check_connection
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
