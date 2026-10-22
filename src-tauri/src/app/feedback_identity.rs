//! Feedback signing identity, independent of licensing and accounts.
#[path = "feedback_identity/store.rs"]
mod store;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use ed25519_dalek::{Signer, SigningKey};
use zeroize::Zeroizing;

#[derive(Default)]
pub struct Service(tokio::sync::Mutex<Option<SigningKey>>);

pub fn credential_target(app: &tauri::AppHandle) -> Result<String, &'static str> {
    use sha2::Digest;
    use tauri::Manager;
    let directory = app.path().app_config_dir().map_err(|_| "secure_store")?;
    Ok(format!("Kelios/FeedbackIdentity/v1/{}/{:x}",
        if cfg!(debug_assertions) { "dev" } else { "release" },
        sha2::Sha256::digest(directory.to_string_lossy().as_bytes())))
}

fn envelope(signer: &SigningKey, request_id: &str, category: &str, message: &str, timestamp: u64)
    -> Result<serde_json::Value, &'static str> {
    let device = URL_SAFE_NO_PAD.encode(signer.verifying_key().as_bytes());
    let proof = serde_json::to_vec(&serde_json::json!([
        "kelios-feedback-v1", request_id, device, category, message, timestamp
    ])).map_err(|_| "secure_store")?;
    Ok(serde_json::json!({"protocol_version": 1, "request_id": request_id,
        "device_public_key": device, "category": category, "message": message,
        "timestamp": timestamp, "signature": URL_SAFE_NO_PAD.encode(signer.sign(&proof).to_bytes())}))
}
impl Service {
    pub async fn feedback_envelope(&self, target: String, request_id: &str, category: &str, message: &str)
        -> Result<serde_json::Value, &'static str> {
        let mut slot = self.0.lock().await;
        if slot.is_none() {
            let mut seed = Zeroizing::new([0u8; 32]);
            if let Some(saved) = store::read(&target)? {
                if saved.len() != 32 { return Err("secure_store"); }
                seed.copy_from_slice(&saved);
            } else {
                getrandom::fill(&mut *seed).map_err(|_| "secure_store")?;
                store::write(&target, &*seed)?;
            }
            *slot = Some(SigningKey::from_bytes(&seed));
        }
        let timestamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| "clock_changed")?.as_secs();
        envelope(slot.as_ref().ok_or("secure_store")?, request_id, category, message, timestamp)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signature, Verifier};
    #[test]
    fn preserves_feedback_protocol_without_license_state() {
        let key = SigningKey::from_bytes(&[7; 32]);
        let body = envelope(&key, "request", "bug", "Test feedback", 123).unwrap();
        let proof = serde_json::to_vec(&serde_json::json!([
            "kelios-feedback-v1", "request", body["device_public_key"], "bug", "Test feedback", 123
        ])).unwrap();
        let bytes = URL_SAFE_NO_PAD.decode(body["signature"].as_str().unwrap()).unwrap();
        key.verifying_key().verify(&proof, &Signature::from_slice(&bytes).unwrap()).unwrap();
    }
}
