fn avatar_caller(window: &tauri::WebviewWindow) -> bool {
    matches!(window.label(), "main" | "camera-controls-menu")
}
#[tauri::command]
async fn recenter_camera_avatar(app:tauri::AppHandle,window:tauri::WebviewWindow)->OpResult<bool>{
    if !avatar_caller(&window){return OpResult::err("Trusted recorder required.");}
    if let Err(e)=native_feature_access(&app).await.require(feature_policy::Feature::AdvancedCamera){return OpResult::err(e);}
    match tauri::async_runtime::spawn_blocking(move||{
        let state:State<AppState>=app.state();let config=state.6.read().unwrap().avatar.clone();
        let Some(model)=config.as_ref().and_then(|c|c.vrm.clone())else{return OpResult::err("Turn on a 3D avatar first.");};
        match model.recenter(){Ok(())=>OpResult::ok(true),Err(e)=>OpResult::err(e.to_string())}
    }).await{Ok(result)=>result,Err(_)=>OpResult::err("Cannot recenter avatar.")}
}
#[tauri::command]
async fn set_camera_avatar_framing(zoom:u16,vertical:i16,app:tauri::AppHandle,window:tauri::WebviewWindow)->OpResult<(u16,i16)>{
    if !avatar_caller(&window){return OpResult::err("Trusted recorder required.");}
    if !(100..=300).contains(&zoom)||!(-100..=100).contains(&vertical){return OpResult::err("Avatar zoom must be 1–3× and vertical position between -100 and 100.");}
    if let Err(e)=native_feature_access(&app).await.require(feature_policy::Feature::AdvancedCamera){return OpResult::err(e);}
    match tauri::async_runtime::spawn_blocking(move||{
        let state:State<AppState>=app.state();let mut preferences=state.15.lock().unwrap();let mut next=preferences.clone();
        next.camera_avatar_zoom_percent=zoom;next.camera_avatar_vertical_percent=vertical;
        if let Err(error)=write_preferences(&app,&next){return OpResult::err(error);}
        *preferences=next;
        let effects=state.6.read().unwrap();
        if let Some(avatar)=&effects.avatar {avatar.vertical_percent.store(i32::from(vertical),Ordering::Release);avatar.zoom_percent.store(zoom,Ordering::Release);}
        OpResult::ok((zoom,vertical))
    }).await{Ok(result)=>result,Err(_)=>OpResult::err("Cannot update avatar framing.")}
}
fn avatar_art_root(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    Ok(avatar_runtime::root(app)?.parent().unwrap().join("art"))
}
fn avatar_config(
    app: &tauri::AppHandle,
) -> Result<std::sync::Arc<kelios_cam::avatar::AvatarConfig>, String> {
    let root = avatar_runtime::root(app)?;
    avatar_runtime::verify(&root, None)?;
    let art = avatar_art_root(app)?;
    let vrm = if art.join("avatar.vrm").is_file() {
        Some(std::sync::Arc::new(kelios_cam::avatar::vrm::VrmAvatar::load(&art.join("avatar.vrm")).map_err(|e|format!("Cannot load 3D avatar: {e}"))?))
    } else {None};
    let sprites = if art.exists() && vrm.is_none() {
        Some(
            kelios_cam::avatar::load_sprites(&art)
                .map_err(|e| format!("Cannot load avatar images: {e}"))?,
        )
    } else {
        None
    };
    let mut config=kelios_cam::avatar::AvatarConfig::new(root,sprites);
    config.vrm=vrm;
    let state=app.state::<AppState>();let preferences=state.15.lock().unwrap();
    config.vertical_percent.store(i32::from(preferences.camera_avatar_vertical_percent),Ordering::Release);
    config.zoom_percent.store(preferences.camera_avatar_zoom_percent,Ordering::Release);
    Ok(std::sync::Arc::new(config))
}
// Publish the safe idle immediately, then verify executable files off the UI thread.
fn restore_camera_avatar(app: &tauri::AppHandle, preferences: &AppPreferences) {
    if !preferences.camera_avatar_enabled {
        return;
    }
    let state: State<AppState> = app.state();
    let mut effects = state.6.write().unwrap();
    if effects.avatar.is_some() {
        return;
    }
    let waiting = std::sync::Arc::new(kelios_cam::avatar::AvatarConfig::waiting());
    effects.avatar = Some(waiting.clone());
    drop(effects);
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let ready = avatar_config(&app);
        let state: State<AppState> = app.state();
        let mut effects = state.6.write().unwrap();
        if !effects
            .avatar
            .as_ref()
            .is_some_and(|current| std::sync::Arc::ptr_eq(current, &waiting))
        {
            return;
        }
        match ready {
            Ok(config) => effects.avatar = Some(config),
            Err(error) => {
                record_release_error(&error);
                waiting.tracking.lock().unwrap().error = Some(error);
            }
        }
    });
}
#[derive(Serialize)]
struct CameraAvatarState {
    supported: bool,
    installed: bool,
    enabled: bool,
    custom_art: bool,
    vrm: bool,
    model_name: Option<String>,
    calibrated: bool,
    zoom_percent: u16,
    vertical_percent: i16,
    tracking: bool,
    error: Option<String>,
    job: Option<local_speech::voxcpm::installation::InstallStatus>,
}
#[tauri::command]
fn get_camera_avatar_state(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<CameraAvatarState> {
    if !avatar_caller(&window) {
        return OpResult::err("Trusted recorder required.");
    }
    let state: State<AppState> = app.state();
    let config = state.6.read().unwrap().avatar.clone();
    let tracking = config.as_ref().map(|c| c.tracking.lock().unwrap().clone());
    let job = local_speech::voxcpm::installation::status();
    let framing={let preferences=state.15.lock().unwrap();(preferences.camera_avatar_zoom_percent,preferences.camera_avatar_vertical_percent)};
    OpResult::ok(CameraAvatarState {
        supported: avatar_runtime::supported(),
        installed: avatar_runtime::root(&app)
            .is_ok_and(|r| r.join("Binary/facetracker.exe").is_file()),
        enabled: config.is_some(),
        custom_art: avatar_art_root(&app).is_ok_and(|r| r.exists()),
        vrm: avatar_art_root(&app).is_ok_and(|r|r.join("avatar.vrm").is_file()),
        model_name: config.as_ref().and_then(|c|c.vrm.as_ref().map(|v|v.name.clone())),
        calibrated: config.as_ref().and_then(|c|c.vrm.as_ref()).is_some_and(|v|v.calibrated.load(Ordering::Acquire)),
        zoom_percent: framing.0,
        vertical_percent: framing.1,
        tracking: tracking.as_ref().is_some_and(|t| {
            t.updated
                .is_some_and(|i| i.elapsed() < std::time::Duration::from_millis(500))
        }),
        error: config.as_ref().and_then(|c|c.vrm.as_ref().and_then(|v|v.error.lock().unwrap().clone())).or_else(||tracking.and_then(|t|t.error)),
        job: (job.pack_id == "avatar").then_some(job),
    })
}

/// Local-only import. Native file picker; no caller-supplied filesystem paths.
/// Validate and warm the GPU renderer before atomically replacing installed art.
#[tauri::command]
async fn choose_camera_avatar_vrm(app:tauri::AppHandle,window:tauri::WebviewWindow)->OpResult<bool>{
    if !avatar_caller(&window){return OpResult::err("Trusted recorder required.");}
    if let Err(e)=native_feature_access(&app).await.require(feature_policy::Feature::AdvancedCamera){return OpResult::err(e);}
    match tauri::async_runtime::spawn_blocking(move||{
        let Some(source)=rfd::FileDialog::new().set_title("Import VRM 1.0 avatar").add_filter("VRM 1.0 avatar",&["vrm"]).pick_file() else{return OpResult::ok(false);};
        let result=(||->Result<bool,String>{
            let root=avatar_art_root(&app)?;let parent=root.parent().unwrap();std::fs::create_dir_all(parent).map_err(|e|e.to_string())?;
            let stage=tempfile::Builder::new().prefix("avatar-vrm-").tempdir_in(parent).map_err(|e|e.to_string())?;
            let mut input=std::fs::File::open(&source).map_err(|e|e.to_string())?;
            let mut output=std::fs::File::create(stage.path().join("avatar.vrm")).map_err(|e|e.to_string())?;
            let count=std::io::copy(&mut std::io::Read::take(&mut input,kelios_cam::avatar::vrm::MAX_FILE_BYTES+1),&mut output).map_err(|e|e.to_string())?;
            if count>kelios_cam::avatar::vrm::MAX_FILE_BYTES{return Err("VRM file must be at most 64 MB.".into());}drop(output);
            let model=std::sync::Arc::new(kelios_cam::avatar::vrm::VrmAvatar::load(&stage.path().join("avatar.vrm")).map_err(|e|e.to_string())?);
            let accepted=rfd::MessageDialog::new().set_title("Import avatar").set_description(format!("{}\nBy {}\n\nOnly import characters you have permission to use. The model stays on this device.\n\nImport this avatar?",model.name,model.authors)).set_buttons(rfd::MessageButtons::YesNo).show();
            if accepted!=rfd::MessageDialogResult::Yes{return Ok(false);}
            let state:State<AppState>=app.state();let _prefs=state.15.lock().unwrap();
            if state.6.read().unwrap().avatar.as_ref().is_some_and(|c|c.runtime.is_none()){return Err("Wait for tracker verification before importing an avatar.".into());}
            let backup=parent.join(format!("art-backup-{}",uuid::Uuid::new_v4()));
            if root.exists(){std::fs::rename(&root,&backup).map_err(|e|e.to_string())?;}
            if let Err(error)=std::fs::rename(stage.path(),&root){if backup.exists(){let _=std::fs::rename(&backup,&root);}return Err(error.to_string());}
            let mut effects=state.6.write().unwrap();
            if let Some(current)=&effects.avatar{let mut next=kelios_cam::avatar::AvatarConfig::waiting();next.runtime=current.runtime.clone();next.vertical_percent.store(i32::from(_prefs.camera_avatar_vertical_percent),Ordering::Release);next.zoom_percent.store(_prefs.camera_avatar_zoom_percent,Ordering::Release);next.vrm=Some(model);effects.avatar=Some(std::sync::Arc::new(next));}
            drop(effects);if backup.exists(){let _=std::fs::remove_dir_all(backup);}Ok(true)
        })();match result{Ok(imported)=>OpResult::ok(imported),Err(e)=>OpResult::err(format!("Cannot import VRM avatar: {e}"))}
    }).await{Ok(result)=>result,Err(_)=>OpResult::err("VRM import stopped. Your previous avatar was not changed.")}
}
#[tauri::command]
async fn begin_camera_avatar_download(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<bool> {
    if !avatar_caller(&window) {
        return OpResult::err("Trusted recorder required.");
    }
    if let Err(e) = native_feature_access(&app)
        .await
        .require(feature_policy::Feature::AdvancedCamera)
    {
        return OpResult::err(e);
    }
    if !avatar_runtime::supported() {
        return OpResult::err("Avatar tracking currently requires Windows x64.");
    }
    let root = match avatar_runtime::root(&app) {
        Ok(root) => root,
        Err(e) => return OpResult::err(e),
    };
    let cache = root.parent().unwrap().join("download-cache");
    let (job, start) = match local_speech::voxcpm::installation::reserve_pack("avatar") {
        Ok(v) => v,
        Err(e) => return OpResult::err(e),
    };
    if start {
        job.phase("preparing");
        tauri::async_runtime::spawn(async move {
            let worker = job.clone();
            let result = tauri::async_runtime::spawn_blocking(move || {
                tauri::async_runtime::block_on(avatar_runtime::download(&root, &cache, &worker))
            })
            .await;
            job.finish(
                result.unwrap_or_else(|_| {
                    Err("Avatar installation stopped. Retry to resume.".into())
                }),
            );
        });
    }
    OpResult::ok(true)
}
#[tauri::command]
fn cancel_camera_avatar_download(window: tauri::WebviewWindow) -> OpResult<bool> {
    if !avatar_caller(&window) {
        return OpResult::err("Trusted recorder required.");
    }
    local_speech::voxcpm::installation::cancel_pack("avatar");
    OpResult::ok(true)
}
#[tauri::command]
async fn set_camera_avatar(
    enabled: bool,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<bool> {
    if !avatar_caller(&window) {
        return OpResult::err("Trusted recorder required.");
    }
    if enabled {
        if let Err(e) = native_feature_access(&app)
            .await
            .require(feature_policy::Feature::AdvancedCamera)
        {
            return OpResult::err(e);
        }
    }
    match tauri::async_runtime::spawn_blocking(move || {
        let config = if enabled {
            match avatar_config(&app) {
                Ok(c) => Some(c),
                Err(e) => return OpResult::err(e),
            }
        } else {
            None
        };
        let state: State<AppState> = app.state();
        let mut prefs = state.15.lock().unwrap();
        let mut next = prefs.clone();
        next.camera_avatar_enabled = enabled;
        if let Err(e) = write_preferences(&app, &next) {
            return OpResult::err(e);
        }
        *prefs = next;
        state.6.write().unwrap().avatar = config;
        OpResult::ok(enabled)
    })
    .await
    {
        Ok(v) => v,
        Err(_) => OpResult::err("Cannot update avatar mode."),
    }
}
#[tauri::command]
async fn choose_camera_avatar_art(
    builtin: bool,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<bool> {
    if !avatar_caller(&window) {
        return OpResult::err("Trusted recorder required.");
    }
    if let Err(e) = native_feature_access(&app)
        .await
        .require(feature_policy::Feature::AdvancedCamera)
    {
        return OpResult::err(e);
    }
    match tauri::async_runtime::spawn_blocking(move||->OpResult<bool>{
        let source=if builtin {None}else{match rfd::FileDialog::new().set_title("Choose avatar folder: idle.png, blink.png, talk.png, talk-blink.png").pick_folder(){Some(p)=>Some(p),None=>return OpResult::ok(false)}};
        let result=(||->Result<(),String>{
            let root=avatar_art_root(&app)?;let parent=root.parent().unwrap();std::fs::create_dir_all(parent).map_err(|e|e.to_string())?;
            let stage=tempfile::Builder::new().prefix("avatar-art-").tempdir_in(parent).map_err(|e|e.to_string())?;
            if let Some(source)=source {kelios_cam::avatar::load_sprites(&source).map_err(|e|e.to_string())?;for name in kelios_cam::avatar::SPRITE_NAMES {let mut input=std::fs::File::open(source.join(name)).map_err(|e|e.to_string())?;let mut output=std::fs::File::create(stage.path().join(name)).map_err(|e|e.to_string())?;std::io::copy(&mut std::io::Read::take(&mut input,8*1024*1024+1),&mut output).map_err(|e|e.to_string())?;}kelios_cam::avatar::load_sprites(stage.path()).map_err(|e|e.to_string())?;}
            let state:State<AppState>=app.state();let _prefs=state.15.lock().unwrap();
            if state.6.read().unwrap().avatar.as_ref().is_some_and(|c|c.runtime.is_none()){return Err("Turn Avatar off before changing its images while tracker verification is pending.".into());}
            let sprites=if builtin{None}else{Some(kelios_cam::avatar::load_sprites(stage.path()).map_err(|e|e.to_string())?)};
            let backup=parent.join(format!("art-backup-{}",uuid::Uuid::new_v4()));
            if root.exists(){std::fs::rename(&root,&backup).map_err(|e|e.to_string())?;}
            if !builtin {if let Err(e)=std::fs::rename(stage.path(),&root){if backup.exists(){let _=std::fs::rename(&backup,&root);}return Err(e.to_string());}}
            let mut effects=state.6.write().unwrap();if let Some(current)=effects.avatar.as_ref(){let mut next=kelios_cam::avatar::AvatarConfig::waiting();next.runtime=current.runtime.clone();next.sprites=sprites;effects.avatar=Some(std::sync::Arc::new(next));}
            drop(effects);if backup.exists(){let _=std::fs::remove_dir_all(&backup);}Ok(())
        })();match result {Ok(())=>OpResult::ok(true),Err(e)=>OpResult::err(format!("Cannot change avatar images: {e}"))}
    }).await {Ok(v)=>v,Err(_)=>OpResult::err("Cannot choose avatar images.")}
}
