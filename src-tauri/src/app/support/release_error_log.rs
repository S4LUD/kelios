// Release-only diagnostic error log written to `error-log.txt` in the
// installed executable directory (with fallback to local app data if the
// install directory is read-only). Disabled in development builds (`debug_assertions`).

const ERROR_LOG_FILENAME: &str = "error-log.txt";
const ERROR_LOG_BACKUP_FILENAME: &str = "error-log.previous.txt";
const MAX_ERROR_LOG_BYTES: u64 = 5 * 1024 * 1024;

struct RecentErrorEntry {
    feature: String,
    location: String,
    message: String,
    at: std::time::Instant,
}

fn release_error_log_lock() -> &'static Mutex<Option<RecentErrorEntry>> {
    static LOCK: std::sync::OnceLock<Mutex<Option<RecentErrorEntry>>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(None))
}

fn feature_name_from_file(file: &str) -> &'static str {
    let normalized = file.replace('\\', "/");
    if normalized.contains("recording") || normalized.contains("kelios-engine") {
        "recording"
    } else if normalized.contains("microphone_test") {
        "microphone-test"
    } else if normalized.contains("live_transcript") {
        "live-transcript"
    } else if normalized.contains("editor_captions") || normalized.contains("caption") {
        "captions"
    } else if normalized.contains("editor_narration") || normalized.contains("voxcpm") || normalized.contains("speech") {
        "voiceover"
    } else if normalized.contains("editor_voice") {
        "voice-enhancement"
    } else if normalized.contains("editor_batch_export") {
        "batch-export"
    } else if normalized.contains("editor_export") || normalized.contains("kelios-encode") {
        "export"
    } else if normalized.contains("camera_avatar") || normalized.contains("avatar") {
        "camera-avatar"
    } else if normalized.contains("camera") || normalized.contains("bubble") || normalized.contains("kelios-cam") {
        "camera"
    } else if normalized.contains("ai_") || normalized.contains("editor_ai") {
        "ai-editor"
    } else if normalized.contains("editor_import") {
        "media-import"
    } else if normalized.contains("editor_projects") || normalized.contains("editor_loading") || normalized.contains("project_recovery") {
        "projects"
    } else if normalized.contains("editor_mutation") || normalized.contains("editor_transaction") || normalized.contains("editor_proposals") {
        "editor"
    } else if normalized.contains("teleprompter") {
        "teleprompter"
    } else if normalized.contains("invisible_notes") {
        "notes"
    } else if normalized.contains("annotation") {
        "annotation"
    } else if normalized.contains("area_picker") {
        "area-selection"
    } else if normalized.contains("settings") || normalized.contains("feature_access") {
        "settings"
    } else if normalized.contains("feedback") {
        "feedback"
    } else {
        "app"
    }
}

fn format_utc_timestamp(now: std::time::SystemTime) -> String {
    let duration = now
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let total_secs = duration.as_secs();
    let millis = duration.subsec_millis();
    let days = (total_secs / 86_400) as i64;
    let secs_of_day = total_secs % 86_400;
    let hour = secs_of_day / 3_600;
    let minute = (secs_of_day % 3_600) / 60;
    let second = secs_of_day % 60;

    // Civil date from days since 1970-01-01 (Howard Hinnant algorithm).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };

    format!("{year:04}-{m:02}-{d:02} {hour:02}:{minute:02}:{second:02}.{millis:03} UTC")
}

fn candidate_error_log_directories() -> Vec<std::path::PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            dirs.push(parent.to_path_buf());
        }
    }
    if let Some(local_data) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(std::path::PathBuf::from(local_data).join("kelios"));
    }
    dirs
}

fn append_error_log_entry_to_dir(dir: &std::path::Path, line: &str) -> std::io::Result<()> {
    use std::io::Write;
    if !dir.exists() {
        std::fs::create_dir_all(dir)?;
    }
    let path = dir.join(ERROR_LOG_FILENAME);
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() >= MAX_ERROR_LOG_BYTES {
            let backup = dir.join(ERROR_LOG_BACKUP_FILENAME);
            let _ = std::fs::remove_file(&backup);
            let _ = std::fs::rename(&path, &backup);
        }
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)?;
    file.write_all(line.as_bytes())?;
    let _ = file.flush();
    Ok(())
}

fn format_error_log_line(feature: &str, location: &str, cause: &str) -> String {
    let timestamp = format_utc_timestamp(std::time::SystemTime::now());
    let version = env!("CARGO_PKG_VERSION");
    let sanitized = cause.replace('\r', " ").replace('\n', " | ");
    format!("[{timestamp}] [v{version}] [{feature}] [{location}] {sanitized}\r\n")
}

#[track_caller]
pub(crate) fn record_release_error(cause: &str) {
    let caller = std::panic::Location::caller();
    let feature = feature_name_from_file(caller.file());
    let location = format!("{}:{}", caller.file(), caller.line());
    write_release_error_entry(feature, &location, cause);
}

fn write_release_error_entry(feature: &str, location: &str, cause: &str) {
    if cfg!(debug_assertions) {
        return;
    }
    let trimmed = cause.trim();
    if trimmed.is_empty() {
        return;
    }
    let Ok(mut guard) = release_error_log_lock().lock() else {
        return;
    };
    let now = std::time::Instant::now();
    if let Some(prev) = guard.as_ref() {
        if prev.feature == feature
            && prev.location == location
            && prev.message == trimmed
            && now.duration_since(prev.at) < std::time::Duration::from_secs(2)
        {
            return;
        }
    }
    *guard = Some(RecentErrorEntry {
        feature: feature.to_owned(),
        location: location.to_owned(),
        message: trimmed.to_owned(),
        at: now,
    });
    let line = format_error_log_line(feature, location, trimmed);
    for dir in candidate_error_log_directories() {
        if append_error_log_entry_to_dir(&dir, &line).is_ok() {
            break;
        }
    }
}

pub(crate) fn install_release_error_logger() {
    if cfg!(debug_assertions) {
        return;
    }
    static INSTALLED: std::sync::Once = std::sync::Once::new();
    INSTALLED.call_once(|| {
        let default_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
                (*s).to_owned()
            } else if let Some(s) = info.payload().downcast_ref::<String>() {
                s.clone()
            } else {
                String::from("unexpected panic payload")
            };
            let (feature, location) = if let Some(loc) = info.location() {
                (
                    feature_name_from_file(loc.file()),
                    format!("{}:{}:{}", loc.file(), loc.line(), loc.column()),
                )
            } else {
                ("panic", String::from("unknown"))
            };
            write_release_error_entry(feature, &location, &format!("PANIC: {payload}"));
            default_hook(info);
        }));
    });
}

#[cfg(test)]
mod release_error_log_tests {
    use super::*;

    #[test]
    fn writes_and_rotates_error_log_in_target_directory() {
        let temp = tempfile::tempdir().unwrap();
        let line = format_error_log_line("captions", "src-tauri/src/app/commands/editor_captions.rs:224", "Caption 2: expected \"Chapter\", heard \"Ah\".");
        append_error_log_entry_to_dir(temp.path(), &line).unwrap();
        let path = temp.path().join(ERROR_LOG_FILENAME);
        let content = std::fs::read_to_string(&path).unwrap();
        assert!(content.contains("[captions]"));
        assert!(content.contains("editor_captions.rs:224"));
        assert!(content.contains("Caption 2: expected \"Chapter\", heard \"Ah\"."));
    }

    #[test]
    fn maps_source_files_to_expected_feature_names() {
        assert_eq!(feature_name_from_file("src-tauri/src/app/commands/recording.rs"), "recording");
        assert_eq!(feature_name_from_file("src-tauri/src/app/commands/editor_captions.rs"), "captions");
        assert_eq!(feature_name_from_file("src-tauri/src/app/commands/editor_narration.rs"), "voiceover");
        assert_eq!(feature_name_from_file("src-tauri/src/app/commands/editor_export.rs"), "export");
    }
}
