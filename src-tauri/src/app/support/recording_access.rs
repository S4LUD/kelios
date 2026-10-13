// Developer navigation never permits modifying active recording output.
static RECORDING_STORAGE: Mutex<Option<(uuid::Uuid, std::path::PathBuf, bool)>> = Mutex::new(None);
// Only these exact app-generated companions belong to a combined recording.
fn remove_combined_audio_companions(output: &std::path::Path, recordings_root: &std::path::Path) -> Result<(), String> {
    let Some(stem) = output.file_stem().and_then(|name| name.to_str()) else { return Ok(()); };
    if stem.strip_prefix("kelios-").is_none_or(|number| number.parse::<u64>().is_err()) { return Ok(()); }
    let parent = output.parent().ok_or("Recording directory is unavailable.")?;
    if parent.canonicalize().map_err(|e| e.to_string())? != recordings_root { return Err("Recording companions are outside the recordings folder.".into()); }
    for suffix in ["-microphone-raw.wav", "-system-raw.wav", "-audio-clean.wav"] {
        let path = parent.join(format!("{stem}{suffix}"));
        match path.symlink_metadata() {
            Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => {
                if path.canonicalize().map_err(|e| e.to_string())?.parent() != Some(recordings_root) { return Err("Audio companion is outside the recordings folder.".into()); }
                std::fs::remove_file(path).map_err(|e| format!("Could not remove recording audio companion: {e}"))?;
            }
            Ok(_) => return Err("Recording audio companion is not a regular file.".into()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
            Err(error) => return Err(error.to_string()),
        }
    }
    Ok(())
}
struct RecordingStorageLease {
    id: uuid::Uuid,
    release_on_drop: bool,
}
impl Drop for RecordingStorageLease {
    fn drop(&mut self) {
        if self.release_on_drop {
            let mut active = RECORDING_STORAGE.lock().unwrap();
            if active.as_ref().is_some_and(|(id, _, _)| *id == self.id) {
                *active = None;
            }
        }
    }
}
fn reserve_recording_storage(
    path: std::path::PathBuf,
    folder: bool,
) -> Result<RecordingStorageLease, String> {
    let mut active = RECORDING_STORAGE.lock().unwrap();
    if active.is_some() {
        return Err("The previous recording is still saving.".into());
    }
    let id = uuid::Uuid::new_v4();
    *active = Some((id, path, folder));
    Ok(RecordingStorageLease {
        id,
        release_on_drop: true,
    })
}
fn finish_recording_storage() -> Option<RecordingStorageLease> {
    RECORDING_STORAGE
        .lock()
        .unwrap()
        .as_ref()
        .map(|(id, _, _)| RecordingStorageLease {
            id: *id,
            release_on_drop: true,
        })
}
fn recording_blocks_editor_actions(state: &AppState) -> bool {
    !cfg!(debug_assertions)
        && (state.0.lock().unwrap().is_some() || RECORDING_STORAGE.lock().unwrap().is_some())
}
fn normalize_recording_path(path: &std::path::Path) -> Result<std::path::PathBuf, String> {
    path.canonicalize()
        .or_else(|_| {
            let parent = path
                .parent()
                .ok_or_else(|| std::io::Error::other("missing parent"))?;
            let name = path
                .file_name()
                .ok_or_else(|| std::io::Error::other("missing filename"))?;
            Ok(parent.canonicalize()?.join(name))
        })
        .map_err(|_: std::io::Error| {
            "Could not verify the selected path against the active recording.".into()
        })
}
fn storage_paths_overlap(
    active: &std::path::Path,
    folder: bool,
    selected: &std::path::Path,
) -> bool {
    let normalize =
        |path: &std::path::Path| path.to_string_lossy().replace('\\', "/").to_lowercase();
    let a = normalize(active);
    let b = normalize(selected);
    if a == b || a.starts_with(&(b.clone() + "/")) {
        return true;
    }
    if folder {
        return b.starts_with(&(a + "/"));
    }
    active
        .parent()
        .zip(selected.parent())
        .is_some_and(|(a, b)| normalize(a) == normalize(b))
        && active
            .file_stem()
            .zip(selected.file_name())
            .is_some_and(|(stem, name)| {
                name.to_string_lossy()
                    .to_lowercase()
                    .starts_with(&(stem.to_string_lossy().to_lowercase() + "."))
            })
}
fn protect_active_recording_path(path: &std::path::Path) -> Result<(), String> {
    let active = RECORDING_STORAGE.lock().unwrap().clone();
    let Some((_, root, folder)) = active else {
        return Ok(());
    };
    if storage_paths_overlap(
        &normalize_recording_path(&root)?,
        folder,
        &normalize_recording_path(path)?,
    ) {
        return Err(
            "This recording is still being captured or saved. Choose a finished project.".into(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod recording_access_tests {
    use super::*;
    #[test]
    fn active_outputs_are_protected_not_other_finished_projects() {
        use std::path::Path;
        assert!(storage_paths_overlap(
            Path::new("C:/Recordings/kelios-1"),
            true,
            Path::new("C:/Recordings/kelios-1/screen.mp4")
        ));
        assert!(storage_paths_overlap(
            Path::new("C:/Recordings/kelios-1"),
            true,
            Path::new("C:/Recordings")
        ));
        assert!(!storage_paths_overlap(
            Path::new("C:/Recordings/kelios-1"),
            true,
            Path::new("C:/Recordings/kelios-10")
        ));
        for name in [
            "kelios-1.mp4",
            "kelios-1.mkv",
            "kelios-1.pcm",
            "KELIOS-1.mp4",
        ] {
            assert!(storage_paths_overlap(
                Path::new("C:/Recordings/kelios-1.mp4"),
                false,
                &Path::new("C:/Recordings").join(name)
            ));
        }
        assert!(!storage_paths_overlap(
            Path::new("C:/Recordings/kelios-1.mp4"),
            false,
            Path::new("C:/Recordings/kelios-10.mp4")
        ));
    }
}
