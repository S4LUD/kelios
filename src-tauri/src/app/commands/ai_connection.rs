fn ai_preferences_path(app: &tauri::AppHandle) -> Result<PathBuf, ai_connection::AiError> {
    app.path()
        .app_config_dir()
        .map(|p| p.join("ai-connection.json"))
        .map_err(|_| ai_connection::AiError::Preferences)
}
fn load_ai_connection(
    runtime: &mut ai_connection::AiRuntime,
    app: &tauri::AppHandle,
) -> Result<(), ai_connection::AiError> {
    if runtime.loaded {
        return Ok(());
    }
    let registry_path = ai_preferences_path(app)?.with_file_name("ai-profiles.json");
    if registry_path.exists() {
        if std::fs::metadata(&registry_path).map_err(|_|ai_connection::AiError::Preferences)?.len()>65536 { return Err(ai_connection::AiError::Preferences); }
        let file=std::fs::File::open(registry_path).map_err(|_|ai_connection::AiError::Preferences)?;
        let mut bytes=Vec::new();
        std::io::Read::read_to_end(&mut std::io::Read::take(file,65537),&mut bytes).map_err(|_|ai_connection::AiError::Preferences)?;
        if bytes.len()>65536 {return Err(ai_connection::AiError::Preferences);}
        let registry: ai_connection::profiles::Registry = serde_json::from_slice(&bytes).map_err(|_|ai_connection::AiError::Preferences)?;
        registry.validate()?;
        runtime.profiles = registry.profiles;
        runtime.active_profile = registry.active;
        if let Some(profile) = runtime.profiles.iter().find(|p|Some(&p.id)==runtime.active_profile.as_ref()) {
            runtime.model = profile.model.clone(); runtime.config = profile.config.clone();
        }
        runtime.routing_policy = ai_connection::RoutingPolicy::Standard;
        runtime.has_key = runtime.active_profile.is_some() && ai_connection::credentials::read(&runtime.credential_target())?.is_some();
        runtime.loaded = true;
        return Ok(());
    }
    let path = ai_preferences_path(app)?;
    match std::fs::metadata(&path) {
        Ok(metadata) if metadata.len() > 1024 => return Err(ai_connection::AiError::Preferences),
        _ => {}
    }
    match std::fs::read(&path) {
        Ok(bytes) if bytes.len() <= 1024 => {
            let prefs: ai_connection::ConnectionPreferences =
                serde_json::from_slice(&bytes).map_err(|_| ai_connection::AiError::Preferences)?;
            if !prefs.model.is_empty() {
                ai_connection::provider::validate_model(&prefs.model)?;
            }
            runtime.model = prefs.model;
            runtime.routing_policy = prefs.routing_policy;
            if !runtime.model.is_empty() {
                runtime.active_profile = Some("legacy".into());
                runtime.profiles.push(ai_connection::profiles::Profile {id:"legacy".into(),name:"Existing model".into(),model:runtime.model.clone(),config:Default::default()});
            }
        }
        Ok(_) => return Err(ai_connection::AiError::Preferences),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err(ai_connection::AiError::Preferences),
    }
    runtime.has_key =
        ai_connection::credentials::read(ai_connection::credentials::TARGET)?.is_some();
    runtime.loaded = true;
    Ok(())
}
fn ai_connection_caller(window: &tauri::WebviewWindow) -> bool {
    editor_proposal_caller_allowed(window)
}

#[tauri::command]
async fn update_ai_profile_selection(profile_id: String, remove: bool, app: tauri::AppHandle, window: tauri::WebviewWindow) -> OpResult<ai_connection::ConnectionStatus> {
    if !ai_connection_caller(&window) {return OpResult::err("trusted Windows main window required");}
    match tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        let _mutation = state.20.lock().unwrap();
        let mut runtime = state.24.lock().unwrap();
        load_ai_connection(&mut runtime,&app)?;
        let profile=runtime.profiles.iter().find(|p|p.id==profile_id).cloned().ok_or(ai_connection::AiError::Configuration)?;
        if !remove && runtime.active_profile.as_ref()==Some(&profile_id) {return Ok(runtime.status());}
        let mut profiles=runtime.profiles.clone();
        let active=if remove {
            ai_connection::credentials::remove(&profile.credential_target())?;
            profiles.retain(|p|p.id!=profile_id);
            if runtime.active_profile.as_ref()==Some(&profile_id) {profiles.first().map(|p|p.id.clone())}else{runtime.active_profile.clone()}
        }else{Some(profile_id)};
        runtime.invalidate();
        invalidate_editor_proposals(&state);
        *state.23.lock().unwrap()=None;
        let registry=ai_connection::profiles::Registry {active,profiles};
        let path=ai_preferences_path(&app)?.with_file_name("ai-profiles.json");
        std::fs::create_dir_all(path.parent().ok_or(ai_connection::AiError::Preferences)?).map_err(|_|ai_connection::AiError::Preferences)?;
        editor_atomic_write(&path,&serde_json::to_vec(&registry).map_err(|_|ai_connection::AiError::Preferences)?).map_err(|_|ai_connection::AiError::Preferences)?;
        runtime.profiles=registry.profiles; runtime.active_profile=registry.active;
        let selected=runtime.profiles.iter().find(|p|Some(&p.id)==runtime.active_profile.as_ref()).cloned();
        runtime.model=selected.as_ref().map(|p|p.model.clone()).unwrap_or_default();
        runtime.config=selected.as_ref().map(|p|p.config.clone()).unwrap_or_default();
        runtime.routing_policy=ai_connection::RoutingPolicy::Standard;
        runtime.has_key=selected.is_some()&&ai_connection::credentials::read(&runtime.credential_target())?.is_some();
        Ok::<_,ai_connection::AiError>(runtime.status())
    }).await {
        Ok(Ok(status))=>OpResult::ok(status),Ok(Err(e))=>OpResult::err(e.message()),Err(_)=>OpResult::err("Could not update model profiles."),
    }
}

#[tauri::command]
async fn clear_ai_connection_diagnostics(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<()> {
    if !ai_connection_caller(&window) {
        return OpResult::err("trusted Windows main window required");
    }
    match tauri::async_runtime::spawn_blocking(move || {
        let root = app.path().app_data_dir().map_err(|_| ())?;
        ai_connection::diagnostics::clear(&root.join("ai-diagnostics")).map_err(|_| ())
    })
    .await
    {
        Ok(Ok(())) => OpResult::ok(()),
        _ => OpResult::err("Could not clear connection diagnostics."),
    }
}

#[tauri::command]
async fn get_ai_connection(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<ai_connection::ConnectionStatus> {
    if !ai_connection_caller(&window) {
        return OpResult::err("trusted Windows main window required");
    }
    match tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        let mut runtime = state.24.lock().unwrap();
        load_ai_connection(&mut runtime, &app)?;
        Ok::<_, ai_connection::AiError>(runtime.status())
    })
    .await
    {
        Ok(Ok(status)) => OpResult::ok(status),
        Ok(Err(e)) => OpResult::err(e.message()),
        Err(_) => OpResult::err("Could not read AI connection settings."),
    }
}

#[tauri::command]
async fn save_ai_connection(
    model: String,
    api_key: Option<String>,
    routing_policy: Option<ai_connection::RoutingPolicy>,
    accept_standard_routing: Option<bool>,
    profile_id: Option<String>,
    name: Option<String>,
    config: Option<ai_connection::profiles::ApiConfig>,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<ai_connection::ConnectionStatus> {
    let api_key = api_key.map(zeroize::Zeroizing::new);
    if !ai_connection_caller(&window) {
        return OpResult::err("trusted Windows main window required");
    }
    if routing_policy.is_some_and(|p|p!=ai_connection::RoutingPolicy::Standard) {
        return OpResult::err("New model profiles use standard provider/account policies. Save using the updated model settings.");
    }
    let policy = ai_connection::RoutingPolicy::Standard;
    if policy == ai_connection::RoutingPolicy::Standard && accept_standard_routing != Some(true) {
        return OpResult::err(
            "Explicitly acknowledge provider processing/retention before saving standard routing.",
        );
    }
    if let Err(error) = ai_connection::provider::validate_model(&model) {
        return OpResult::err(error.message());
    }
    let mut profile = ai_connection::profiles::Profile {id:profile_id.unwrap_or_else(||uuid::Uuid::new_v4().to_string()),name:name.unwrap_or_else(||model.clone()),model:model.clone(),config:config.unwrap_or_default()};
    if let Err(error) = profile.validate() {return OpResult::err(error.message());}
    match tauri::async_runtime::spawn_blocking(move || {
        let key = api_key
            .map(|mut v| ai_connection::credentials::ApiKey::new(std::mem::take(&mut *v)))
            .transpose()?;
        let state: State<AppState> = app.state();
        let _mutation = state.20.lock().unwrap();
        let mut runtime = state.24.lock().unwrap();
        load_ai_connection(&mut runtime,&app)?;
        let existing = runtime.profiles.iter().find(|p|p.id==profile.id);
        if existing.is_some_and(|p|p.config.endpoint!=profile.config.endpoint || p.config.protocol!=profile.config.protocol) {
            if key.is_none() {return Err(ai_connection::AiError::Configuration);}
            // Never replace a key bound to another endpoint, even if the later
            // metadata write fails. A new destination gets its own profile.
            profile.id=uuid::Uuid::new_v4().to_string();
        }
        if !runtime.profiles.iter().any(|p|p.id==profile.id) && runtime.profiles.len()>=32 {return Err(ai_connection::AiError::Preferences);}
        // Cosmetic profile renames do not change request ownership or make
        // unrelated editor controls stale. Secrets never fall back to JSON.
        if key.is_some() || runtime.active_profile.as_ref()!=Some(&profile.id)
            || runtime.model!=profile.model || runtime.config!=profile.config || runtime.routing_policy!=policy {
            runtime.invalidate();
            invalidate_editor_proposals(&state);
            *state.23.lock().unwrap() = None;
        }
        if let Some(key) = key {
            ai_connection::credentials::write(&profile.credential_target(), &key)?;
        }
        runtime.has_key =
            ai_connection::credentials::read(&profile.credential_target())?.is_some();
        let mut profiles = runtime.profiles.clone();
        if let Some(existing)=profiles.iter_mut().find(|p|p.id==profile.id) {*existing=profile.clone();}else{profiles.push(profile.clone());}
        let prefs = ai_connection::profiles::Registry {active:Some(profile.id.clone()),profiles};
        let path = ai_preferences_path(&app)?.with_file_name("ai-profiles.json");
        std::fs::create_dir_all(path.parent().ok_or(ai_connection::AiError::Preferences)?)
            .map_err(|_| ai_connection::AiError::Preferences)?;
        editor_atomic_write(
            &path,
            &serde_json::to_vec(&prefs).map_err(|_| ai_connection::AiError::Preferences)?,
        )
        .map_err(|_| ai_connection::AiError::Preferences)?;
        runtime.model = model;
        runtime.config = profile.config;
        runtime.active_profile = prefs.active;
        runtime.profiles = prefs.profiles;
        runtime.routing_policy = policy;
        runtime.loaded = true;
        Ok::<_, ai_connection::AiError>(runtime.status())
    })
    .await
    {
        Ok(Ok(status)) => OpResult::ok(status),
        Ok(Err(e)) => OpResult::err(e.message()),
        Err(_) => OpResult::err("Could not save AI connection settings."),
    }
}

#[tauri::command]
async fn remove_ai_key(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<ai_connection::ConnectionStatus> {
    if !ai_connection_caller(&window) {
        return OpResult::err("trusted Windows main window required");
    }
    match tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        let _mutation = state.20.lock().unwrap();
        let mut runtime = state.24.lock().unwrap();
        runtime.invalidate();
        invalidate_editor_proposals(&state);
        *state.23.lock().unwrap() = None;
        load_ai_connection(&mut runtime,&app)?;
        ai_connection::credentials::remove(&runtime.credential_target())?;
        runtime.has_key = false;
        Ok::<_, ai_connection::AiError>(runtime.status())
    })
    .await
    {
        Ok(Ok(status)) => OpResult::ok(status),
        Ok(Err(e)) => OpResult::err(e.message()),
        Err(_) => OpResult::err("Could not remove the API key."),
    }
}

#[tauri::command]
async fn begin_ai_connection_test(
    consent_to_billable_probe: bool,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<String> {
    if !ai_connection_caller(&window) {
        return OpResult::err("trusted Windows main window required");
    }
    if !consent_to_billable_probe {
        return OpResult::err("Approve the potentially billable synthetic probe first.");
    }
    match tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        let mut runtime = state.24.lock().unwrap();
        load_ai_connection(&mut runtime, &app)?;
        if runtime
            .running
            .as_ref()
            .is_some_and(|r| r.created.elapsed().as_secs() >= 120)
        {
            runtime.invalidate();
        }
        if runtime.running.is_some() {
            return Err(ai_connection::AiError::Busy);
        }
        if !runtime.has_key || runtime.model.is_empty() {
            return Err(ai_connection::AiError::Configuration);
        }
        let id = uuid::Uuid::new_v4().to_string();
        runtime.qualified = None;
        runtime.last_error = None;
        runtime.running = Some(ai_connection::RunningTest {
            id: id.clone(),
            cancel: Arc::new(AtomicBool::new(false)),
            started: false,
            created: std::time::Instant::now(),
        });
        Ok::<_, ai_connection::AiError>(id)
    })
    .await
    {
        Ok(Ok(id)) => OpResult::ok(id),
        Ok(Err(e)) => OpResult::err(e.message()),
        Err(_) => OpResult::err("Could not begin connection test."),
    }
}

#[tauri::command]
async fn test_ai_connection(
    request_id: String,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<ai_connection::ConnectionStatus> {
    if !ai_connection_caller(&window) {
        return OpResult::err("trusted Windows main window required");
    }
    let worker = app.clone();
    let started_id = request_id.clone();
    let snapshot = tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = worker.state();
        let mut runtime = state.24.lock().unwrap();
        let request = runtime
            .running
            .as_mut()
            .filter(|r| r.id == started_id)
            .ok_or(ai_connection::AiError::Canceled)?;
        if request.cancel.load(Ordering::Acquire) || request.created.elapsed().as_secs() >= 120 {
            return Err(ai_connection::AiError::Canceled);
        }
        if request.started {
            return Err(ai_connection::AiError::Busy);
        }
        request.started = true;
        let cancel = request.cancel.clone();
        let key = ai_connection::credentials::read(&runtime.credential_target())?
            .ok_or(ai_connection::AiError::Configuration)?;
        Ok::<_, ai_connection::AiError>((
            key,
            runtime.model.clone(),
            runtime.generation,
            cancel,
            runtime.routing_policy,
            runtime.config.clone(),
        ))
    })
    .await;
    let (key, model, generation, cancel, policy, config) = match snapshot {
        Ok(Ok(v)) => v,
        error => {
            let error = match error {
                Ok(Err(e)) => e,
                _ => ai_connection::AiError::SecureStore,
            };
            let state: State<AppState> = app.state();
            let mut runtime = state.24.lock().unwrap();
            if error != ai_connection::AiError::Busy
                && runtime.running.as_ref().is_some_and(|r| r.id == request_id)
            {
                runtime.invalidate();
                runtime.last_error = Some(error);
            }
            return OpResult::err(error.message());
        }
    };
    let result = match tokio::time::timeout(
        std::time::Duration::from_secs(120),
        ai_connection::provider::verify(key, model, cancel.clone(), policy, config),
    )
    .await
    {
        Ok(result) => result,
        Err(_) => {
            cancel.store(true, Ordering::Release);
            Err(ai_connection::AiError::Timeout)
        }
    };
    // Fixed error categories only. Diagnostic failure never forwards a body
    // or changes a verified response into an ambiguous billable retry.
    if let Ok(root) = app.path().app_data_dir() {
        let diagnostic_error = result.as_ref().err().copied();
        let directory = root.join("ai-diagnostics");
        let _ = tauri::async_runtime::spawn_blocking(move || {
            ai_connection::diagnostics::record(&directory, diagnostic_error)
        })
        .await;
    }
    let state: State<AppState> = app.state();
    let mut runtime = state.24.lock().unwrap();
    if runtime.generation != generation
        || runtime.running.as_ref().is_none_or(|r| r.id != request_id)
    {
        return OpResult::err(ai_connection::AiError::Canceled.message());
    }
    runtime.running = None;
    match result {
        Ok(qualification) if !cancel.load(Ordering::Acquire) => {
            runtime.qualified = Some((qualification, std::time::Instant::now()));
            runtime.last_error = None;
        }
        Ok(_) => runtime.last_error = Some(ai_connection::AiError::Canceled),
        Err(e) => runtime.last_error = Some(e),
    }
    OpResult::ok(runtime.status())
}

#[tauri::command]
fn cancel_ai_connection_test(
    request_id: String,
    state: State<AppState>,
    window: tauri::WebviewWindow,
) -> OpResult<()> {
    if !ai_connection_caller(&window) {
        return OpResult::err("trusted Windows main window required");
    }
    let mut runtime = state.24.lock().unwrap();
    if runtime.running.as_ref().is_some_and(|r| r.id == request_id) {
        runtime.invalidate();
        runtime.last_error = Some(ai_connection::AiError::Canceled);
    }
    OpResult::ok(())
}
