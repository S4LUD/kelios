use super::*;

#[derive(Serialize)]
pub(super) struct VoiceExportResult {canceled:bool,destination:Option<String>}
static EXPORTING:AtomicBool=AtomicBool::new(false);
struct ExportReservation;
impl Drop for ExportReservation {fn drop(&mut self){EXPORTING.store(false,Ordering::Release);}}
impl ExportReservation {
    fn claim()->Result<Self,String> {
        EXPORTING.compare_exchange(false,true,Ordering::AcqRel,Ordering::Acquire)
            .map_err(|_|"An audio export is already open or running.".to_owned())?;Ok(Self)
    }
}
fn export_destination(mut destination:PathBuf,root:&Path)->Result<PathBuf,String> {
    if !destination.extension().is_some_and(|ext|ext.eq_ignore_ascii_case("wav")) {
        if destination.extension().is_some(){return Err("Choose a filename ending in .wav.".into());}
        destination.set_extension("wav");
        if destination.exists(){return Err("Select the existing .wav filename explicitly to confirm replacement.".into());}
    }
    protect_active_recording_path(&destination)?;
    let parent=destination.parent().ok_or("Choose a valid export folder.")?.canonicalize().map_err(|_|"Cannot open the export folder.")?;
    let target=parent.join(destination.file_name().ok_or("Choose a valid filename.")?);
    if target.starts_with(root){return Err("Export outside the project folder to protect its media.".into());}
    if std::fs::symlink_metadata(&target).is_ok_and(|meta|meta.file_type().is_symlink()){return Err("Choose a regular destination file, not a symbolic link.".into());}
    Ok(target)
}

#[tauri::command]
pub(super) async fn export_editor_voice_clip(
    clip_id:String,expected_revision:EditorRevision,app:tauri::AppHandle,window:tauri::WebviewWindow,
)->OpResult<VoiceExportResult> {
    if !editor_proposal_caller_allowed(&window){return OpResult::err("Trusted editor required.");}
    if let Err(e)=native_feature_access(&app).await.require(feature_policy::Feature::CreatorTools){return OpResult::err(e);}
    let reservation=match ExportReservation::claim(){Ok(value)=>value,Err(error)=>return OpResult::err(error)};
    tauri::async_runtime::spawn_blocking(move || {
        let _reservation=reservation;
        let export=||->Result<VoiceExportResult,String> {
            // Pin a private source snapshot under the mutation lock. Project
            // edits/deletion cannot retire this source midway through copying.
            let temp=tempfile::Builder::new().prefix("kelios-audio-export-").tempdir().map_err(|_|"Cannot prepare audio export.")?;
            let (root,clip,ticks,muted,source)={
                let state=app.state::<AppState>();let _guard=state.20.lock().unwrap();
                let session=state.10.lock().unwrap().clone().ok_or("Open a project first.")?;
                expected_revision.require_current(&session.edit_revision)?;
                let (track,clip)=session.project.tracks.iter().find_map(|track|track.clips.iter().find(|clip|clip.id==clip_id).map(|clip|(track,clip))).ok_or("The selected audio clip is unavailable.")?;
                let asset=session.project.assets.iter().find(|asset|asset.id==clip.asset_id && asset.kind==kelios_project::AssetKind::Audio)
                    .ok_or("Choose an audio clip.")?;
                let root=editor_asset_root(Path::new(&session.output_path)).canonicalize().map_err(|_|"Project is unavailable.")?;
                let source=editor_scoped_path(&root,&asset.relative_path,false)?;
                // Keep the original container suffix for imported MP3/FLAC/etc.
                let snapshot=temp.path().join("source").with_extension(source.extension().unwrap_or_default());
                std::fs::copy(&source,&snapshot).map_err(|_|"Cannot read the selected audio clip.")?;
                (root,clip.clone(),session.project.timebase.ticks_per_second,track.muted,snapshot)
            };
            let mut dialog=rfd::FileDialog::new().set_title("Export selected audio (edits and mute applied)")
                .add_filter("WAV audio",&["wav"]).set_file_name("Kelios-Audio.wav");
            if let Ok(directory)=app.path().audio_dir() {if directory.is_dir(){dialog=dialog.set_directory(directory);}}
            let Some(destination)=dialog.save_file() else {
                return Ok(VoiceExportResult{canceled:true,destination:None});
            };
            let target=export_destination(destination,&root)?;
            let parent=target.parent().ok_or("Choose a valid export folder.")?;
            kelios_encode::export_audio_clip(&source,&temp.path().join("render.wav"),&clip,ticks,muted,&AtomicBool::new(false))
                .map_err(|_|"Could not render the selected audio. No destination file was changed.")?;
            // Stage in the destination directory so replacing a confirmed
            // existing export is atomic, including across different drives.
            let mut staged=tempfile::NamedTempFile::new_in(parent).map_err(|_|"Cannot write to the export folder.")?;
            let mut rendered=std::fs::File::open(temp.path().join("render.wav")).map_err(|_|"Cannot read the audio export.")?;
            std::io::copy(&mut rendered,&mut staged).map_err(|_|"Cannot save the audio export.")?;
            staged.as_file().sync_all().map_err(|_|"Cannot finish the audio export.")?;
            staged.persist(&target).map_err(|_|"Cannot publish the audio export. The previous file was kept.")?;
            Ok(VoiceExportResult{canceled:false,destination:Some(target.to_string_lossy().into_owned())})
        };
        match export(){Ok(value)=>OpResult::ok(value),Err(error)=>OpResult::err(error)}
    }).await.unwrap_or_else(|_|OpResult::err("Audio export stopped unexpectedly."))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn destinations_protect_project_assets_and_require_explicit_wav_replacement() {
        let temp=tempfile::tempdir().unwrap();let project=temp.path().join("project");std::fs::create_dir(&project).unwrap();
        let root=project.canonicalize().unwrap();
        assert!(export_destination(project.join("voice.wav"),&root).is_err());
        assert!(export_destination(temp.path().join("voice.mp3"),&root).is_err());
        let wav=temp.path().join("saved.wav");std::fs::write(&wav,b"existing export").unwrap();
        assert!(export_destination(temp.path().join("saved"),&root).is_err());
        assert!(export_destination(wav.clone(),&root).is_ok());
        assert_eq!(std::fs::read(wav).unwrap(),b"existing export");
        assert!(export_destination(temp.path().join("new"),&root).unwrap().ends_with("new.wav"));
    }
    #[test]
    fn cancellation_is_non_null_and_reservation_is_released_on_drop() {
        let first=ExportReservation::claim().unwrap();assert!(ExportReservation::claim().is_err());drop(first);
        let second=ExportReservation::claim().unwrap();drop(second);
        let value=serde_json::to_value(VoiceExportResult{canceled:true,destination:None}).unwrap();assert_eq!(value["canceled"],true);assert!(value.is_object());
    }
}
