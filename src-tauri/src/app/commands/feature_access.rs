// Local capabilities: no network, account or activation required.
async fn native_feature_access(_app: &tauri::AppHandle) -> feature_policy::FeatureAccess {
    Default::default()
}
static RECORDING_FEATURE_AUTHORITY: Mutex<Option<feature_policy::FeatureAccess>> = Mutex::new(None);
async fn recording_feature_access(_app: &tauri::AppHandle) -> feature_policy::FeatureAccess {
    Default::default()
}
