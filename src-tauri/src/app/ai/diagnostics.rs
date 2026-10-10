//! Strict metadata-only records: no caller-controlled strings or bodies.
use super::AiError;
use std::{
    io::Write,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
const FILE_LIMIT: u64 = 2 * 1024 * 1024;
static WRITER: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn append_with_limit(directory: &Path, error: Option<AiError>, limit: u64) -> std::io::Result<()> {
    let _writer = WRITER
        .lock()
        .map_err(|_| std::io::Error::other("diagnostic writer unavailable"))?;
    std::fs::create_dir_all(directory)?;
    let paths = [
        directory.join("connection-0.jsonl"),
        directory.join("connection-1.jsonl"),
        directory.join("connection-2.jsonl"),
    ];
    for path in std::iter::once(directory.to_path_buf()).chain(paths.iter().cloned()) {
        if let Ok(metadata) = std::fs::symlink_metadata(path) {
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::fs::MetadataExt;
                if metadata.file_attributes() & 0x400 != 0 {
                    return Err(std::io::Error::other("diagnostic reparse point rejected"));
                }
            }
            if metadata.file_type().is_symlink() {
                return Err(std::io::Error::other("diagnostic link rejected"));
            }
        }
    }
    let line=serde_json::json!({"at_epoch_seconds":SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs(),"event":"connection_test","outcome":error.map(AiError::code).unwrap_or("probe_passed")}).to_string()+"\n";
    if std::fs::metadata(&paths[0]).map_or(0, |m| m.len()) + line.len() as u64 > limit {
        if paths[2].exists() {
            std::fs::remove_file(&paths[2])?;
        }
        if paths[1].exists() {
            std::fs::rename(&paths[1], &paths[2])?;
        }
        if paths[0].exists() {
            std::fs::rename(&paths[0], &paths[1])?;
        }
    }
    std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(&paths[0])?
        .write_all(line.as_bytes())
}
pub fn record(directory: &Path, error: Option<AiError>) -> std::io::Result<()> {
    append_with_limit(directory, error, FILE_LIMIT)
}
pub fn clear(directory: &Path) -> std::io::Result<()> {
    let _writer = WRITER
        .lock()
        .map_err(|_| std::io::Error::other("diagnostic writer unavailable"))?;
    // Delete only these three owned files, never recurse or enumerate assets.
    let mut paths = vec![directory.to_path_buf()];
    paths.extend((0..3).map(|i| directory.join(format!("connection-{i}.jsonl"))));
    for path in &paths {
        if let Ok(metadata) = std::fs::symlink_metadata(path) {
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::fs::MetadataExt;
                if metadata.file_attributes() & 0x400 != 0 {
                    return Err(std::io::Error::other("diagnostic reparse point rejected"));
                }
            }
            if metadata.file_type().is_symlink() {
                return Err(std::io::Error::other("diagnostic link rejected"));
            }
        }
    }
    for path in paths.iter().skip(1) {
        match std::fs::remove_file(path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn diagnostics_are_fixed_metadata_only_and_three_files_bounded() {
        let root =
            std::env::temp_dir().join(format!("kelios-ai-diagnostics-{}", uuid::Uuid::new_v4()));
        for _ in 0..20 {
            append_with_limit(&root, Some(AiError::InvalidKey), 256).unwrap();
        }
        let entries: Vec<_> = std::fs::read_dir(&root).unwrap().collect();
        assert_eq!(entries.len(), 3);
        for entry in entries {
            let path = entry.unwrap().path();
            assert!(std::fs::metadata(&path).unwrap().len() <= 256);
            for line in std::fs::read_to_string(&path).unwrap().lines() {
                let record: serde_json::Value = serde_json::from_str(line).unwrap();
                assert_eq!(record.as_object().unwrap().len(), 3);
                assert_eq!(record["outcome"], "invalid_key");
            }
            std::fs::remove_file(path).unwrap();
        }
        std::fs::remove_dir(root).unwrap();
    }
    #[test]
    fn clearing_diagnostics_preserves_every_unrelated_file() {
        let root =
            std::env::temp_dir().join(format!("kelios-ai-diagnostics-{}", uuid::Uuid::new_v4()));
        record(&root, None).unwrap();
        let unrelated = root.join("keep.txt");
        std::fs::write(&unrelated, b"unrelated").unwrap();
        clear(&root).unwrap();
        assert!(root.join("connection-0.jsonl").exists() == false);
        assert_eq!(std::fs::read(&unrelated).unwrap(), b"unrelated");
        std::fs::remove_file(unrelated).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
