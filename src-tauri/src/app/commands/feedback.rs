#[derive(Default)]
struct FeedbackService(tokio::sync::Mutex<Option<(String, String)>>);
fn valid_feedback(category: &str, message: &str) -> bool {
    matches!(category, "general" | "bug" | "idea")
        && !message.is_empty()
        && message.encode_utf16().count() <= 1600
        && !message
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
}
#[tauri::command]
async fn send_feedback(
    category: String,
    message: String,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<()> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted Windows main window required.");
    }
    let message = message.trim().to_string();
    if !valid_feedback(&category, &message) {
        return OpResult::err("Write a message up to 1,600 characters.");
    }
    use sha2::Digest;
    let fingerprint = format!(
        "{:x}",
        sha2::Sha256::digest(
            serde_json::to_vec(&serde_json::json!([category, message])).unwrap_or_default()
        )
    );
    let state = app.state::<FeedbackService>();
    let mut pending = state.0.lock().await;
    if pending
        .as_ref()
        .is_none_or(|(hash, _)| hash != &fingerprint)
    {
        *pending = Some((fingerprint, uuid::Uuid::new_v4().to_string()));
    }
    let request_id = pending
        .as_ref()
        .map(|(_, id)| id.clone())
        .unwrap_or_default();
    let target = match feedback_identity::credential_target(&app) {
        Ok(t) => t,
        Err(_) => return OpResult::err("Secure feedback identity is unavailable."),
    };
    let identity = app.state::<feedback_identity::Service>();
    let body = match tokio::time::timeout(
        std::time::Duration::from_secs(30),
        identity.feedback_envelope(target, &request_id, &category, &message),
    )
    .await
    {
        Ok(Ok(body)) => body,
        _ => return OpResult::err("Secure feedback identity is unavailable. Please try again."),
    };
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(25))
        .connect_timeout(std::time::Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .build()
    {
        Ok(c) => c,
        Err(_) => return OpResult::err("Could not connect. Your message is still here."),
    };
    // No automatic retry: ambiguous upstream delivery must not spam Discord.
    let response = client
        .post("https://wrsnaeuzbjbqbajpesrk.supabase.co/functions/v1/kelios-feedback/v1/messages")
        .json(&body)
        .send()
        .await;
    let mut response=match response{Ok(r)=>r,Err(_)=>return OpResult::err("Delivery could not be confirmed. It may have been received; avoid sending it again immediately.")};
    let status = response.status();
    let mut bytes = Vec::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) if bytes.len() + chunk.len() <= 2048 => bytes.extend_from_slice(&chunk),
            Ok(None) => break,
            _ => {
                return OpResult::err("Delivery could not be confirmed. It may have been received.")
            }
        }
    }
    let value = serde_json::from_slice::<serde_json::Value>(&bytes).unwrap_or_default();
    if status == reqwest::StatusCode::OK
        && value.get("sent").and_then(serde_json::Value::as_bool) == Some(true)
    {
        *pending = None;
        return OpResult::ok(());
    }
    OpResult::err(match value.get("code").and_then(serde_json::Value::as_str){
      Some("rate_limited")=>"Please wait a minute before sending more feedback.",
      Some("clock_changed")=>"Correct your computer clock and try again.",
      Some("delivery_unconfirmed")=>"Delivery could not be confirmed. It may have been received; avoid sending it again immediately.",
      _=>"We couldn’t send feedback right now. Your message is still here.",
    })
}
#[cfg(test)]
mod feedback_tests {
    use super::*;
    #[test]
    fn validates_feedback_without_collecting_attachments_or_credentials() {
        assert!(valid_feedback("bug", "A problem\non the timeline."));
        assert!(!valid_feedback("unknown", "message"));
        assert!(!valid_feedback("general", ""));
        assert!(!valid_feedback("idea", &"😀".repeat(801)));
        assert!(!valid_feedback("bug", "hidden\0text"));
    }
}
