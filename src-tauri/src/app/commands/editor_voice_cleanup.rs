// Retired voice files are tombstoned in the same atomic manifest as the edit.
// Removing library entries is immediate; physical collection is deliberately
// conservative and can be retried after Undo/recovery references expire.
fn voice_cleanup_references(value:&serde_json::Value, names:&mut std::collections::HashSet<String>) {
    match value {
        serde_json::Value::String(path) => { if let Some(name)=path.replace('\\',"/").rsplit('/').next() {names.insert(name.to_ascii_lowercase());} }
        serde_json::Value::Array(values)=>for v in values {voice_cleanup_references(v,names);},
        serde_json::Value::Object(values)=>for (key,v) in values {if key!="retired_voice_files"{voice_cleanup_references(v,names);}},
        _=>{}
    }
}

fn collect_retired_voice_files(
    store:&EditorTransactionStore, project:&ProjectManifest, history:&EditorHistory,
    imports:&std::path::Path, export_running:bool,
) -> Result<usize,String> {
    if export_running || project.retired_voice_files.is_empty() {return Ok(0);}
    let _lease=store.lock()?;
    // Never alter files while recovery may still publish a prior candidate.
    for entry in std::fs::read_dir(&store.records).map_err(|e|e.to_string())? {
        let entry=entry.map_err(|e|e.to_string())?;
        if entry.file_name().to_string_lossy().starts_with("pending-"){return Ok(0);}
    }
    let root=store.assets.canonicalize().map_err(|e|e.to_string())?;
    let imports=imports.canonicalize().map_err(|e|e.to_string())?;
    if imports==root || !imports.starts_with(&root){return Err("Voice cleanup folder is outside this project.".into());}
    // Validate the entire import chain, not just the final canonical target.
    let import_relative=imports.strip_prefix(&root).map_err(|e|e.to_string())?.to_string_lossy().replace('\\',"/");
    if editor_scoped_path(&root,&import_relative,false)?.canonicalize().map_err(|e|e.to_string())?!=imports {return Err("Voice cleanup folder changed.".into());}
    let mut protected=std::collections::HashSet::new();
    for p in std::iter::once(project).chain(history.undo.iter().chain(&history.redo).map(|entry|&entry.project)) {
        for asset in &p.assets {if let Some(name)=std::path::Path::new(&asset.relative_path).file_name(){protected.insert(name.to_string_lossy().to_ascii_lowercase());}}
    }
    // Read current disk authority plus its recovery copies. Any corrupt, linked
    // or oversized copy aborts collection rather than guessing what it needs.
    let parent=store.manifest.parent().ok_or("Manifest location unavailable.")?;
    let mut copies=vec![store.manifest.clone()];
    let previous=store.manifest.with_extension("previous.json");
    if previous.symlink_metadata().is_ok(){copies.push(previous);}
    let stem=store.manifest.file_stem().and_then(|s|s.to_str()).ok_or("Invalid manifest filename.")?;
    for entry in std::fs::read_dir(parent).map_err(|e|e.to_string())? {
        let entry=entry.map_err(|e|e.to_string())?;
        let name=entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(&format!("{stem}.")) && name.ends_with(".tmp") {copies.push(entry.path());}
        if copies.len()>128 {return Err("Too many recovery copies for safe voice cleanup.".into());}
    }
    for path in copies {
        let bytes=editor_read_bounded(&path,MAX_EDITOR_DOCUMENT_BYTES)?;
        let value:serde_json::Value=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
        voice_cleanup_references(&value,&mut protected);
    }
    let mut removed=0;
    let mut inspected=0;
    let candidates=project.retired_voice_files.iter().map(|relative|editor_scoped_path(&root,relative,false)).collect::<Result<Vec<_>,_>>()?;
    for path in candidates {
        // Require the exact UUID filename minted by narration publication.
        let Some(name)=path.file_name().and_then(|s|s.to_str()) else {continue;};
        let Some(id)=name.strip_prefix("voice-").and_then(|s|s.strip_suffix(".wav")) else {continue;};
        if id.len()!=36 || uuid::Uuid::parse_str(id).is_err() || protected.contains(&name.to_ascii_lowercase()) {continue;}
        let canonical=match path.canonicalize(){Ok(p)=>p,Err(e) if e.kind()==std::io::ErrorKind::NotFound=>continue,Err(e)=>return Err(e.to_string())};
        inspected+=1;if inspected>256{break;}
        if canonical.parent()!=Some(imports.as_path()) || !canonical.starts_with(&root){continue;}
        let metadata=path.symlink_metadata().map_err(|e|e.to_string())?;
        if editor_is_link(&metadata) || !metadata.is_file(){continue;}
        // Windows sharing violations are expected while a WebView releases
        // an old clip. Retry later; never fail the user's successful edit.
        if std::fs::remove_file(&canonical).is_ok(){removed+=1;}
    }
    Ok(removed)
}

fn cleanup_retired_editor_voices(app:&tauri::AppHandle,state:&AppState,session:&EditorSession) {
    if session.project.retired_voice_files.is_empty(){return;}
    static LAST:std::sync::Mutex<Option<(String,std::time::Instant)>>=std::sync::Mutex::new(None);
    let key=format!("{}:{}",session.output_path,session.edit_revision.session_id);
    if let Ok(mut last)=LAST.lock() {
        if last.as_ref().is_some_and(|(k,t)|k==&key && t.elapsed()<std::time::Duration::from_secs(30)){return;}
        *last=Some((key,std::time::Instant::now()));
    } else {return;}
    if protect_active_recording_path(std::path::Path::new(&session.output_path)).is_err(){return;}
    let running=state.14.lock().unwrap().as_ref().is_some_and(|task|task.outcome.lock().unwrap().is_none());
    if running {return;}
    let Ok(store)=editor_transaction_store(app,std::path::Path::new(&session.output_path)) else{return;};
    let history=state.12.lock().unwrap();
    let folder=editor_import_directory(std::path::Path::new(&session.output_path));
    // Fail closed and silently retry; cleanup must not turn a valid project
    // edit or session refresh into an error toast.
    let _=collect_retired_voice_files(&store,&session.project,&history,&folder,running);
}

#[cfg(test)]
mod voice_cleanup_tests {
    use super::*;
    fn fixture()->(tempfile::TempDir,EditorTransactionStore,ProjectManifest,std::path::PathBuf,std::path::PathBuf) {
        let temp=tempfile::tempdir().unwrap();
        let root=temp.path().join("project");let imports=root.join("assets/imports");std::fs::create_dir_all(&imports).unwrap();
        let store=EditorTransactionStore::new(root.join("project.json"),root.clone(),temp.path().join("records"),false).unwrap();
        let mut p=ProjectManifest::new("cleanup",2.0,30);p.add_recording_track(TrackKind::Screen,"screen.mp4");
        let relative=format!("assets/imports/voice-{}.wav",uuid::Uuid::new_v4());let file=root.join(&relative);std::fs::write(&file,b"generated audio").unwrap();
        p.retired_voice_files.push(relative);
        std::fs::write(&store.manifest,serde_json::to_vec(&p).unwrap()).unwrap();
        (temp,store,p,imports,file)
    }
    fn referenced(p:&ProjectManifest)->ProjectManifest {
        let mut p=p.clone();let path=p.retired_voice_files[0].clone();
        let id=std::path::Path::new(&path).file_stem().unwrap().to_str().unwrap().to_owned();
        p.assets.push(ProjectAsset{id,kind:AssetKind::Audio,display_name:Some("Voiceover".into()),is_element:false,generated:true,relative_path:path,duration_ticks:1_000_000,waveform:None});p
    }
    #[test]
    fn voice_cleanup_preserves_undo_redo_backup_export_and_imports() {
        let (_temp,store,p,imports,file)=fixture();let mut history=EditorHistory::default();
        let external=imports.join("imported.wav");std::fs::write(&external,b"original").unwrap();
        for undo in [true,false] {
            let entry=EditorHistoryEntry{project:referenced(&p),label:"Delete voice".into()};
            if undo {history.undo.push(entry);}else{history.redo.push(entry);}
            assert_eq!(collect_retired_voice_files(&store,&p,&history,&imports,false).unwrap(),0);assert!(file.exists());
            history.undo.clear();history.redo.clear();
        }
        assert_eq!(collect_retired_voice_files(&store,&p,&history,&imports,true).unwrap(),0);
        let previous=store.manifest.with_extension("previous.json");
        std::fs::write(&previous,serde_json::to_vec(&referenced(&p)).unwrap()).unwrap();
        assert_eq!(collect_retired_voice_files(&store,&p,&history,&imports,false).unwrap(),0);
        std::fs::write(&previous,serde_json::to_vec(&p).unwrap()).unwrap();
        assert_eq!(collect_retired_voice_files(&store,&p,&history,&imports,false).unwrap(),1);
        assert!(!file.exists());assert_eq!(std::fs::read(external).unwrap(),b"original");
        assert_eq!(collect_retired_voice_files(&store,&p,&history,&imports,false).unwrap(),0);
    }
    #[test]
    fn voice_cleanup_fails_closed_on_corrupt_recovery_and_pending_commit() {
        let (_temp,store,mut p,imports,file)=fixture();let history=EditorHistory::default();
        let previous=store.manifest.with_extension("previous.json");std::fs::write(&previous,b"broken").unwrap();
        assert!(collect_retired_voice_files(&store,&p,&history,&imports,false).is_err());assert!(file.exists());
        std::fs::write(&previous,serde_json::to_vec(&p).unwrap()).unwrap();
        let pending=store.records.join("pending-example.json");std::fs::write(&pending,b"pending").unwrap();
        assert_eq!(collect_retired_voice_files(&store,&p,&history,&imports,false).unwrap(),0);assert!(file.exists());
        std::fs::remove_file(pending).unwrap();
        p.retired_voice_files.insert(0,"../outside.wav".into());
        assert!(collect_retired_voice_files(&store,&p,&history,&imports,false).is_err());assert!(file.exists());
    }
    #[test]
    fn voice_cleanup_respects_undo_redo_restoration_and_never_leaves_owned_folder() {
        let (_temp,store,mut p,imports,file)=fixture();
        let mut history=EditorHistory::default();
        history.push_undo(EditorHistoryEntry{project:referenced(&p),label:"Delete voice".into()});
        let restored=history.restore_steps(p.clone(),true,1).unwrap();
        assert!(!restored.assets.iter().all(|a|a.kind!=AssetKind::Audio));
        assert_eq!(collect_retired_voice_files(&store,&restored,&history,&imports,false).unwrap(),0);
        let redone=history.restore_steps(restored,false,1).unwrap();
        assert_eq!(collect_retired_voice_files(&store,&redone,&history,&imports,false).unwrap(),0);assert!(file.exists());
        history.undo.clear();history.redo.clear();
        let foreign=store.assets.join(format!("voice-{}.wav",uuid::Uuid::new_v4()));std::fs::write(&foreign,b"not in owned imports").unwrap();
        p.retired_voice_files.push(foreign.file_name().unwrap().to_str().unwrap().into());
        assert_eq!(collect_retired_voice_files(&store,&p,&history,&imports,false).unwrap(),1);
        assert_eq!(std::fs::read(foreign).unwrap(),b"not in owned imports");
    }
}
