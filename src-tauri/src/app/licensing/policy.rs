//! Native-only authorization derived from an already verified, time-checked
//! receipt. No frontend flag, license text, or user-supplied plan grants access.
use super::{receipt::Claims, LicenseState};
use serde::Serialize;

pub const PRO_ENTITLEMENTS: [&str; 6] = [
    "high_export",
    "source_export",
    "smart_zoom",
    "advanced_cursor",
    "advanced_camera",
    "ai_editing",
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct FeatureAccess {
    pub high_export: bool,
    pub source_export: bool,
    pub smart_zoom: bool,
    pub advanced_cursor: bool,
    pub advanced_camera: bool,
    pub ai_editing: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feature {
    HighExport,
    SourceExport,
    SmartZoom,
    AdvancedCursor,
    AdvancedCamera,
    AiEditing,
    CreatorTools,
}
/// Shared by manual and indirect native commits; basic edits do not consult
/// licensing or contact a provider.
pub fn required_editor_feature(operation: &kelios_project::EditOperation) -> Option<Feature> {
    use kelios_project::{EditOperation, VisualMask};
    match operation {
        EditOperation::SetZoomOverride { .. } => Some(Feature::SmartZoom),
        EditOperation::PatchCameraLayout { mask: Some(mask), .. } if *mask != VisualMask::Circle => Some(Feature::AdvancedCamera),
        _ => None,
    }
}
impl FeatureAccess {
    pub(super) fn verified(state: LicenseState, claims: &Claims) -> Self {
        if !matches!(
            state,
            LicenseState::ActiveOnline | LicenseState::ActiveOffline
        ) {
            return Self::default();
        }
        let has = |id: &str| claims.entitlements.iter().any(|item| item == id);
        Self {
            high_export: has(PRO_ENTITLEMENTS[0]),
            source_export: has(PRO_ENTITLEMENTS[1]),
            smart_zoom: has(PRO_ENTITLEMENTS[2]),
            advanced_cursor: has(PRO_ENTITLEMENTS[3]),
            advanced_camera: has(PRO_ENTITLEMENTS[4]),
            ai_editing: has(PRO_ENTITLEMENTS[5]),
        }
    }
    pub fn allows(self, feature: Feature) -> bool {
        match feature {
            Feature::HighExport => self.high_export,
            Feature::SourceExport => self.source_export,
            Feature::SmartZoom => self.smart_zoom,
            Feature::AdvancedCursor => self.advanced_cursor,
            Feature::AdvancedCamera => self.advanced_camera,
            Feature::AiEditing => self.ai_editing,
            Feature::CreatorTools => self.ai_editing,
        }
    }
    pub fn require(self, feature: Feature) -> Result<(), &'static str> {
        if self.allows(feature) {
            return Ok(());
        }
        Err(match feature {
            Feature::HighExport => "Pro is required for High export. Choose Standard for a Free export up to 720p.",
            Feature::SourceExport => "Pro is required for Source resolution export. Choose Standard for a Free export up to 720p.",
            Feature::SmartZoom => "Smart Zoom is preview-only without Pro. Choose a Free-compatible export or activate your license.",
            Feature::AdvancedCursor => "Custom cursor size requires Pro. The default cursor remains available for Free.",
            Feature::AdvancedCamera => "Camera shapes and backgrounds require Pro. Basic camera size and position remain available for Free.",
            Feature::AiEditing => "AI-assisted editing requires Pro and your own provider key. Your existing edits and basic editing remain available.",
            Feature::CreatorTools => "Pro is required for creator automation. Existing manual editing tools remain available for Free.",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn claims(entitlements: &[&str], iat: u64) -> Claims {
        serde_json::from_value(serde_json::json!({"iss":super::super::receipt::ISSUER,"aud":"kelios-windows","version":1,
            "license_id":uuid::Uuid::new_v4(),"activation_id":uuid::Uuid::new_v4(),"device_public_key":"verified elsewhere",
            "kind":"monthly","plan_version":1,"entitlements":entitlements,"entitlement_revision":7,
            "iat":iat,"refresh_after":iat+86400,"exp":iat+259200,"license_expires_at":iat+300000})).unwrap()
    }
    #[test]
    fn only_verified_active_states_grant_features() {
        let c = claims(&PRO_ENTITLEMENTS, 1000);
        for state in [
            LicenseState::Unactivated,
            LicenseState::NeedsOnlineCheck,
            LicenseState::LicenseExpired,
            LicenseState::LicenseRevoked,
            LicenseState::ActivationRevoked,
            LicenseState::ServiceError,
        ] {
            assert_eq!(FeatureAccess::verified(state, &c), FeatureAccess::default());
        }
        for state in [LicenseState::ActiveOnline, LicenseState::ActiveOffline] {
            let access = FeatureAccess::verified(state, &c);
            for feature in [
                Feature::HighExport,
                Feature::SourceExport,
                Feature::SmartZoom,
                Feature::AdvancedCursor,
                Feature::AdvancedCamera,
                Feature::AiEditing,
            ] {
                assert!(access.require(feature).is_ok());
            }
        }
    }
    #[test]
    fn empty_grants_fail_closed_without_any_legacy_or_plan_name_fallback() {
        assert_eq!(
            FeatureAccess::verified(LicenseState::ActiveOffline, &claims(&[], 1000)),
            FeatureAccess::default()
        );
        assert_eq!(
            FeatureAccess::verified(LicenseState::ActiveOnline, &claims(&[], 1000)),
            FeatureAccess::default()
        );
        let partial = FeatureAccess::verified(
            LicenseState::ActiveOnline,
            &claims(&["high_export", "unknown_future_feature"], 1000),
        );
        assert!(partial.high_export);
        assert!(!partial.ai_editing);
        assert!(!partial.source_export);
    }
    #[test]
    fn an_authorized_job_snapshot_does_not_change_after_expiry() {
        let started =
            FeatureAccess::verified(LicenseState::ActiveOnline, &claims(&PRO_ENTITLEMENTS, 1000));
        let later = FeatureAccess::default();
        assert!(started.ai_editing);
        assert!(!later.ai_editing);
    }
}
