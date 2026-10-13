fn license_credential_target(app: &tauri::AppHandle) -> Result<String, &'static str> {
    use sha2::Digest;
    let path = app.path().app_config_dir().map_err(|_| "secure_store")?;
    // Isolated test profiles and development builds never reuse a production
    // installation identity. No development override grants entitlements.
    Ok(format!(
        "Kelios/Licensing/v1/{}/{:x}",
        if cfg!(debug_assertions) {
            "dev"
        } else {
            "release"
        },
        sha2::Sha256::digest(path.to_string_lossy().as_bytes())
    ))
}
#[tauri::command]
async fn get_license_status(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<licensing::Snapshot> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted Windows main window required.");
    }
    let target = match license_credential_target(&app) {
        Ok(t) => t,
        Err(c) => return OpResult::err(licensing::message(c)),
    };
    let service = app.state::<licensing::Service>();
    match service.run(target, "status", None, String::new()).await {
        Ok(s) => OpResult::ok(s),
        Err(c) => OpResult::err(licensing::message(c)),
    }
}
#[tauri::command]
async fn update_license(
    operation: String,
    license_key: Option<String>,
    device_name: Option<String>,
    contact_email: Option<String>,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<licensing::Snapshot> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted Windows main window required.");
    }
    if !matches!(operation.as_str(), "activate" | "check" | "deactivate") {
        return OpResult::err("Unsupported license action.");
    }
    let target = match license_credential_target(&app) {
        Ok(t) => t,
        Err(c) => return OpResult::err(licensing::message(c)),
    };
    let service = app.state::<licensing::Service>();
    match service
        .run_with_contact(
            target,
            &operation,
            license_key,
            device_name.unwrap_or_else(|| "Windows PC".into()),
            if operation == "activate" { contact_email } else { None },
        )
        .await
    {
        Ok(s) => OpResult::ok(s),
        Err(c) => OpResult::err(licensing::message(c)),
    }
}
