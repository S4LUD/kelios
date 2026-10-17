//! Headless Phase 4 qualification. Synthetic signatures, isolated media and
//! simulated clocks only: no customer credentials, providers or desktop launch.
use super::*;
use policy::{Feature, FeatureAccess, PRO_ENTITLEMENTS};

fn fixture() -> (Runtime, [u8; 32]) {
    fixture_with(&PRO_ENTITLEMENTS)
}
fn fixture_with(entitlements: &[&str]) -> (Runtime, [u8;32]) {
    let signer = SigningKey::from_bytes(&[42; 32]);
    let installation = SigningKey::from_bytes(&[21; 32]);
    let body = json!({"iss":receipt::ISSUER,"aud":"kelios-windows","version":1,
        "license_id":uuid::Uuid::new_v4(),"activation_id":uuid::Uuid::new_v4(),
        "device_public_key":public(&installation),"kind":"monthly","plan_version":1,
        "entitlements":entitlements,"entitlement_revision":7,
        "iat":1000,"refresh_after":2000,"exp":3000,"license_expires_at":4000});
    let header = json!({"alg":"EdDSA","typ":"kelios-license+jwt","kid":"qualification-only"});
    let input = format!("{}.{}",URL_SAFE_NO_PAD.encode(serde_json::to_vec(&header).unwrap()),URL_SAFE_NO_PAD.encode(serde_json::to_vec(&body).unwrap()));
    let token = format!("{input}.{}",URL_SAFE_NO_PAD.encode(signer.sign(input.as_bytes()).to_bytes()));
    (Runtime { cache:Cache { version:1,seed:URL_SAFE_NO_PAD.encode([21;32]),receipt:Some(token),trusted_time:1000,terminal:None,contact_email:None },
        target:"unused-headless-fixture".into(),anchor:Instant::now(),attempt:None,connected:true }, *signer.verifying_key().as_bytes())
}
fn checked(r: &Runtime, signing_key: [u8;32], wall:u64, elapsed:u64) -> Snapshot {
    snapshot_with_clock(r,wall,elapsed,|token,device|receipt::verify_qualification(token,device,signing_key))
}
fn assert_paid(access:FeatureAccess, allowed:bool) {
    for feature in [Feature::HighExport,Feature::SourceExport,Feature::SmartZoom,Feature::AdvancedCursor,Feature::AdvancedCamera,Feature::AiEditing] {
        assert_eq!(access.require(feature).is_ok(),allowed,"{feature:?}");
    }
}
#[test]
fn phase4_signed_online_offline_receipts_and_individual_native_grants() {
    let (mut r,key)=fixture();
    assert_eq!(checked(&r,key,1100,100).state,LicenseState::ActiveOnline);
    assert_paid(checked(&r,key,1100,100).features,true);
    r.connected=false;
    assert_eq!(checked(&r,key,2100,1100).state,LicenseState::ActiveOffline);
    assert_paid(checked(&r,key,2100,1100).features,true);
    // Test-only signer is never trusted by the shipping verifier.
    assert!(receipt::verify(r.cache.receipt.as_ref().unwrap(),&public(&key_from_runtime(&r))).is_err());
    assert_paid(FeatureAccess::default(),false);
}
#[test]
fn phase4_each_signed_entitlement_grants_only_its_own_native_feature() {
    let features=[Feature::HighExport,Feature::SourceExport,Feature::SmartZoom,Feature::AdvancedCursor,Feature::AdvancedCamera,Feature::AiEditing];
    for (index,id) in PRO_ENTITLEMENTS.iter().enumerate() {
        let (mut r,key)=fixture_with(&[id]);
        for connected in [true,false] {
            r.connected=connected;
            let access=checked(&r,key,1100,100).features;
            for (other,feature) in features.iter().enumerate() {
                assert_eq!(access.require(*feature).is_ok(),index==other);
            }
        }
    }
    let (r,key)=fixture_with(&["unknown_future_feature"]);
    assert_paid(checked(&r,key,1100,100).features,false);
}
fn key_from_runtime(r:&Runtime)->SigningKey { super::key(&r.cache).unwrap() }
#[test]
fn phase4_outage_resume_restart_rollback_and_terminal_states_fail_closed() {
    let (mut r,key)=fixture();
    r.connected=false; // refresh failed/offline: preserve the original deadline.
    assert_paid(checked(&r,key,2999,1999).features,true);
    assert_eq!(checked(&r,key,3000,2000).state,LicenseState::NeedsOnlineCheck);
    assert_paid(checked(&r,key,3000,2000).features,false);
    // Resume can advance wall time even when the monotonic clock excludes sleep.
    assert_paid(checked(&r,key,4000,0).features,false);
    assert_eq!(checked(&r,key,4000,0).state,LicenseState::LicenseExpired);
    assert_paid(checked(&r,key,1000,2000).features,false);
    assert_eq!(checked(&r,key,879,0).state,LicenseState::NeedsOnlineCheck);
    // Serialize/reload the real cache format: restarting cannot mint a new lease.
    let bytes=serde_json::to_vec(&r.cache).unwrap();
    r.cache=serde_json::from_slice(&bytes).unwrap();
    r.anchor=Instant::now();
    assert_paid(checked(&r,key,3000,0).features,false);
    for terminal in ["license_expired","license_revoked","activation_revoked"] {
        r.cache.terminal=Some(terminal.into());
        assert_paid(checked(&r,key,1100,0).features,false);
    }
}
#[test]
fn phase4_corruption_copied_receipt_and_bad_signer_never_authorize() {
    let (mut r,key)=fixture();
    assert_paid(checked(&r,[0;32],1100,100).features,false);
    r.cache.seed=URL_SAFE_NO_PAD.encode([99;32]);
    assert_paid(checked(&r,key,1100,100).features,false);
    r.cache.seed=URL_SAFE_NO_PAD.encode([21;32]);
    r.cache.receipt=Some("forged.frontend.pro".into());
    assert_paid(checked(&r,key,1100,100).features,false);
}
#[test]
fn phase4_expiry_and_revocation_preserve_started_work_but_reject_new_work() {
    let (mut r,key)=fixture();
    let recording=checked(&r,key,1100,100).features;
    let export=recording;
    let ai_request=recording;
    for terminal in [None,Some("license_revoked"),Some("activation_revoked")] {
        r.cache.terminal=terminal.map(str::to_owned);
        let later=checked(&r,key,4000,3000).features;
        assert_paid(later,false);
        assert_paid(recording,true);
        assert_paid(export,true);
        assert_paid(ai_request,true);
    }
}
#[test]
fn phase4_free_basic_edits_keep_long_recordings_and_hardware_frame_rate() {
    use kelios_project::{EditOperation as E,ProjectManifest,TrackKind,VisualMask};
    let free=FeatureAccess::default();
    let mut project=ProjectManifest::new("free-long-recording",65.0*60.0,360);
    project.add_recording_track(TrackKind::Screen,"screen.mp4");
    let original_assets=project.assets.clone();
    let operations=[E::Split {clip_id:"clip-screen".into(),timeline_ticks:1_000_000},
        E::SetTrackSpeed {track_id:"track-screen".into(),speed_milli:2000}];
    for operation in &operations {
        assert_eq!(policy::required_editor_feature(operation),None);
    }
    project.apply_edits(&operations).unwrap();
    project.validate().unwrap();
    assert_eq!(project.assets,original_assets);
    assert_eq!(project.frame_rate.numerator,360);
    for mask in [None,Some(VisualMask::Circle),Some(VisualMask::None)] {
        let operation=E::PatchCameraLayout {clip_id:"camera".into(),mask,composition:None};
        let required=policy::required_editor_feature(&operation);
        if mask==Some(VisualMask::None) { assert!(free.require(required.unwrap()).is_err()); }
        else { assert_eq!(required,None); }
    }
    assert_eq!(policy::required_editor_feature(&E::RemoveZoomOverride {id:"zoom".into()}),None);
    let zoom=E::SetZoomOverride {zoom:kelios_project::ZoomOverride {id:"zoom".into(),start_ticks:0,end_ticks:1000000,enter_ticks:100000,exit_ticks:100000,scale_milli:1500,focus_x:5000,focus_y:5000}};
    assert_eq!(policy::required_editor_feature(&zoom),Some(Feature::SmartZoom));
    assert!(free.require(policy::required_editor_feature(&zoom).unwrap()).is_err());
}
#[test]
fn phase4_native_entrypoints_retain_guards_before_side_effects() {
    // Wiring regressions complement executable policy tests. They are not
    // installed Tauri-window interaction tests (those belong to Phase 5).
    let recording=include_str!("../commands/recording.rs");
    assert!(recording.find("Feature::AdvancedCursor").unwrap()<recording.find("stop_capture_previews_now()").unwrap());
    assert!(recording.contains("toggles: ToggleSource::None"));
    assert!(!recording.contains("ToggleSource::Hotkeys"));
    assert!(recording.contains("Some(access)"));
    assert!(recording.contains("recommended_fps_for_target"));
    let ai=include_str!("../commands/ai_editor.rs");
    let begin=ai.split("async fn begin_ai_editor_request(").nth(1).unwrap().split("#[tauri::command]").next().unwrap();
    assert!(begin.contains("Feature::AiEditing"));
    assert!(include_str!("../commands/editor_proposals.rs").contains("Feature::AiEditing"));
    assert!(include_str!("../commands/editor_ai_analysis.rs").contains("Feature::AiEditing"));
    assert!(include_str!("../commands/editor_mutation.rs").contains("required_editor_feature(operation)"));
    assert!(include_str!("../commands/settings.rs").contains("Feature::AdvancedCursor"));
    assert!(include_str!("../media/camera.rs").contains("Feature::AdvancedCamera"));
    assert!(include_str!("../windows/bubble_window.rs").contains("Feature::AdvancedCamera"));
    assert!(include_str!("../windows/controls.rs").contains("Feature::SmartZoom"));
    let export=include_str!("../commands/editor_export.rs");
    let worker=export.split(".spawn(move || {").nth(1).unwrap().split("#[cfg(test)]").next().unwrap();
    assert!(!worker.contains("native_feature_access"));
    assert!(!worker.contains("license_revoked"));
    // Free branding is appended after the editable composition graph; the
    // reserved job's native quality snapshot controls it, never a UI flag.
    let encoder=include_str!("../../../../crates/kelios-encode/src/editor_export.rs");
    assert!(encoder.contains("if request.quality == EditorExportQuality::FreeStandard"));
    assert!(encoder.contains("kelios_project::EXPORT_WATERMARK_SVG.as_bytes()"));
}
#[test]
fn phase4_terminal_errors_invalidate_cached_access_before_store_failure() {
    let source=include_str!("mod.rs");
    let terminal=source.split("r.cache.terminal = Some(code.into());").nth(1).unwrap();
    assert!(terminal.find("self.authorization.lock()").unwrap()<terminal.find("save(r)?").unwrap());
    let (mut r,key)=fixture();
    let started=checked(&r,key,1100,100).features;
    r.cache.terminal=Some("license_revoked".into());
    let revoked=checked(&r,key,1100,100).features;
    let view=AuthorizationView {features:revoked,deadline:3000,trusted_time:1000,anchor:Instant::now()};
    assert_paid(view.access_at(1100,100),false);
    assert_paid(started,true);
}
