//! Pinned optional OpenSeeFace distribution. Nothing from the webview is executable input.
use crate::local_speech::{packs, voxcpm::installation::InstallJob};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};
pub const VERSION: &str = "openseeface-v1.20.5";
const URL: &str =
    "https://github.com/emilianavt/OpenSeeFace/releases/download/v1.20.5/OpenSeeFace-v1.20.5.zip";
const ARCHIVE_HASH: &str = "c9223f3547dce65b09705bb9ff74439b7d36e1c37bbe9668672711cf5aa31147";
const INVENTORY_HASH: &str = "52555561b6662a86e29e219d4cf61be9aca29f669f02146ad21047e03277b24b";
pub fn supported() -> bool {
    cfg!(all(target_os = "windows", target_arch = "x86_64"))
}
pub fn root(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    use tauri::Manager;
    Ok(app
        .path()
        .app_data_dir()
        .map_err(|_| "Avatar storage unavailable.")?
        .join("camera-avatar")
        .join(VERSION))
}
fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains('\\')
        && name.trim_end_matches('/').split('/').all(|part| {
            let stem = part.split('.').next().unwrap_or("").to_ascii_uppercase();
            !part.is_empty()
                && part != "."
                && part != ".."
                && !part.ends_with(['.', ' '])
                && !part.chars().any(|c| c < ' ' || ":*?\"<>|".contains(c))
                && !matches!(
                    stem.as_str(),
                    "CON"
                        | "PRN"
                        | "AUX"
                        | "NUL"
                        | "COM1"
                        | "COM2"
                        | "COM3"
                        | "COM4"
                        | "COM5"
                        | "COM6"
                        | "COM7"
                        | "COM8"
                        | "COM9"
                        | "LPT1"
                        | "LPT2"
                        | "LPT3"
                        | "LPT4"
                        | "LPT5"
                        | "LPT6"
                        | "LPT7"
                        | "LPT8"
                        | "LPT9"
                )
        })
}
fn inventory(root: &Path, job: Option<&InstallJob>) -> Result<String, String> {
    fn walk(
        root: &Path,
        dir: &Path,
        rows: &mut BTreeMap<String, (u64, String)>,
        job: Option<&InstallJob>,
    ) -> Result<(), String> {
        for entry in std::fs::read_dir(dir).map_err(|e| e.to_string())? {
            if let Some(job) = job {
                job.check_cancel()?;
            }
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            let meta = std::fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
            if meta.file_type().is_symlink() {
                return Err("Avatar runtime must not contain links.".into());
            }
            if meta.is_dir() {
                walk(root, &path, rows, job)?;
            } else {
                if !meta.is_file() || meta.len() > 128 * 1024 * 1024 || rows.len() >= 512 {
                    return Err("Invalid avatar runtime contents.".into());
                }
                let name = path
                    .strip_prefix(root)
                    .map_err(|e| e.to_string())?
                    .to_string_lossy()
                    .replace('\\', "/");
                if !safe_name(&name) {
                    return Err("Unsafe avatar runtime path.".into());
                }
                let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
                let mut hash = Sha256::new();
                let mut buffer = [0; 65536];
                loop {
                    if let Some(job) = job {
                        job.check_cancel()?;
                    }
                    let n = file.read(&mut buffer).map_err(|e| e.to_string())?;
                    if n == 0 {
                        break;
                    }
                    hash.update(&buffer[..n]);
                }
                rows.insert(name, (meta.len(), format!("{:x}", hash.finalize())));
            }
        }
        Ok(())
    }
    let mut rows = BTreeMap::new();
    walk(root, root, &mut rows, job)?;
    let mut hash = Sha256::new();
    for (name, (size, digest)) in rows {
        hash.update(format!("{name}:{size}:{digest}\n"));
    }
    Ok(format!("{:x}", hash.finalize()))
}
pub fn verify(root: &Path, job: Option<&InstallJob>) -> Result<(), String> {
    if inventory(root, job)? != INVENTORY_HASH {
        return Err("Avatar runtime integrity check failed. Turn Avatar off, then choose Check / repair tracker.".into());
    }
    Ok(())
}
pub fn extract(archive: &Path, root: &Path, job: &InstallJob) -> Result<(), String> {
    job.check_cancel()?;
    let parent = root.parent().ok_or("Invalid avatar destination.")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    if root.exists() && verify(root, Some(job)).is_ok() {
        return Ok(());
    }
    let stage = tempfile::Builder::new()
        .prefix("avatar-stage-")
        .tempdir_in(parent)
        .map_err(|e| e.to_string())?;
    let file = std::fs::File::open(archive).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    if zip.len() > 1024 {
        return Err("Avatar archive has too many entries.".into());
    }
    let mut names = std::collections::HashSet::new();
    let mut total = 0u64;
    job.phase("extracting");
    job.completed.store(0, Ordering::Release);
    job.total.store(219_034_573, Ordering::Release);
    for i in 0..zip.len() {
        job.check_cancel()?;
        let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().map_err(|e| e.to_string())?.into_owned();
        if !safe_name(&name)
            || entry.enclosed_name().is_none()
            || !names.insert(name.trim_end_matches('/').to_ascii_lowercase())
            || entry.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000)
        {
            return Err("Unsafe avatar archive entry.".into());
        }
        total = total
            .checked_add(entry.size())
            .ok_or("Avatar archive is too large.")?;
        if total > 256 * 1024 * 1024 || entry.size() > 128 * 1024 * 1024 {
            return Err("Avatar archive is too large.".into());
        }
        let path = stage.path().join(entry.enclosed_name().unwrap());
        if entry.is_dir() {
            std::fs::create_dir_all(path).map_err(|e| e.to_string())?;
            continue;
        }
        std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        let mut output = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(path)
            .map_err(|e| e.to_string())?;
        let mut buffer = [0; 65536];
        let mut written = 0u64;
        loop {
            job.check_cancel()?;
            let n = entry.read(&mut buffer).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            written += n as u64;
            if written > entry.size() {
                return Err("Avatar archive size mismatch.".into());
            }
            output.write_all(&buffer[..n]).map_err(|e| e.to_string())?;
            job.completed.fetch_add(n as u64, Ordering::Relaxed);
        }
        output.sync_all().map_err(|e| e.to_string())?;
    }
    job.phase("verifying");
    verify(stage.path(), Some(job))?;
    job.check_cancel()?;
    let backup = parent.join(format!("runtime-backup-{}", uuid::Uuid::new_v4()));
    if root.exists() {
        std::fs::rename(root, &backup)
            .map_err(|e| format!("Turn Avatar off before repairing the tracker: {e}"))?;
    }
    if let Err(e) = std::fs::rename(stage.path(), root) {
        if backup.exists() {
            let _ = std::fs::rename(&backup, root);
        }
        return Err(format!("Cannot install avatar tracker: {e}"));
    }
    if backup.exists() {
        let _ = std::fs::remove_dir_all(&backup);
    }
    Ok(())
}
pub async fn download(root: &Path, cache: &Path, job: &InstallJob) -> Result<(), String> {
    if !supported() {
        return Err("The downloadable avatar tracker currently supports Windows x64 only.".into());
    }
    if root.exists() && verify(root, Some(job)).is_ok() {
        return Ok(());
    }
    std::fs::create_dir_all(cache).map_err(|e| e.to_string())?;
    if fs2::available_space(cache).map_err(|e| e.to_string())? < 768 * 1024 * 1024 {
        return Err(
            "At least 768 MB of free disk space is needed to install the avatar tracker.".into(),
        );
    }
    job.total.store(126_395_285, Ordering::Release);
    job.file_count.store(1, Ordering::Release);
    let file = packs::fetch(
        &packs::client()?,
        URL,
        ARCHIVE_HASH,
        126_395_285,
        cache,
        job,
    )
    .await?;
    extract(&file, root, job)?;
    let _ = std::fs::remove_file(&file);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn archive_paths_reject_windows_aliases_and_traversal() {
        for path in [
            "../bad",
            "/bad",
            "a//b",
            "C:/a",
            "a\\b",
            "a/CON.txt",
            "a/b. ",
            "a/../b",
        ] {
            assert!(!safe_name(path), "{path}");
        }
        assert!(safe_name("Binary/facetracker.exe"));
    }
    #[test]
    #[ignore = "Uses the explicitly downloaded upstream tracker archive"]
    fn real_archive_integrity_and_publish() {
        let archive = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/openseeface/OpenSeeFace-v1.20.5.zip");
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join(VERSION);
        let job = InstallJob::new();
        extract(&archive, &root, &job).unwrap();
        verify(&root, None).unwrap();
        std::fs::write(root.join("Binary/facetracker.exe"), b"corrupt").unwrap();
        assert!(verify(&root, None).is_err());
    }
}
