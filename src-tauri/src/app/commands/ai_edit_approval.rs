#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum AiEditApprovalMode {
    #[default]
    ReviewFirst,
    AutoApply,
}
#[derive(Default)]
struct AiEditApprovalState {
    mode: AiEditApprovalMode,
    // A failed revocation save must remain retryable even though the in-memory
    // mode is already ReviewFirst. Otherwise a second click falsely succeeds
    // while the persisted preference can still grant AutoApply after restart.
    persisted_mode: Option<AiEditApprovalMode>,
    epoch: u64,
    loaded: bool,
}
fn ai_edit_approval_state() -> &'static Mutex<AiEditApprovalState> {
    static STATE: std::sync::OnceLock<Mutex<AiEditApprovalState>> = std::sync::OnceLock::new();
    STATE.get_or_init(|| Mutex::new(Default::default()))
}
fn load_ai_edit_approval(
    app: &tauri::AppHandle,
    policy: &mut AiEditApprovalState,
) -> Result<(), String> {
    if policy.loaded {
        return Ok(());
    }
    // Failed/invalid persistence must never leave automatic permission active.
    // Report the load error once; subsequent requests remain usable in review.
    policy.mode = AiEditApprovalMode::ReviewFirst;
    policy.loaded = true;
    let path = ai_preferences_path(app)
        .map_err(|_| "approval preference unavailable")?
        .with_file_name("ai-edit-approval.json");
    let mode = match std::fs::metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            AiEditApprovalMode::ReviewFirst
        }
        Ok(meta) if meta.is_file() && meta.len() <= 128 => {
            let bytes = editor_read_bounded(&path, 128)
                .map_err(|_| "approval preference unreadable; review required")?;
            serde_json::from_slice::<AiEditApprovalMode>(&bytes)
                .map_err(|_| "invalid approval preference; review required")?
        }
        _ => return Err("approval preference unreadable; review required".into()),
    };
    policy.mode = mode;
    policy.persisted_mode = Some(mode);
    policy.loaded = true;
    Ok(())
}
fn ai_auto_approval_snapshot(app: &tauri::AppHandle) -> Result<Option<u64>, String> {
    let mut policy = ai_edit_approval_state().lock().unwrap();
    load_ai_edit_approval(app, &mut policy)?;
    Ok((policy.mode == AiEditApprovalMode::AutoApply).then_some(policy.epoch))
}
fn require_ai_auto_approval(
    snapshot: Option<u64>,
    policy: &AiEditApprovalState,
) -> Result<(), String> {
    if policy.loaded
        && policy.mode == AiEditApprovalMode::AutoApply
        && snapshot == Some(policy.epoch)
    {
        Ok(())
    } else {
        Err("Auto apply permission changed. Review these changes before applying.".into())
    }
}
fn ai_edit_approval_needs_save(mode: AiEditApprovalMode, policy: &AiEditApprovalState) -> bool {
    mode != policy.mode || policy.persisted_mode != Some(mode)
}
#[tauri::command]
fn get_ai_edit_approval(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<AiEditApprovalMode> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("trusted editor required");
    }
    let mut policy = ai_edit_approval_state().lock().unwrap();
    match load_ai_edit_approval(&app, &mut policy) {
        Ok(()) => OpResult::ok(policy.mode),
        Err(e) => OpResult::err(e),
    }
}
#[tauri::command]
async fn set_ai_edit_approval(
    mode: AiEditApprovalMode,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<AiEditApprovalMode> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("trusted editor required");
    }
    match tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        let _mutation = state.20.lock().unwrap();
        let mut policy = ai_edit_approval_state().lock().unwrap();
        load_ai_edit_approval(&app, &mut policy)?;
        if !ai_edit_approval_needs_save(mode, &policy) {
            return Ok(mode);
        }
        let epoch = policy
            .epoch
            .checked_add(1)
            .ok_or("approval revision exhausted; restart the app")?;
        // Revoking permission takes effect even if saving the preference fails.
        if mode == AiEditApprovalMode::ReviewFirst {
            policy.mode = mode;
            policy.epoch = epoch;
        }
        let path = ai_preferences_path(&app)
            .map_err(|_| "approval preference unavailable")?
            .with_file_name("ai-edit-approval.json");
        std::fs::create_dir_all(
            path.parent()
                .ok_or("approval preference directory unavailable")?,
        )
        .map_err(|_| "approval preference could not be saved")?;
        editor_atomic_write(
            &path,
            &serde_json::to_vec(&mode).map_err(|_| "approval preference invalid")?,
        )
        .map_err(|_| {
            if mode == AiEditApprovalMode::ReviewFirst {
                "Auto apply is off for this session, but the preference could not be saved."
            } else {
                "approval preference could not be saved"
            }
        })?;
        policy.mode = mode;
        policy.persisted_mode = Some(mode);
        policy.epoch = epoch;
        Ok::<_, String>(mode)
    })
    .await
    {
        Ok(Ok(mode)) => OpResult::ok(mode),
        Ok(Err(e)) => OpResult::err(e),
        Err(_) => OpResult::err("approval preference update failed"),
    }
}
#[cfg(test)]
mod ai_edit_approval_tests {
    use super::*;
    #[test]
    fn default_and_changed_modes_never_authorize_existing_requests() {
        let mut policy = AiEditApprovalState::default();
        assert!(require_ai_auto_approval(Some(0), &policy).is_err());
        policy.loaded = true;
        policy.mode = AiEditApprovalMode::AutoApply;
        assert!(require_ai_auto_approval(None, &policy).is_err());
        assert!(require_ai_auto_approval(Some(0), &policy).is_ok());
        policy.epoch = 1;
        assert!(require_ai_auto_approval(Some(0), &policy).is_err());
        policy.mode = AiEditApprovalMode::ReviewFirst;
        assert!(require_ai_auto_approval(Some(1), &policy).is_err());
    }
    #[test]
    fn persisted_mode_accepts_only_the_two_user_choices() {
        assert!(serde_json::from_str::<AiEditApprovalMode>("\"full_access\"").is_err());
        assert_eq!(
            serde_json::from_str::<AiEditApprovalMode>("\"review_first\"").unwrap(),
            AiEditApprovalMode::ReviewFirst
        );
    }

    #[test]
    fn failed_revocation_save_cannot_turn_a_retry_into_false_success() {
        let mut policy = AiEditApprovalState {
            mode: AiEditApprovalMode::ReviewFirst,
            persisted_mode: Some(AiEditApprovalMode::AutoApply),
            loaded: true,
            epoch: 1,
        };
        assert!(require_ai_auto_approval(Some(1), &policy).is_err());
        assert!(ai_edit_approval_needs_save(AiEditApprovalMode::ReviewFirst, &policy));
        policy.persisted_mode = Some(AiEditApprovalMode::ReviewFirst);
        assert!(!ai_edit_approval_needs_save(AiEditApprovalMode::ReviewFirst, &policy));
        policy.persisted_mode = None;
        assert!(ai_edit_approval_needs_save(AiEditApprovalMode::ReviewFirst, &policy));
    }
}
