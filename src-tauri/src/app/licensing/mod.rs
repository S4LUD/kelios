mod receipt;
mod store;
pub mod policy;
#[cfg(test)]
mod qualification;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use ed25519_dalek::{Signer, SigningKey};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;
use zeroize::{Zeroize, Zeroizing};

#[derive(Default)]
pub struct Service {
    inner: Mutex<Option<Runtime>>,
    // A verified authorization view remains readable during network refresh.
    // It contains no key/token and rechecks expiry and clock rollback locally.
    authorization: std::sync::Mutex<Option<AuthorizationView>>,
}
struct AuthorizationView {
    features: policy::FeatureAccess,
    deadline: u64,
    trusted_time: u64,
    anchor: Instant,
}
impl AuthorizationView {
    fn from_runtime(runtime: &Runtime) -> Self {
        let checked = snapshot(runtime);
        Self { features: checked.features, deadline: checked.offline_until.unwrap_or(0),
            trusted_time: unix().max(runtime.cache.trusted_time.saturating_add(runtime.anchor.elapsed().as_secs())), anchor: Instant::now() }
    }
    fn access_at(&self, wall: u64, elapsed: u64) -> policy::FeatureAccess {
        if clock_rollback(wall,self.trusted_time) || wall.max(self.trusted_time.saturating_add(elapsed)) >= self.deadline { return Default::default(); }
        self.features
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cache {
    version: u32,
    seed: String,
    receipt: Option<String>,
    trusted_time: u64,
    terminal: Option<String>,
    #[serde(default)]
    contact_email: Option<String>,
}
impl Drop for Cache {
    fn drop(&mut self) {
        self.seed.zeroize();
        if let Some(token) = &mut self.receipt {
            token.zeroize();
        }
    }
}
struct Runtime {
    cache: Cache,
    target: String,
    anchor: Instant,
    attempt: Option<Instant>,
    connected: bool,
}
#[derive(Serialize)]
pub struct Snapshot {
    pub features: policy::FeatureAccess,
    pub state: LicenseState,
    pub kind: Option<String>,
    pub expires_at: Option<u64>,
    pub offline_until: Option<u64>,
    pub device_name: String,
    pub message: String,
    pub contact_email: Option<String>,
}
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LicenseState {
    Unactivated,
    ActiveOnline,
    ActiveOffline,
    NeedsOnlineCheck,
    LicenseExpired,
    LicenseRevoked,
    ActivationRevoked,
    ServiceError,
}
impl From<&str> for LicenseState {
    fn from(code: &str) -> Self {
        match code {
            "unactivated" => Self::Unactivated,
            "active_online" => Self::ActiveOnline,
            "active_offline" => Self::ActiveOffline,
            "needs_online_check" => Self::NeedsOnlineCheck,
            "license_expired" => Self::LicenseExpired,
            "license_revoked" => Self::LicenseRevoked,
            "activation_revoked" => Self::ActivationRevoked,
            _ => Self::ServiceError,
        }
    }
}
impl LicenseState {
    fn code(self) -> &'static str {
        match self {
            Self::Unactivated => "unactivated",
            Self::ActiveOnline => "active_online",
            Self::ActiveOffline => "active_offline",
            Self::NeedsOnlineCheck => "needs_online_check",
            Self::LicenseExpired => "license_expired",
            Self::LicenseRevoked => "license_revoked",
            Self::ActivationRevoked => "activation_revoked",
            Self::ServiceError => "service_error",
        }
    }
}
fn unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|v| v.as_secs())
        .unwrap_or(0)
}
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn public(key: &SigningKey) -> String {
    URL_SAFE_NO_PAD.encode(key.verifying_key().as_bytes())
}
fn key(cache: &Cache) -> Result<SigningKey, &'static str> {
    let mut bytes = Zeroizing::new(
        URL_SAFE_NO_PAD
            .decode(&cache.seed)
            .map_err(|_| "secure_store")?,
    );
    if bytes.len() != 32 || URL_SAFE_NO_PAD.encode(&*bytes) != cache.seed {
        return Err("secure_store");
    }
    let mut seed = [0; 32];
    seed.copy_from_slice(&bytes);
    bytes.zeroize();
    let key = SigningKey::from_bytes(&seed);
    seed.zeroize();
    Ok(key)
}
fn save(runtime: &Runtime) -> Result<(), &'static str> {
    let bytes = Zeroizing::new(serde_json::to_vec(&runtime.cache).map_err(|_| "secure_store")?);
    store::write(&runtime.target, &bytes)
}
fn load(target: String) -> Result<Runtime, &'static str> {
    let cache = if let Some(bytes) = store::read(&target)? {
        serde_json::from_slice::<Cache>(&bytes).map_err(|_| "secure_store")?
    } else {
        let mut bytes = Zeroizing::new([0u8; 32]);
        getrandom::fill(&mut *bytes).map_err(|_| "secure_store")?;
        Cache {
            version: 1,
            seed: URL_SAFE_NO_PAD.encode(&*bytes),
            receipt: None,
            trusted_time: unix(),
            terminal: None,
            contact_email: None,
        }
    };
    if cache.version != 1
        || cache.terminal.as_deref().is_some_and(|s| {
            !matches!(
                s,
                "license_expired" | "license_revoked" | "activation_revoked"
            )
        })
    {
        return Err("secure_store");
    }
    let _ = key(&cache)?;
    let runtime = Runtime {
        cache,
        target,
        anchor: Instant::now(),
        attempt: None,
        connected: false,
    };
    save(&runtime)?;
    Ok(runtime)
}
fn clock_rollback(wall: u64, trusted: u64) -> bool {
    wall.saturating_add(120) < trusted
}
fn snapshot(r: &Runtime) -> Snapshot {
    snapshot_with_clock(r, unix(), r.anchor.elapsed().as_secs(), receipt::verify)
}
// Production always supplies the pinned verifier above. Explicit clock inputs
// let qualification simulate suspension and rollback without changing the OS.
fn snapshot_with_clock(
    r: &Runtime,
    wall: u64,
    elapsed: u64,
    verify: impl FnOnce(&str, &str) -> Result<receipt::Claims, &'static str>,
) -> Snapshot {
    let mut s = Snapshot {
        features: policy::FeatureAccess::default(),
        state: "unactivated".into(),
        kind: None,
        expires_at: None,
        offline_until: None,
        device_name: "This Windows installation".into(),
        message:
            "Free plan. Activate Pro for advanced exports, Smart Zoom export, AI editing and styling."
                .into(),
        contact_email: r.cache.contact_email.clone(),
    };
    if let Some(code) = &r.cache.terminal {
        s.state = code.as_str().into();
        s.message = message(code).into();
    }
    let Some(token) = &r.cache.receipt else {
        return s;
    };
    let checked = key(&r.cache).and_then(|k| verify(token, &public(&k)));
    let c = match checked {
        Ok(c) => c,
        Err(code) => {
            s.state = "needs_online_check".into();
            s.message = message(code).into();
            return s;
        }
    };
    s.kind = Some(c.kind.clone());
    s.expires_at = c.license_expires_at;
    s.offline_until = Some(c.exp);
    if r.cache.terminal.is_some() {
        return s;
    }
    let now = wall.max(
        r.cache
            .trusted_time
            .saturating_add(elapsed),
    );
    if clock_rollback(wall, r.cache.trusted_time) {
        s.state = "needs_online_check".into();
        s.message = "Your computer clock changed. Correct it and check your license online.".into();
    } else if now >= c.exp {
        s.state = if c.license_expires_at.is_some_and(|e| now >= e) {
            "license_expired"
        } else {
            "needs_online_check"
        }
        .into();
        s.message = message(s.state.code()).into();
    } else {
        s.state = if r.connected {
            "active_online"
        } else {
            "active_offline"
        }
        .into();
        s.message = if r.connected {
            "License verified."
        } else {
            "License verified locally. We’ll refresh it when due."
        }
        .into();
    }
    s.features = policy::FeatureAccess::verified(s.state, &c);
    if matches!(s.state,LicenseState::ActiveOnline|LicenseState::ActiveOffline) && c.entitlements.is_empty() {
        s.message = "This receipt has no Pro grants. Connect and check your license to load its approved features.".into();
    }
    s
}
pub fn message(code: &str) -> &'static str {
    match code{
 "invalid_email"=>"Enter a valid email address, or leave the optional email blank.",
 "secure_store"=>"Windows secure license storage is unavailable or invalid. No plaintext fallback was used.",
 "invalid_license"=>"That key could not be activated. Check it and try again.",
 "license_expired"=>"Your license has expired. Existing projects and running jobs remain available.",
 "license_revoked"|"activation_revoked"=>"This license or installation is no longer active. Contact the owner for help.",
 "device_limit_reached"=>"Both device slots are in use. Deactivate another installation or contact the owner.",
 "rate_limited"=>"Too many license checks. Wait a minute and try again.",
 "needs_online_check"=>"Your offline license check has expired. Connect to the internet and check again.",
 "invalid_request"=>"Enter a valid license key and a device name up to 80 characters.",
 "invalid_receipt"|"unsupported_signer"=>"The license receipt could not be verified. Update Kelios or check again.",
 "clock_changed"=>"Correct your computer clock before activating or checking the license.",
 _=>"License verification is temporarily unavailable. A valid offline receipt remains usable until its deadline.",
}
}
fn valid_contact_email(email: &str) -> bool {
    if email.len() > 254 || !email.bytes().all(|b| (33..=126).contains(&b)) {
        return false;
    }
    let mut parts = email.split('@');
    let local = parts.next().unwrap_or_default();
    let domain = parts.next().unwrap_or_default();
    !local.is_empty()
        && domain
            .rsplit_once('.')
            .is_some_and(|(left, right)| !left.is_empty() && !right.is_empty())
        && parts.next().is_none()
}
async fn post(client: &reqwest::Client, route: &str, body: &Value) -> Result<Value, &'static str> {
    let mut last = "service_unavailable";
    for attempt in 0..2 {
        let result = client
            .post(format!("{}/v1/{route}", receipt::ISSUER))
            .json(body)
            .send()
            .await;
        if let Ok(mut response) = result {
            let status = response.status();
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(|_| "service_unavailable")? {
                if bytes.len().saturating_add(chunk.len()) > 8192 {
                    return Err("service_unavailable");
                }
                bytes.extend_from_slice(&chunk);
            }
            let value: Value = serde_json::from_slice(&bytes).map_err(|_| "service_unavailable")?;
            if status.is_success() {
                return Ok(value);
            }
            last = match value.get("code").and_then(Value::as_str) {
                Some("invalid_license") => "invalid_license",
                Some("license_expired") => "license_expired",
                Some("license_revoked") => "license_revoked",
                Some("activation_revoked") => "activation_revoked",
                Some("device_limit_reached") => "device_limit_reached",
                Some("rate_limited") => "rate_limited",
                Some("invalid_request") => "invalid_request",
                _ => "service_unavailable",
            };
            if !status.is_server_error() {
                return Err(last);
            }
        }
        if attempt == 0 {
            let mut jitter = [0];
            let _ = getrandom::fill(&mut jitter);
            tokio::time::sleep(Duration::from_millis(250 + u64::from(jitter[0]))).await;
        }
    }
    Err(last)
}
async fn transact(
    r: &mut Runtime,
    operation: &str,
    raw: Option<&str>,
    device_name: &str,
    contact_email: Option<&str>,
) -> Result<(), &'static str> {
    let signer = key(&r.cache)?;
    let device = public(&signer);
    let request_id = uuid::Uuid::new_v4().to_string();
    let mut body = json!({"protocol_version":1,"request_id":request_id,"device_public_key":device});
    let mut payload = if operation == "activate" {
        let raw = raw.ok_or("invalid_request")?;
        body["license_key"] = json!(raw);
        body["device_name"] = json!(device_name);
        json!([1, request_id, device, hash(raw.as_bytes()), device_name])
    } else {
        let c = receipt::verify(
            r.cache.receipt.as_deref().ok_or("invalid_request")?,
            &device,
        )?;
        body["activation_id"] = json!(c.activation_id);
        json!([1, request_id, device, c.activation_id])
    };
    if operation == "activate" {
        if let Some(email) = contact_email {
            body["contact_email"] = json!(email);
            let values = payload.as_array_mut().ok_or("invalid_request")?;
            values.push(json!("contact_email"));
            values.push(json!(email));
        }
    }
    let digest = hash(&serde_json::to_vec(&payload).map_err(|_| "invalid_request")?);
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(8))
        .connect_timeout(Duration::from_secs(3))
        .build()
        .map_err(|_| "service_unavailable")?;
    let ch=post(&client,"challenges",&json!({"protocol_version":1,"request_id":request_id,"device_public_key":device,"operation":operation,"payload_hash":digest})).await?;
    let id = ch
        .get("challenge_id")
        .and_then(Value::as_str)
        .ok_or("service_unavailable")?;
    let nonce = ch
        .get("nonce")
        .and_then(Value::as_str)
        .ok_or("service_unavailable")?;
    if uuid::Uuid::parse_str(id).is_err()
        || nonce.len() != 43
        || URL_SAFE_NO_PAD
            .decode(nonce)
            .map_or(true, |v| v.len() != 32)
    {
        return Err("service_unavailable");
    }
    let proof = serde_json::to_vec(&json!([
        "kelios-license-v1",
        operation,
        id,
        nonce,
        device,
        request_id,
        digest
    ]))
    .map_err(|_| "invalid_request")?;
    body["challenge_id"] = json!(id);
    body["signature"] = json!(URL_SAFE_NO_PAD.encode(signer.sign(&proof).to_bytes()));
    let result = post(&client, operation, &body).await?;
    if operation == "deactivate" {
        if result.get("deactivated").and_then(Value::as_bool) != Some(true) {
            return Err("service_unavailable");
        }
        r.cache.receipt = None;
        r.cache.terminal = None;
        r.cache.contact_email = None;
    } else {
        let token = result
            .get("receipt")
            .and_then(Value::as_str)
            .ok_or("invalid_receipt")?;
        let c = receipt::verify(token, &device)?;
        // A fresh proof-bound receipt can recover a corrected clock after a jump.
        if c.iat.abs_diff(unix()) > 300 {
            return Err("clock_changed");
        }
        r.cache.receipt = Some(token.to_string());
        r.cache.contact_email = result
            .get("contact_email")
            .and_then(Value::as_str)
            .filter(|email| valid_contact_email(email))
            .map(str::to_owned);
        r.cache.terminal = None;
        r.cache.trusted_time = unix().max(c.iat);
        r.anchor = Instant::now();
    }
    if let Err(code) = save(r) {
        r.cache.receipt = None;
        r.connected = false;
        return Err(code);
    }
    r.connected = true;
    Ok(())
}
impl Service {
    /// Local verification only. Background refresh remains separate from the
    /// decision to start work; a valid offline receipt does not need a network.
    pub async fn feature_access(&self, target: String) -> Result<policy::FeatureAccess, &'static str> {
        if let Some(view) = self.authorization.lock().unwrap().as_ref() {
            return Ok(view.access_at(unix(),view.anchor.elapsed().as_secs()));
        }
        let mut locked = self.inner.lock().await;
        if locked.is_none() { *locked = Some(load(target)?); }
        let view = AuthorizationView::from_runtime(locked.as_ref().ok_or("secure_store")?);
        let access = view.access_at(unix(),0);
        *self.authorization.lock().unwrap() = Some(view);
        Ok(access)
    }
    pub async fn feedback_envelope(
        &self,
        target: String,
        request_id: &str,
        category: &str,
        message: &str,
    ) -> Result<Value, &'static str> {
        let mut locked = self.inner.lock().await;
        if locked.is_none() {
            *locked = Some(load(target)?);
        }
        let signer = key(&locked.as_ref().ok_or("secure_store")?.cache)?;
        let device = public(&signer);
        let timestamp = unix();
        let proof = serde_json::to_vec(&json!([
            "kelios-feedback-v1",
            request_id,
            device,
            category,
            message,
            timestamp
        ]))
        .map_err(|_| "invalid_request")?;
        Ok(
            json!({"protocol_version":1,"request_id":request_id,"device_public_key":device,"category":category,"message":message,
          "timestamp":timestamp,"signature":URL_SAFE_NO_PAD.encode(signer.sign(&proof).to_bytes())}),
        )
    }
    pub async fn run(
        &self,
        target: String,
        operation: &str,
        raw: Option<String>,
        device_name: String,
    ) -> Result<Snapshot, &'static str> {
        self.run_with_contact(target, operation, raw, device_name, None)
            .await
    }
    pub async fn run_with_contact(
        &self,
        target: String,
        operation: &str,
        raw: Option<String>,
        device_name: String,
        contact_email: Option<String>,
    ) -> Result<Snapshot, &'static str> {
        let contact_email = contact_email
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
        if contact_email
            .as_deref()
            .is_some_and(|email| !valid_contact_email(email))
        {
            return Err("invalid_email");
        }
        let mut locked = self.inner.lock().await;
        if locked.is_none() {
            *locked = Some(load(target)?);
        }
        let r = locked.as_mut().ok_or("secure_store")?;
        *self.authorization.lock().unwrap() = Some(AuthorizationView::from_runtime(r));
        let raw = raw.map(Zeroizing::new);
        if operation == "activate" {
            let raw = raw.as_ref().ok_or("invalid_request")?;
            if raw.len() != 52
                || !raw.starts_with("KEL-")
                || !raw[4..].bytes().all(|b| b.is_ascii_hexdigit())
                || device_name.is_empty()
                || device_name.encode_utf16().count() > 80
                || device_name.chars().any(char::is_control)
            {
                return Err("invalid_request");
            }
        }
        let mut due = operation != "status";
        if operation == "status" && r.cache.terminal.is_none() {
            if let Some(token) = &r.cache.receipt {
                due = key(&r.cache)
                    .and_then(|k| receipt::verify(token, &public(&k)))
                    .map_or(true, |c| {
                        c.entitlements.is_empty() || unix() >= c.refresh_after || clock_rollback(unix(), r.cache.trusted_time)
                    });
                if r.attempt
                    .is_some_and(|t| t.elapsed() < Duration::from_secs(300))
                {
                    due = false;
                }
            }
        }
        if due {
            r.attempt = Some(Instant::now());
            let normalized = raw.as_ref().map(|v| Zeroizing::new(v.to_uppercase()));
            let op = if operation == "status" || operation == "check" {
                "refresh"
            } else {
                operation
            };
            let outcome = tokio::time::timeout(
                Duration::from_secs(25),
                transact(
                    r,
                    op,
                    normalized.as_ref().map(|v| v.as_str()),
                    &device_name,
                    contact_email.as_deref(),
                ),
            )
            .await
            .unwrap_or(Err("service_unavailable"));
            if let Err(code) = outcome {
                r.connected = false;
                if operation != "activate"
                    && matches!(
                        code,
                        "license_expired" | "license_revoked" | "activation_revoked"
                    )
                {
                    r.cache.terminal = Some(code.into());
                    // Invalidate paid access even if secure-store persistence
                    // fails. An earlier cached online grant must not survive a
                    // server-confirmed revocation in this running process.
                    *self.authorization.lock().unwrap() = Some(AuthorizationView::from_runtime(r));
                    save(r)?;
                }
                if operation != "status" {
                    *self.authorization.lock().unwrap() = Some(AuthorizationView::from_runtime(r));
                    return Err(code);
                }
            }
        }
        // Persist trusted elapsed time periodically, without accepting a backward
        // clock as a new baseline. A restart never creates a fresh offline lease.
        if r.anchor.elapsed() > Duration::from_secs(300)
            && !clock_rollback(unix(), r.cache.trusted_time)
        {
            r.cache.trusted_time = unix().max(
                r.cache
                    .trusted_time
                    .saturating_add(r.anchor.elapsed().as_secs()),
            );
            r.anchor = Instant::now();
            save(r)?;
        }
        *self.authorization.lock().unwrap() = Some(AuthorizationView::from_runtime(r));
        Ok(snapshot(r))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn authorization_view_preserves_offline_access_without_extending_deadlines() {
        let features = policy::FeatureAccess { ai_editing: true, ..Default::default() };
        let view = AuthorizationView { features, deadline: 1300, trusted_time: 1000, anchor: Instant::now() };
        assert_eq!(view.access_at(1100,100),features);
        assert_eq!(view.access_at(1000,299),features);
        assert_eq!(view.access_at(1000,300),policy::FeatureAccess::default());
        assert_eq!(view.access_at(1300,0),policy::FeatureAccess::default());
        assert_eq!(view.access_at(879,0),policy::FeatureAccess::default());
    }
    #[tokio::test]
    async fn network_refresh_cannot_block_a_verified_feature_decision() {
        let service = Service::default();
        let features = policy::FeatureAccess { high_export:true, ..Default::default() };
        *service.authorization.lock().unwrap() = Some(AuthorizationView { features, deadline:unix()+60, trusted_time:unix(), anchor:Instant::now() });
        let _network_operation = service.inner.lock().await;
        let access = tokio::time::timeout(Duration::from_millis(50),service.feature_access("not-read-during-refresh".into())).await.unwrap().unwrap();
        assert_eq!(access,features);
    }
    #[test]
    fn optional_contact_email_is_bounded_and_not_an_ownership_claim() {
        assert!(valid_contact_email("person+kelios@example.com"));
        for email in [
            "",
            "no-at",
            "a@.",
            "a@x",
            "a b@example.com",
            "a\n@example.com",
            "a@b@c.com",
        ] {
            assert!(!valid_contact_email(email));
        }
        assert!(!valid_contact_email(&format!(
            "{}@example.com",
            "a".repeat(255)
        )));
    }
    #[test]
    fn clock_rollback_is_detected_without_extending_grace() {
        assert!(clock_rollback(1000, 1201));
        assert!(!clock_rollback(1000, 1100));
        assert!(!clock_rollback(2000, 1000));
    }
    #[test]
    fn device_identity_is_stable_and_secret_cache_does_not_expose_debug() {
        let c = Cache {
            version: 1,
            seed: URL_SAFE_NO_PAD.encode([21; 32]),
            receipt: None,
            trusted_time: 1,
            terminal: None,
            contact_email: None,
        };
        assert_eq!(public(&key(&c).unwrap()), public(&key(&c).unwrap()));
        let invalid = Cache {
            version: 1,
            seed: "invalid".into(),
            receipt: None,
            trusted_time: 1,
            terminal: None,
            contact_email: None,
        };
        assert!(key(&invalid).is_err());
    }
    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "Requires explicitly seeded synthetic remote fixture; never run against a customer license"]
    async fn live_activation_refresh_restart_binding_and_deactivation() {
        use windows::{core::PCWSTR, Win32::Security::Credentials::*};
        struct Cleanup(Vec<u16>);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = unsafe { CredDeleteW(PCWSTR(self.0.as_ptr()), CRED_TYPE_GENERIC, None) };
            }
        }
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/licensing-qualification/native-fixture.json");
        let bytes = Zeroizing::new(
            std::fs::read(path).expect("Synthetic fixture must be prepared and seeded explicitly"),
        );
        let fixture: Value = serde_json::from_slice(&bytes).unwrap();
        let target = format!("Kelios/Tests/Licensing/Live/{}", uuid::Uuid::new_v4());
        let _cleanup = Cleanup(target.encode_utf16().chain(Some(0)).collect());
        let service = Service::default();
        let active = service
            .run(
                target.clone(),
                "activate",
                Some(fixture["license_key"].as_str().unwrap().into()),
                "Native synthetic qualification".into(),
            )
            .await;
        assert!(
            active.is_ok(),
            "Synthetic activation returned a redacted error"
        );
        assert_eq!(active.unwrap().state, LicenseState::ActiveOnline);
        assert_eq!(
            service
                .run(target.clone(), "check", None, String::new())
                .await
                .unwrap()
                .state,
            LicenseState::ActiveOnline
        );
        let restarted = Service::default();
        assert_eq!(
            restarted
                .run(target.clone(), "status", None, String::new())
                .await
                .unwrap()
                .state,
            LicenseState::ActiveOffline
        );
        {
            let mut state = service.inner.lock().await;
            let r = state.as_mut().unwrap();
            r.cache.trusted_time = unix() + 3600;
            assert_eq!(snapshot(r).state, LicenseState::NeedsOnlineCheck);
        }
        // A new, signed server check recovers a corrected wall clock instead of
        // retaining a checkpoint from an earlier forward jump forever.
        assert_eq!(
            service
                .run(target.clone(), "check", None, String::new())
                .await
                .unwrap()
                .state,
            LicenseState::ActiveOnline
        );
        let other_target = format!("Kelios/Tests/Licensing/Live/{}", uuid::Uuid::new_v4());
        let _other_cleanup = Cleanup(other_target.encode_utf16().chain(Some(0)).collect());
        let source = load(target.clone()).unwrap();
        let mut copied = load(other_target.clone()).unwrap();
        copied.cache.receipt = source.cache.receipt.clone();
        save(&copied).unwrap();
        let other = Service::default();
        assert_eq!(
            other
                .run(other_target, "status", None, String::new())
                .await
                .unwrap()
                .state,
            LicenseState::NeedsOnlineCheck
        );
        assert_eq!(
            service
                .run(target.clone(), "deactivate", None, String::new())
                .await
                .unwrap()
                .state,
            LicenseState::Unactivated
        );
        assert_eq!(
            Service::default()
                .run(target, "status", None, String::new())
                .await
                .unwrap()
                .state,
            LicenseState::Unactivated
        );
    }
}
