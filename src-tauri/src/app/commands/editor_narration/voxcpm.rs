use super::*;

#[derive(Clone)]
pub(super) struct VoiceReference {
    pub id:String,
    pub name:String,
    pub temporary:Arc<tempfile::TempDir>,
}
fn reference_slot()->&'static Mutex<Option<VoiceReference>> {
    static SLOT:std::sync::OnceLock<Mutex<Option<VoiceReference>>>=std::sync::OnceLock::new();
    SLOT.get_or_init(||Mutex::new(None))
}
pub(super) fn reference(id:&str)->Result<VoiceReference,String> {
    let chosen=reference_slot().lock().map_err(|_|"Voice reference is unavailable.")?.as_ref().filter(|r|r.id==id).cloned();
    if let Some(chosen)=chosen{return Ok(chosen);}
    narration_job_slot().lock().map_err(|_|"Voice reference is unavailable.")?.as_ref()
        .filter(|job|!job.cancel.load(Ordering::Acquire)).and_then(|job|job.reference.as_ref())
        .filter(|r|r.id==id).cloned().ok_or_else(||"The voice reference expired. Choose the clip again.".into())
}
#[cfg(test)]
mod retained_reference_tests {
    use super::*;
    #[test]
    fn a_navigation_cleared_picker_can_reuse_only_the_live_jobs_reference() {
        let mut job=narration_preview_tests::job(false);let id=uuid::Uuid::new_v4().to_string();
        job.reference=Some(VoiceReference{id:id.clone(),name:"Synthetic reference".into(),temporary:job.temporary.clone()});
        let cancel=job.cancel.clone();let previous=narration_job_slot().lock().unwrap().replace(job);
        assert_eq!(reference(&id).unwrap().name,"Synthetic reference");
        assert!(reference(&uuid::Uuid::new_v4().to_string()).is_err());
        cancel.store(true,Ordering::Release);assert!(reference(&id).is_err());
        *narration_job_slot().lock().unwrap()=previous;
    }
}
#[derive(Serialize)]
pub(super) struct ReferenceInfo {id:String,name:String}

#[tauri::command]
pub(super) async fn get_editor_voice_devices(app:tauri::AppHandle,window:tauri::WebviewWindow)->OpResult<Vec<local_speech::voxcpm::VoiceGpu>> {
    if !editor_proposal_caller_allowed(&window){return OpResult::err("Trusted editor required.");}
    let root=match local_speech::packs::root(&app,"voxcpm2-gpu"){Ok(root)=>root,Err(e)=>return OpResult::err(e)};
    if !local_speech::voxcpm::gpu_installed(&root){return OpResult::ok(Vec::new());}
    match tauri::async_runtime::spawn_blocking(move||local_speech::voxcpm::probe_devices(&root)).await {
        Ok(Ok(devices))=>OpResult::ok(devices),Ok(Err(error))=>OpResult::err(error),Err(_)=>OpResult::err("GPU detection failed. You can still try the selected device."),
    }
}

#[tauri::command]
pub(super) fn get_editor_voxcpm_status(app:tauri::AppHandle,window:tauri::WebviewWindow)->OpResult<bool> {
    if !editor_proposal_caller_allowed(&window){return OpResult::err("Trusted editor required.");}
    match local_speech::voxcpm::root(&app) {
        Ok(root)=>OpResult::ok(local_speech::voxcpm::installed(&root)),Err(e)=>OpResult::err(e),
    }
}
#[tauri::command]
pub(super) async fn install_editor_voxcpm_pack(app:tauri::AppHandle,window:tauri::WebviewWindow)->OpResult<bool> {
    if !editor_proposal_caller_allowed(&window){return OpResult::err("Trusted editor required.");}
    if let Err(e)=native_feature_access(&app).await.require(feature_policy::Feature::CreatorTools){return OpResult::err(e);}
    use tauri::Manager;
    let destination=match app.path().app_data_dir(){Ok(root)=>root.join("voice-packs/voxcpm2"),Err(_)=>return OpResult::err("Voice pack storage is unavailable.")};
    if local_speech::voxcpm::installed(&destination){return OpResult::ok(true);}
    let (job,start)=match local_speech::voxcpm::installation::reserve_pack("voxcpm2"){Ok(job)=>job,Err(e)=>return OpResult::err(e)};
    if !start{return OpResult::ok(true);}
    // Reserve BEFORE opening the native picker. Dialogs can be reopened while
    // the operation runs; none may start another multi-gigabyte installation.
    tauri::async_runtime::spawn(async move {
        let worker=job.clone();
        let result=tauri::async_runtime::spawn_blocking(move||->Result<(),String>{
            let Some(source)=rfd::FileDialog::new().set_title("Select the VoxCPM2 pack folder containing bundle.json").pick_folder() else {
                worker.cancel.store(true,Ordering::Release);return Err("Voice pack installation canceled.".into());
            };
            local_speech::voxcpm::install(&source,&destination,&worker)
        }).await;
        job.finish(result.unwrap_or_else(|_|Err("Could not install the offline voice pack. You can retry.".into())));
    });
    OpResult::ok(true)
}
#[tauri::command]
pub(super) fn get_editor_voxcpm_install_status(app:tauri::AppHandle,window:tauri::WebviewWindow)->OpResult<local_speech::voxcpm::installation::InstallStatus> {
    if !editor_proposal_caller_allowed(&window){return OpResult::err("Trusted editor required.");}
    let mut status=local_speech::voxcpm::installation::status();
    if status.pack_id!="voxcpm2"{status.state="idle".into();status.error=None;status.completed=0;status.total=0;}
    // A completed installation wins over a stale UI/previous attempt's error.
    if local_speech::voxcpm::root(&app).is_ok_and(|root|local_speech::voxcpm::installed(&root)) {
        status.state="ready".into();status.error=None;
    }
    OpResult::ok(status)
}
#[tauri::command]
pub(super) fn cancel_editor_voxcpm_install(window:tauri::WebviewWindow)->OpResult<bool> {
    if !editor_proposal_caller_allowed(&window){return OpResult::err("Trusted editor required.");}
    local_speech::voxcpm::installation::cancel_pack("voxcpm2");OpResult::ok(true)
}
#[tauri::command]
pub(super) async fn choose_editor_voice_reference(app:tauri::AppHandle,window:tauri::WebviewWindow)->OpResult<Option<ReferenceInfo>> {
    if !editor_proposal_caller_allowed(&window){return OpResult::err("Trusted editor required.");}
    if let Err(e)=native_feature_access(&app).await.require(feature_policy::Feature::CreatorTools){return OpResult::err(e);}
    let result=tauri::async_runtime::spawn_blocking(||->Result<Option<ReferenceInfo>,String>{
        let Some(path)=rfd::FileDialog::new().set_title("Choose an authorized voice reference (1–30 seconds)")
            .add_filter("Audio",&["wav","mp3","m4a","flac","ogg"]).pick_file() else {return Ok(None);};
        let metadata=std::fs::metadata(&path).map_err(|_|"Cannot read the reference clip.")?;
        if !metadata.is_file() || metadata.len()>100*1024*1024 {return Err("Choose a reference audio file under 100 MB.".into());}
        let probe=kelios_encode::probe_media(&path).map_err(|_|"Cannot read the reference audio.")?;
        if !probe.has_audio || !probe.duration_s.is_finite() || !(1.0..=30.0).contains(&probe.duration_s) {
            return Err("Choose a reference clip between 1 and 30 seconds. Trim a longer recording first.".into());
        }
        let temporary=Arc::new(tempfile::Builder::new().prefix("kelios-voice-reference-").tempdir().map_err(|_|"Cannot prepare a private voice reference.")?);
        let wav=kelios_encode::extract_analysis_audio_wav(&path,0.0,probe.duration_s,&AtomicBool::new(false)).map_err(|_|"Cannot decode the reference audio.")?;
        std::fs::write(temporary.path().join("reference.wav"),wav).map_err(|_|"Cannot prepare the reference audio.")?;
        let id=uuid::Uuid::new_v4().to_string();
        let name=path.file_name().map_or_else(||"Voice reference".into(),|n|n.to_string_lossy().into_owned());
        *reference_slot().lock().map_err(|_|"Voice reference is unavailable.")?=Some(VoiceReference{id:id.clone(),name:name.clone(),temporary});
        Ok(Some(ReferenceInfo{id,name}))
    }).await;
    match result {Ok(Ok(info))=>OpResult::ok(info),Ok(Err(e))=>OpResult::err(e),Err(_)=>OpResult::err("Could not prepare the voice reference.")}
}
#[tauri::command]
pub(super) fn clear_editor_voice_reference(reference_id:String,window:tauri::WebviewWindow)->OpResult<()> {
    if !editor_proposal_caller_allowed(&window){return OpResult::err("Trusted editor required.");}
    if let Ok(mut slot)=reference_slot().lock(){if slot.as_ref().is_some_and(|r|r.id==reference_id){*slot=None;}}
    OpResult::ok(())
}
