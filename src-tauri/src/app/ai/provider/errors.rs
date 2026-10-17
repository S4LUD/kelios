use super::*;

pub(super) fn status_error(status: u16) -> AiError {
    match status {
        401 => AiError::InvalidKey,
        402 => AiError::Credits,
        403 => AiError::Refused,
        404 => AiError::RouteUnavailable,
        400 | 422 => AiError::UnsupportedModel,
        _ => AiError::Connection,
    }
}
pub(super) fn classify_error(status: u16, path: &str, body: &[u8]) -> AiError {
    if status == 404 && path == "/api/v1/chat/completions" {
        // Inspect bounded data locally; only return a fixed safe category,
        // never provider text, metadata, paths, prompts or credentials.
        if let Ok(value) = serde_json::from_slice::<Value>(body) {
            let message = value["error"]["message"]
                .as_str()
                .unwrap_or("")
                .to_ascii_lowercase();
            if message.contains("data policy")
                || message.contains("data policies")
                || message.contains("privacy")
                || message.contains("zero data retention")
                || message.contains("zdr")
            {
                return AiError::PrivacyRoute;
            }
        }
    }
    status_error(status)
}
pub(super) fn retry_delay(
    status: u16,
    header: Option<&str>,
    attempt: usize,
) -> Result<Option<Duration>, AiError> {
    if !matches!(status, 429 | 502 | 503 | 504) || attempt >= 2 {
        return Ok(None);
    }
    let seconds = match header {
        Some(v) => v.parse::<u64>().map_err(|_| AiError::Connection)?,
        None => (attempt + 1) as u64,
    };
    // Refuse an excessive/unparseable wait, never retry earlier than requested.
    if seconds > 30 {
        return Err(AiError::Connection);
    }
    Ok(Some(Duration::from_secs(seconds)))
}
