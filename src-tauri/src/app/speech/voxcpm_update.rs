//! Small, pinned worker updates reuse the installed model and runtime libraries.
use super::*;

const LOCK:&str=include_str!("../../../../scripts/voxcpm-worker-update.lock.json");
pub(crate) fn current(root:&Path)->bool {
    std::fs::read(root.join("bundle.json")).ok().filter(|bytes|bytes.len()<=2*1024*1024)
        .and_then(|bytes|serde_json::from_slice::<Value>(&bytes).ok())
        .is_some_and(|value|value["story_prompt_revision"].as_u64().is_some_and(|v|v>=4))
}
fn lock(id:&str)->Result<Value,String> {
    let all:Value=serde_json::from_str(LOCK).map_err(|_|"Invalid worker update inventory.")?;
    Ok(all[if id=="voxcpm2-gpu"{"gpu"}else{"cpu"}].clone())
}
fn compatible_base(lock:&Value,hash:&str)->bool {
    lock["base_bundle_sha256"].as_str()==Some(hash) || lock["compatible_base_bundles"].as_array()
        .is_some_and(|bases|bases.iter().any(|base|base.as_str()==Some(hash)))
}
pub(super) fn reuse(source:&Path,stage:&Path,id:&str,job:&InstallJob)->Result<(),String> {
    let lock=lock(id)?;
    if !compatible_base(&lock,&digest(&source.join("bundle.json"),job)?) {
        return Err("This runtime cannot use the worker update. Its installation was kept.".into());
    }
    let canonical=dunce::canonicalize(source).map_err(|_|"Cannot read the installed runtime.")?;
    let bytes=std::fs::read(source.join("bundle.json")).map_err(|_|"Cannot read runtime inventory.")?;
    let bundle:Value=serde_json::from_slice(&bytes).map_err(|_|"Invalid runtime inventory.")?;
    job.phase("verifying");
    for file in bundle["files"].as_array().ok_or("Invalid runtime inventory.")? {
        job.check_cancel()?;
        let relative=Path::new(text(file,"path")?);
        if !safe(relative){return Err("Invalid runtime path.".into());}
        if relative.starts_with("model"){continue;}
        let source=dunce::canonicalize(source.join(relative)).map_err(|_|"Installed runtime is incomplete.")?;
        if !source.starts_with(&canonical) || digest(&source,job)?!=text(file,"sha256")? {
            return Err("Installed runtime integrity check failed. Nothing was replaced.".into());
        }
        let target=stage.join(relative);
        if let Some(parent)=target.parent(){std::fs::create_dir_all(parent).map_err(|_|"Cannot stage runtime directories.")?;}
        if std::fs::hard_link(&source,&target).is_err(){copy(&source,&target,job)?;}
    }
    write(stage,"bundle.json",&bytes)
}
pub(super) async fn update(client:&reqwest::Client,stage:&Path,id:&str,cache:&Path,job:&InstallJob,
    downloaded:&mut Vec<PathBuf>)->Result<(),String> {
    if current(stage){return Ok(());}
    let lock=lock(id)?;
    if !compatible_base(&lock,&digest(&stage.join("bundle.json"),job)?) {
        return Err("The worker update does not match this runtime. Nothing was replaced.".into());
    }
    job.file_count.fetch_add(1,Ordering::Release);
    let archive=asset(client,&lock,cache,job).await?;
    let patch=tempfile::tempdir_in(stage.parent().ok_or("Invalid runtime stage.")?).map_err(|_|"Cannot stage worker update.")?;
    extract_limited(&archive,patch.path(),true,job,128*1024*1024)?;
    let paths=["runtime/kelios-voxcpm-worker.exe","bundle.json","provenance.json","kelios-worker-source.py","kelios-devices-source.py"];
    let mut entries=Vec::new();inventory(patch.path(),patch.path(),job,&mut entries)?;
    if entries.len()!=paths.len() || entries.iter().any(|entry|!paths.contains(&entry["path"].as_str().unwrap_or(""))) {
        return Err("Invalid worker update contents.".into());
    }
    for relative in paths {
        let target=stage.join(relative);
        // A reused file may be hardlinked to the live installation. Break that
        // link before writing so canceled/failed updates cannot modify it.
        if target.exists(){std::fs::remove_file(&target).map_err(|_|"Cannot stage worker replacement.")?;}
        copy(&patch.path().join(relative),&target,job)?;
    }
    if !current(stage){return Err("The worker update is incomplete.".into());}
    super::super::voxcpm::verify_story_runtime(stage,&job.cancel)?;
    downloaded.push(archive);
    Ok(())
}
pub(super) fn publish(stage:&Path,destination:&Path,job:&InstallJob)->Result<(),String> {
    job.check_cancel()?;
    if !destination.exists(){return std::fs::rename(stage,destination).map_err(|_|"Cannot activate the offline pack. No previous installation was replaced.".into());}
    let parent=destination.parent().ok_or("Invalid runtime destination.")?;
    let backup=parent.join(format!(".voice-runtime-backup-{}",uuid::Uuid::new_v4()));
    std::fs::rename(destination,&backup).map_err(|_|"The voice runtime is in use. Finish generation and retry the update.".to_owned())?;
    if std::fs::rename(stage,destination).is_err() {
        return match std::fs::rename(&backup,destination) {
            Ok(())=>Err("Cannot activate the worker update. Your previous runtime was restored.".into()),
            Err(_)=>Err("Cannot activate the update. Your previous runtime is retained in the voice-runtime-backup folder.".into()),
        };
    }
    if backup.parent()==Some(parent) {let _=std::fs::remove_dir_all(backup);}
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    #[ignore="Explicit cached worker upgrade against an installed runtime; source is never modified"]
    async fn cached_worker_upgrade_reuses_installed_dependencies() {
        let source=PathBuf::from(std::env::var_os("KELIOS_QUALIFIED_RUNTIME").expect("Set an existing runtime pack"));
        let cache=PathBuf::from(std::env::var_os("KELIOS_WORKER_UPDATE_CACHE").expect("Set the verified patch cache"));
        let id=std::env::var("KELIOS_RUNTIME_PACK_ID").unwrap_or_else(|_|"voxcpm2-gpu".into());
        let before=std::fs::read(source.join("bundle.json")).unwrap();
        let parent=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target/voice-quality");
        let temporary=tempfile::Builder::new().prefix("qualified-upgrade-").tempdir_in(parent).unwrap();
        let destination=temporary.path().join("pack");std::fs::create_dir(&destination).unwrap();
        reuse(&source,&destination,&id,&InstallJob::new()).unwrap();
        super::super::download(&id,&destination,&cache,Arc::new(InstallJob::new())).await.unwrap();
        assert!(current(&destination));assert!(super::super::installed(&destination,&id));
        assert_eq!(before,std::fs::read(source.join("bundle.json")).unwrap());
        println!("Qualified cached runtime upgrade: {}",temporary.keep().display());
    }
    #[test]
    fn failed_and_canceled_publication_preserves_previous_runtime() {
        let root=tempfile::tempdir().unwrap();let dest=root.path().join("runtime");std::fs::create_dir(&dest).unwrap();
        std::fs::write(dest.join("original"),b"old").unwrap();
        assert!(publish(&root.path().join("missing"),&dest,&InstallJob::new()).is_err());
        assert_eq!(std::fs::read(dest.join("original")).unwrap(),b"old");
        let stage=root.path().join("stage");std::fs::create_dir(&stage).unwrap();std::fs::write(stage.join("new"),b"new").unwrap();
        let job=InstallJob::new();job.cancel.store(true,Ordering::Release);
        assert!(publish(&stage,&dest,&job).is_err());assert!(dest.join("original").exists());
        publish(&stage,&dest,&InstallJob::new()).unwrap();assert_eq!(std::fs::read(dest.join("new")).unwrap(),b"new");
    }
}
