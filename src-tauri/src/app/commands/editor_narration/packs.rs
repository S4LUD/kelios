use super::*;
use local_speech::{packs,voxcpm::installation};

#[derive(Serialize)]
pub(super) struct PackState {installed:bool,supported:bool,download_bytes_hint:u64,job:Option<installation::InstallStatus>}
#[tauri::command]
pub(super) fn get_editor_offline_pack_status(pack_id:String,app:tauri::AppHandle,window:tauri::WebviewWindow)->OpResult<PackState>{
    if !editor_proposal_caller_allowed(&window){return OpResult::err("Trusted editor required.");}
    let root=match packs::root(&app,&pack_id){Ok(root)=>root,Err(e)=>return OpResult::err(e)};
    let state=installation::status();
    OpResult::ok(PackState{installed:packs::installed(&root,&pack_id),supported:packs::supported(),download_bytes_hint:packs::download_hint(&pack_id,&root),job:if state.pack_id==pack_id{Some(state)}else{None}})
}
#[tauri::command]
pub(super) async fn begin_editor_offline_pack_download(pack_id:String,app:tauri::AppHandle,window:tauri::WebviewWindow)->OpResult<bool>{
    if !editor_proposal_caller_allowed(&window){return OpResult::err("Trusted editor required.");}
    if let Err(e)=native_feature_access(&app).await.require(feature_policy::Feature::CreatorTools){return OpResult::err(e);}
    if !packs::supported(){return OpResult::err("Offline speech packs currently require Windows x64.");}
    let root=match packs::root(&app,&pack_id){Ok(root)=>root,Err(e)=>return OpResult::err(e)};
    if packs::installed(&root,&pack_id){return OpResult::ok(true);}
    let destination=match packs::destination(&app,&pack_id){Ok(root)=>root,Err(e)=>return OpResult::err(e)};
    use tauri::Manager;
    let cache=match app.path().app_data_dir(){Ok(root)=>root.join("offline-download-cache"),Err(_)=>return OpResult::err("Download storage is unavailable.")};
    let (job,start)=match installation::reserve_pack(&pack_id){Ok(job)=>job,Err(e)=>return OpResult::err(e)};
    if !start{return OpResult::ok(true);}
    job.phase("preparing");
    tauri::async_runtime::spawn(async move{
        let worker=job.clone();
        let result=tauri::async_runtime::spawn_blocking(move||tauri::async_runtime::block_on(packs::download(&pack_id,&destination,&cache,worker))).await;
        job.finish(result.unwrap_or_else(|_|Err("Offline pack installation stopped unexpectedly. Retry to resume.".into())));
    });
    OpResult::ok(true)
}
#[tauri::command]
pub(super) fn cancel_editor_offline_pack_download(pack_id:String,window:tauri::WebviewWindow)->OpResult<bool>{
    if !editor_proposal_caller_allowed(&window){return OpResult::err("Trusted editor required.");}
    if let Err(e)=packs::check_id(&pack_id){return OpResult::err(e);}
    installation::cancel_pack(&pack_id);
    OpResult::ok(true)
}
#[tauri::command]
pub(super) fn get_editor_offline_pack_activity(window:tauri::WebviewWindow)->OpResult<installation::InstallStatus>{
    if !editor_proposal_caller_allowed(&window){return OpResult::err("Trusted editor required.");}
    OpResult::ok(installation::status())
}
