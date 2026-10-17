use super::*;

pub(super) fn editor_digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub(super) fn editor_candidate_digest<'a>(
    project: &ProjectManifest,
    base: &str,
    generated: impl Iterator<Item = (&'a str, String)>,
) -> Result<String, String> {
    let files: BTreeMap<_, _> = generated.collect();
    Ok(editor_digest(
        &serde_json::to_vec(&(project, base, files)).map_err(|e| e.to_string())?,
    ))
}

pub(super) fn editor_file_digest(file: &mut File, cancel: &AtomicBool) -> Result<String, String> {
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        if cancel.load(Ordering::Acquire) {
            return Err("edit preparation canceled".into());
        }
        let count = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

pub(super) fn editor_safe_relative(path: &str) -> Result<PathBuf, String> {
    let path = Path::new(path);
    if path.as_os_str().is_empty() || !path.components().all(|c| matches!(c, Component::Normal(_)))
    {
        return Err("asset path must stay inside the authorized project".into());
    }
    Ok(path.to_owned())
}

pub(super) fn editor_is_link(metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    metadata.file_type().is_symlink()
}

/// Reject traversal/reparse points; only create parents within the canonical root.
pub(super) fn editor_scoped_path(
    root: &Path,
    relative: &str,
    create_parents: bool,
) -> Result<PathBuf, String> {
    let relative = editor_safe_relative(relative)?;
    let mut cursor = root.to_owned();
    let parts: Vec<_> = relative.components().collect();
    for (index, part) in parts.iter().enumerate() {
        cursor.push(part.as_os_str());
        match cursor.symlink_metadata() {
            Ok(metadata) if editor_is_link(&metadata) => {
                return Err("linked/reparse asset paths are not allowed".into())
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if create_parents && index + 1 < parts.len() {
                    std::fs::create_dir(&cursor).map_err(|e| e.to_string())?;
                }
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(cursor)
}

pub(super) fn editor_read_bounded(path: &Path, maximum: u64) -> Result<Vec<u8>, String> {
    let metadata = path.symlink_metadata().map_err(|e| e.to_string())?;
    if editor_is_link(&metadata) || !metadata.is_file() || metadata.len() > maximum {
        return Err("transaction file is linked, invalid or too large".into());
    }
    let mut data = Vec::new();
    File::open(path)
        .map_err(|e| e.to_string())?
        .take(maximum + 1)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    if data.len() as u64 > maximum {
        return Err("transaction file exceeded its size limit".into());
    }
    Ok(data)
}

/// File data is synced before a same-volume atomic replacement. Windows uses
/// write-through replacement; power-loss behavior still depends on the device.
pub(super) fn editor_atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path.parent().ok_or("missing transaction parent")?;
    if path
        .symlink_metadata()
        .is_ok_and(|m| editor_is_link(&m) || !m.is_file())
    {
        return Err("refusing to replace a linked or non-file destination".into());
    }
    let owner = editor_digest(
        path.file_name()
            .ok_or("missing target filename")?
            .to_string_lossy()
            .as_bytes(),
    );
    let temporary = parent.join(format!(
        ".kelios-write-{owner}-{}.tmp",
        uuid::Uuid::new_v4()
    ));
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|e| e.to_string())?;
        file.write_all(bytes).map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        drop(file);
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            use windows::{
                core::PCWSTR,
                Win32::Storage::FileSystem::{
                    MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
                },
            };
            let source: Vec<u16> = temporary.as_os_str().encode_wide().chain(Some(0)).collect();
            let target: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
            unsafe {
                MoveFileExW(
                    PCWSTR(source.as_ptr()),
                    PCWSTR(target.as_ptr()),
                    MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                )
            }
            .map_err(|e| e.to_string())?;
        }
        #[cfg(not(windows))]
        {
            std::fs::rename(&temporary, path).map_err(|e| e.to_string())?;
            File::open(parent)
                .and_then(|directory| directory.sync_all())
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}
