use crate::config::AppSettings;
use crate::prompt::{build_messages, PromptRequest, StreamTagParser};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

const FIRST_TOKEN_TIMEOUT: Duration = Duration::from_secs(25);
const IDLE_CHUNK_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Serialize)]
pub struct MagpieHealth {
    pub ok: bool,
    pub version: Option<String>,
    pub base_url: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TranslateChunkEvent {
    pub request_id: u64,
    pub polished_delta: String,
    pub translation_delta: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TranslateDoneEvent {
    pub request_id: u64,
    pub polished: String,
    pub translation: String,
    pub fallback_unparsed: bool,
    pub served_model: Option<String>,
    pub ttft_ms: Option<u64>,
    pub total_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct TranslateErrorEvent {
    pub request_id: u64,
    pub message: String,
    pub cancelled: bool,
}

#[derive(Deserialize)]
struct HelloResp {
    version: Option<String>,
}

#[derive(Deserialize)]
struct ModelsResp {
    data: Vec<ModelEntry>,
}

#[derive(Deserialize)]
struct ModelEntry {
    id: String,
}

pub async fn check_health(client: &reqwest::Client, settings: &AppSettings) -> MagpieHealth {
    let origin = settings.origin_url();
    let url = format!("{origin}/api/hello");
    match client
        .get(&url)
        .timeout(Duration::from_millis(800))
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => {
            let version = resp.json::<HelloResp>().await.ok().and_then(|h| h.version);
            MagpieHealth {
                ok: true,
                version,
                base_url: settings.normalized_base_url(),
                error: None,
            }
        }
        Ok(resp) => MagpieHealth {
            ok: false,
            version: None,
            base_url: settings.normalized_base_url(),
            error: Some(format!("HTTP {}", resp.status())),
        },
        Err(e) => MagpieHealth {
            ok: false,
            version: None,
            base_url: settings.normalized_base_url(),
            error: Some(e.to_string()),
        },
    }
}

pub async fn list_models(client: &reqwest::Client, settings: &AppSettings) -> Result<Vec<String>, String> {
    let url = format!("{}/models", settings.normalized_base_url());
    let resp = client
        .get(&url)
        .timeout(Duration::from_secs(3))
        .bearer_auth(settings.resolved_api_key())
        .send()
        .await
        .map_err(|e| format!("Failed to reach Magpie: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("Magpie /v1/models returned HTTP {}", resp.status()));
    }

    let parsed = resp
        .json::<ModelsResp>()
        .await
        .map_err(|e| format!("Invalid /v1/models JSON: {e}"))?;

    let mut ids: Vec<String> = parsed.data.into_iter().map(|m| m.id).collect();
    ids.sort_by(|a, b| {
        let a_group = a.starts_with("group/");
        let b_group = b.starts_with("group/");
        b_group.cmp(&a_group).then_with(|| a.cmp(b))
    });
    Ok(ids)
}

pub async fn stream_translation(
    app: AppHandle,
    client: reqwest::Client,
    request_id: u64,
    settings: AppSettings,
    req: PromptRequest,
) {
    let started = Instant::now();
    let first_token_deadline = tokio::time::Instant::now() + FIRST_TOKEN_TIMEOUT;
    let url = format!("{}/chat/completions", settings.normalized_base_url());
    let messages: Vec<serde_json::Value> = build_messages(&req)
        .into_iter()
        .map(|(role, content)| json!({ "role": role, "content": content }))
        .collect();

    let mut body = json!({
        "model": settings.model,
        "stream": true,
        "messages": messages,
    });

    let effort = settings.reasoning_effort.trim();
    if !effort.is_empty() && effort != "default" {
        body["reasoning_effort"] = json!(effort);
    }

    let resp = match tokio::time::timeout_at(
        first_token_deadline,
        client
            .post(&url)
            .bearer_auth(settings.resolved_api_key())
            .json(&body)
            .send(),
    )
    .await
    {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => {
            let _ = app.emit(
                "translate:error",
                TranslateErrorEvent {
                    request_id,
                    message: format!("Could not reach Magpie at {}: {e}", settings.normalized_base_url()),
                    cancelled: false,
                },
            );
            return;
        }
        Err(_) => {
            let _ = app.emit(
                "translate:error",
                TranslateErrorEvent {
                    request_id,
                    message: "Timed out waiting for Magpie response headers.".to_string(),
                    cancelled: false,
                },
            );
            return;
        }
    };

    if !resp.status().is_success() {
        let status = resp.status();
        let err_body = tokio::time::timeout_at(first_token_deadline, resp.text())
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default();
        let message = extract_error_message(status.as_u16(), &err_body);
        emit_stream_error(&app, request_id, &message);
        return;
    }

    let mut stream = resp.bytes_stream();
    let mut line_buf = Vec::new();
    let mut parser = StreamTagParser::new();
    let mut served_model: Option<String> = None;
    let mut ttft_ms: Option<u64> = None;
    let mut got_done = false;

    loop {
        let deadline = if ttft_ms.is_none() {
            first_token_deadline
        } else {
            tokio::time::Instant::now() + IDLE_CHUNK_TIMEOUT
        };

        let next_item = match tokio::time::timeout_at(deadline, stream.next()).await {
            Ok(item) => item,
            Err(_) => {
                let _ = app.emit(
                    "translate:error",
                    TranslateErrorEvent {
                        request_id,
                        message: if ttft_ms.is_none() {
                            "Timed out waiting for first token from Magpie.".to_string()
                        } else {
                            "Stream stalled (idle timeout).".to_string()
                        },
                        cancelled: false,
                    },
                );
                return;
            }
        };

        let Some(chunk_res) = next_item else {
            break;
        };

        let bytes = match chunk_res {
            Ok(b) => b,
            Err(e) => {
                let _ = app.emit(
                    "translate:error",
                    TranslateErrorEvent {
                        request_id,
                        message: format!("Stream read error: {e}"),
                        cancelled: false,
                    },
                );
                return;
            }
        };

        line_buf.extend_from_slice(&bytes);

        while let Some(line) = take_sse_line(&mut line_buf) {
            let line = match line {
                Ok(line) => line,
                Err(_) => {
                    emit_stream_error(&app, request_id, "Magpie sent invalid UTF-8 in the stream.");
                    return;
                }
            };
            let trimmed = line.trim();
            // Ignore empty lines and SSE comment lines like ": keepalive"
            if trimmed.is_empty() || trimmed.starts_with(':') {
                continue;
            }
            let Some(data) = trimmed.strip_prefix("data:") else {
                continue;
            };
            let data = data.trim();
            if data == "[DONE]" {
                got_done = true;
                break;
            }

            let Ok(obj) = serde_json::from_str::<serde_json::Value>(data) else {
                emit_stream_error(&app, request_id, "Magpie sent invalid JSON in the stream.");
                return;
            };
            if served_model.is_none() {
                served_model = obj.get("model").and_then(|m| m.as_str()).map(String::from);
            }
            if let Some(content) = obj
                .get("choices")
                .and_then(|c| c.as_array())
                .and_then(|arr| arr.first())
                .and_then(|c0| c0.get("delta"))
                .and_then(|d| d.get("content"))
                .and_then(|s| s.as_str())
            {
                if !content.is_empty() {
                    if ttft_ms.is_none() {
                        ttft_ms = Some(started.elapsed().as_millis() as u64);
                    }
                    let delta = parser.push(content);
                    if !delta.polished_delta.is_empty() || !delta.translation_delta.is_empty() {
                        let _ = app.emit(
                            "translate:chunk",
                            TranslateChunkEvent {
                                request_id,
                                polished_delta: delta.polished_delta,
                                translation_delta: delta.translation_delta,
                            },
                        );
                    }
                }
            }
        }

        if got_done {
            break;
        }
    }

    if !got_done || ttft_ms.is_none() {
        emit_stream_error(&app, request_id, "Magpie stream ended without a complete response.");
        return;
    }

    let finalized = parser.finish();
    let _ = app.emit(
        "translate:done",
        TranslateDoneEvent {
            request_id,
            polished: finalized.polished,
            translation: finalized.translation,
            fallback_unparsed: finalized.fallback_unparsed,
            served_model,
            ttft_ms,
            total_ms: started.elapsed().as_millis() as u64,
        },
    );
}

fn take_sse_line(buf: &mut Vec<u8>) -> Option<Result<String, std::string::FromUtf8Error>> {
    let end = buf.iter().position(|&b| b == b'\n')?;
    let mut bytes: Vec<u8> = buf.drain(..=end).collect();
    bytes.pop();
    if bytes.last() == Some(&b'\r') {
        bytes.pop();
    }
    Some(String::from_utf8(bytes))
}

fn emit_stream_error(app: &AppHandle, request_id: u64, message: &str) {
    let _ = app.emit(
        "translate:error",
        TranslateErrorEvent { request_id, message: message.into(), cancelled: false },
    );
}

pub fn extract_error_message(status_code: u16, body: &str) -> String {
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(body) {
        if let Some(msg) = val
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(|m| m.as_str())
            .or_else(|| val.get("message").and_then(|m| m.as_str()))
        {
            let cleaned: String = msg.trim().chars().take(240).collect();
            if !cleaned.is_empty() {
                return format!("Magpie HTTP {status_code}: {cleaned}");
            }
        }
    }
    format!("Magpie returned HTTP {status_code}.")
}

#[cfg(test)]
mod tests {
    use super::{extract_error_message, take_sse_line};

    #[test]
    fn preserves_unicode_across_every_transport_boundary() {
        let line = "data: {\"text\":\"中🙂\"}";
        let bytes = format!("{line}\r\n").into_bytes();
        for split in 0..bytes.len() {
            let mut buf = bytes[..split].to_vec();
            assert!(take_sse_line(&mut buf).is_none());
            buf.extend_from_slice(&bytes[split..]);
            assert_eq!(take_sse_line(&mut buf).unwrap().unwrap(), line);
            assert!(buf.is_empty());
        }
    }

    #[test]
    fn rejects_invalid_utf8_instead_of_replacing_it() {
        let mut buf = b"data: \xff\n".to_vec();
        assert!(take_sse_line(&mut buf).unwrap().is_err());
    }

    #[test]
    fn extracts_openai_error_message_and_hides_raw_html() {
        let json_err = r#"{"error":{"message":"magpie knows no model \"group/translate\""}}"#;
        assert_eq!(
            extract_error_message(404, json_err),
            "Magpie HTTP 404: magpie knows no model \"group/translate\""
        );

        let html_err = "<html><body><h1>502 Bad Gateway</h1><p>internal stack</p></body></html>";
        assert_eq!(extract_error_message(502, html_err), "Magpie returned HTTP 502.");
    }
}
