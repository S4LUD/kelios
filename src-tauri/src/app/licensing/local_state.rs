use super::*;

pub(super) fn public(key: &SigningKey) -> String {
    URL_SAFE_NO_PAD.encode(key.verifying_key().as_bytes())
}
pub(super) fn key(cache: &Cache) -> Result<SigningKey, &'static str> {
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
pub(super) fn save(runtime: &Runtime) -> Result<(), &'static str> {
    let bytes = Zeroizing::new(serde_json::to_vec(&runtime.cache).map_err(|_| "secure_store")?);
    store::write(&runtime.target, &bytes)
}
pub(super) fn load(target: String) -> Result<Runtime, &'static str> {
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
pub(super) fn clock_rollback(wall: u64, trusted: u64) -> bool {
    wall.saturating_add(120) < trusted
}
pub(super) fn snapshot(r: &Runtime) -> Snapshot {
    snapshot_with_clock(r, unix(), r.anchor.elapsed().as_secs(), receipt::verify)
}
// Production always supplies the pinned verifier above. Explicit clock inputs
// let qualification simulate suspension and rollback without changing the OS.
pub(super) fn snapshot_with_clock(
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
    let now = wall.max(r.cache.trusted_time.saturating_add(elapsed));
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
    if matches!(
        s.state,
        LicenseState::ActiveOnline | LicenseState::ActiveOffline
    ) && c.entitlements.is_empty()
    {
        s.message = "This receipt has no Pro grants. Connect and check your license to load its approved features.".into();
    }
    s
}
