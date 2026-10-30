use super::*;
use std::io::Write;
pub(super) fn directory(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|path| path.join("transcripts"))
        .map_err(|_| "Transcript storage is unavailable.".into())
}
pub(super) fn save(root: &Path, document: &Document) -> Result<(), String> {
    if uuid::Uuid::parse_str(&document.id).is_err() {
        return Err("Invalid transcript identifier.".into());
    }
    std::fs::create_dir_all(root).map_err(|_| "Could not create transcript storage.")?;
    let mut file = tempfile::NamedTempFile::new_in(root)
        .map_err(|_| "Could not prepare transcript autosave.")?;
    serde_json::to_writer(file.as_file_mut(), document)
        .map_err(|_| "Could not write the transcript.")?;
    file.flush()
        .and_then(|_| file.as_file().sync_all())
        .map_err(|_| "Could not flush transcript autosave.")?;
    file.persist(root.join(format!("{}.json", document.id)))
        .map_err(|_| "Could not finish transcript autosave.")?;
    Ok(())
}
pub(super) fn load(root: &Path, id: &str) -> Result<Document, String> {
    if uuid::Uuid::parse_str(id).is_err() {
        return Err("Invalid transcript identifier.".into());
    }
    let path = root.join(format!("{id}.json"));
    if std::fs::metadata(&path)
        .map_err(|_| "The saved transcript is unavailable.")?
        .len()
        > 16 * 1024 * 1024
    {
        return Err("The saved transcript exceeds the supported document size.".into());
    }
    let bytes = std::fs::read(path).map_err(|_| "Could not read the saved transcript.")?;
    let document: Document = serde_json::from_slice(&bytes)
        .map_err(|_| "The saved transcript is damaged. Your other transcripts are unchanged.")?;
    if document.version != 1
        || document.id != id
        || document.segments.len() > 50_000
        || document.segments.iter().enumerate().any(|(i, s)| {
            s.id != i as u64
                || s.start_ms >= s.end_ms
                || s.text.len() > 32_000
                || !matches!(s.source.as_str(), "microphone" | "system")
        })
    {
        return Err("Invalid saved transcript.".into());
    }
    Ok(document)
}
#[derive(Serialize)]
pub(crate) struct Summary {
    id: String,
    created_ms: u64,
    segments: usize,
}
pub(super) fn list(root: &Path) -> Vec<Summary> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut entries = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|e| e == "json"))
        .map(|entry| {
            (
                entry.metadata().and_then(|m| m.modified()).ok(),
                entry.path(),
            )
        })
        .collect::<Vec<_>>();
    entries.sort_by(|a, b| b.0.cmp(&a.0));
    entries
        .into_iter()
        .take(200)
        .filter_map(|(_, path)| load(root, path.file_stem()?.to_str()?).ok())
        .map(|doc| Summary {
            id: doc.id,
            created_ms: doc.created_ms,
            segments: doc.segments.len(),
        })
        .collect()
}
pub(super) fn newest(root: &Path) -> Option<Document> {
    let summary = list(root).into_iter().next()?;
    load(root, &summary.id).ok()
}
pub(super) fn time(ms: u64, subtitle: bool) -> String {
    if subtitle {
        format!(
            "{:02}:{:02}:{:02},{:03}",
            ms / 3_600_000,
            (ms / 60_000) % 60,
            (ms / 1000) % 60,
            ms % 1000
        )
    } else {
        format!(
            "{:02}:{:02}:{:02}",
            ms / 3_600_000,
            (ms / 60_000) % 60,
            (ms / 1000) % 60
        )
    }
}
pub(super) fn export(document: &Document, format: &str) -> Result<String, String> {
    let mut segments = document.segments.iter().collect::<Vec<_>>();
    segments.sort_by_key(|s| (s.start_ms, s.id));
    let mut output = String::new();
    for (index, segment) in segments.into_iter().enumerate() {
        let source = if segment.source == "microphone" {
            "Microphone"
        } else {
            "Meeting audio"
        };
        if format == "txt" {
            output.push_str(&format!(
                "[{}] {source}: {}\n\n",
                time(segment.start_ms, false),
                segment.text
            ));
        } else if format == "srt" {
            output.push_str(&format!(
                "{}\n{} --> {}\n{source}: {}\n\n",
                index + 1,
                time(segment.start_ms, true),
                time(segment.end_ms, true),
                segment.text.replace(['\r', '\n'], " ")
            ));
        } else {
            return Err("Choose TXT or SRT export.".into());
        }
    }
    Ok(output)
}
