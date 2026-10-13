use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;
pub const ISSUER: &str = "https://wrsnaeuzbjbqbajpesrk.supabase.co/functions/v1/kelios-license";
const PUBLIC_KEY: &str = "uZoGB7aUHAlMhZo47EyXrxdhJwahdua_mcpOns06D0A";
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    alg: String,
    kid: String,
    typ: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Claims {
    pub iss: String,
    pub aud: String,
    pub version: u32,
    pub license_id: String,
    pub activation_id: String,
    pub device_public_key: String,
    pub kind: String,
    pub plan_version: u32,
    pub entitlements: Vec<String>,
    pub entitlement_revision: u64,
    pub iat: u64,
    pub refresh_after: u64,
    pub exp: u64,
    pub license_expires_at: Option<u64>,
}
fn decode(s: &str) -> Result<Vec<u8>, &'static str> {
    let bytes = URL_SAFE_NO_PAD.decode(s).map_err(|_| "invalid_receipt")?;
    if URL_SAFE_NO_PAD.encode(&bytes) != s {
        return Err("invalid_receipt");
    }
    Ok(bytes)
}
pub fn verify(token: &str, device: &str) -> Result<Claims, &'static str> {
    let key: [u8; 32] = decode(PUBLIC_KEY)?
        .try_into()
        .map_err(|_| "invalid_receipt")?;
    verify_with(token, device, &[("kelios-licensing-v1", key)])
}
fn verify_with(
    token: &str,
    device: &str,
    trusted: &[(&str, [u8; 32])],
) -> Result<Claims, &'static str> {
    if token.len() > 4096 {
        return Err("invalid_receipt");
    }
    let parts: Vec<_> = token.split('.').collect();
    if parts.len() != 3 || parts[0].len() > 256 {
        return Err("invalid_receipt");
    }
    let header: Header =
        serde_json::from_slice(&decode(parts[0])?).map_err(|_| "invalid_receipt")?;
    if header.alg != "EdDSA" || header.typ != "kelios-license+jwt" {
        return Err("invalid_receipt");
    }
    let raw = trusted
        .iter()
        .find(|(id, _)| *id == header.kid)
        .ok_or("unsupported_signer")?
        .1;
    let key = VerifyingKey::from_bytes(&raw).map_err(|_| "invalid_receipt")?;
    let sig = Signature::from_slice(&decode(parts[2])?).map_err(|_| "invalid_receipt")?;
    key.verify_strict(format!("{}.{}", parts[0], parts[1]).as_bytes(), &sig)
        .map_err(|_| "invalid_receipt")?;
    let c: Claims = serde_json::from_slice(&decode(parts[1])?).map_err(|_| "invalid_receipt")?;
    if c.iss != ISSUER
        || c.aud != "kelios-windows"
        || c.version != 1
        || c.plan_version != 1
        || c.device_public_key != device
        || uuid::Uuid::parse_str(&c.license_id).is_err()
        || uuid::Uuid::parse_str(&c.activation_id).is_err()
        || c.entitlement_revision == 0
        || !matches!(c.kind.as_str(), "daily" | "monthly" | "yearly" | "lifetime")
        || c.iat > c.refresh_after
        || c.refresh_after > c.exp
        || c.exp - c.iat > 259200
        || c.refresh_after - c.iat > 86400
        || c.entitlements.len() > 32
        || c.entitlements.iter().any(|v| {
            v.is_empty()
                || v.len() > 64
                || !v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
        || (c.kind == "lifetime") != c.license_expires_at.is_none()
        || c.license_expires_at
            .is_some_and(|expiry| c.exp > expiry || expiry < c.iat)
    {
        return Err("invalid_receipt");
    }
    Ok(c)
}
#[cfg(test)]
pub(super) fn verify_qualification(
    token: &str,
    device: &str,
    key: [u8; 32],
) -> Result<Claims, &'static str> {
    verify_with(token, device, &[("qualification-only", key)])
}
#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    fn fixture(
        change: impl FnOnce(&mut serde_json::Value),
        kid: &str,
    ) -> (String, String, [u8; 32]) {
        let signer = SigningKey::from_bytes(&[42; 32]);
        let device = URL_SAFE_NO_PAD.encode(signer.verifying_key().as_bytes());
        let mut body = serde_json::json!({"iss":ISSUER,"aud":"kelios-windows","version":1,"license_id":uuid::Uuid::new_v4().to_string(),
          "activation_id":uuid::Uuid::new_v4().to_string(),"device_public_key":device,"kind":"monthly","plan_version":1,
          "entitlements":[],"entitlement_revision":1,"iat":1000,"refresh_after":2000,"exp":3000,"license_expires_at":4000});
        change(&mut body);
        let h = URL_SAFE_NO_PAD.encode(
            serde_json::to_vec(
                &serde_json::json!({"alg":"EdDSA","kid":kid,"typ":"kelios-license+jwt"}),
            )
            .unwrap(),
        );
        let p = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&body).unwrap());
        let input = format!("{h}.{p}");
        (
            format!(
                "{input}.{}",
                URL_SAFE_NO_PAD.encode(signer.sign(input.as_bytes()).to_bytes())
            ),
            device,
            *signer.verifying_key().as_bytes(),
        )
    }
    #[test]
    fn signed_receipt_is_bound_and_algorithm_key_are_pinned() {
        let (token, device, key) = fixture(|_| {}, "test");
        assert!(verify_with(&token, &device, &[("test", key)]).is_ok());
        assert!(verify_with(&token, "another device", &[("test", key)]).is_err());
        assert!(verify_with(&token, &device, &[("other", key)]).is_err());
        let mut corrupt = token.into_bytes();
        corrupt[40] ^= 1;
        assert!(verify_with(
            std::str::from_utf8(&corrupt).unwrap(),
            &device,
            &[("test", key)]
        )
        .is_err());
    }
    #[test]
    fn malformed_signed_claims_are_rejected() {
        for (field, value) in [
            ("iss", serde_json::json!("wrong")),
            ("aud", serde_json::json!("wrong")),
            ("exp", serde_json::json!(999)),
            ("exp", serde_json::json!(300000)),
            ("kind", serde_json::json!("unknown")),
            ("plan_version", serde_json::json!(2)),
            ("license_expires_at", serde_json::Value::Null),
            ("entitlements", serde_json::json!(["bad capability"])),
            ("unknown", serde_json::json!(true)),
        ] {
            let (token, device, key) = fixture(|body| body[field] = value, "test");
            assert!(
                verify_with(&token, &device, &[("test", key)]).is_err(),
                "{field}"
            );
        }
    }
    #[test]
    fn rotation_support_requires_explicit_trusted_key() {
        let (token, device, key) = fixture(
            |b| {
                b["kind"] = serde_json::json!("lifetime");
                b["license_expires_at"] = serde_json::Value::Null;
            },
            "next",
        );
        assert!(verify_with(&token, &device, &[("old", [0; 32]), ("next", key)]).is_ok());
        assert!(verify_with(&token, &device, &[("old", [0; 32])]).is_err());
    }

    #[test]
    fn signed_day_based_term_is_supported_without_a_lifetime_grant() {
        let (token, device, key) = fixture(|b| b["kind"] = serde_json::json!("daily"), "test");
        let claims = verify_with(&token, &device, &[("test", key)]).unwrap();
        assert_eq!(claims.kind, "daily");
        assert!(claims.license_expires_at.is_some());
    }
}
