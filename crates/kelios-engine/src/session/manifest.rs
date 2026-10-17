use super::*;

pub(crate) fn add_manifest_track(
    manifest: &mut ProjectManifest,
    kind: TrackKind,
    path: &std::path::Path,
    root: &std::path::Path,
) -> Result<()> {
    let relative = path.strip_prefix(root).with_context(|| {
        format!(
            "track asset {} is outside project directory {}",
            path.display(),
            root.display()
        )
    })?;
    manifest.add_recording_track(kind, relative.to_string_lossy().replace('\\', "/"));
    if matches!(kind, TrackKind::Microphone | TrackKind::SystemAudio) {
        match std::fs::File::open(path).and_then(|file| {
            let mut reader = std::io::BufReader::new(file);
            summarize_float_wav(&mut reader, DEFAULT_WAVEFORM_POINTS_PER_SECOND)
                .map_err(std::io::Error::other)
        }) {
            Ok(waveform) => manifest.set_track_waveform(kind, waveform),
            Err(error) => tracing::warn!(
                "could not generate {} waveform for {}: {error}",
                kind.display_name(),
                path.display()
            ),
        }
    }
    Ok(())
}

pub(crate) fn write_recording_manifest(
    root: &std::path::Path,
    manifest: &ProjectManifest,
) -> Result<()> {
    manifest
        .validate()
        .context("generated project is invalid")?;
    let temporary = root.join(format!("project.json.{}.tmp", std::process::id()));
    let mut file = std::fs::File::create(&temporary)?;
    std::io::Write::write_all(&mut file, &kelios_project::encode_manifest(manifest)?)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&temporary, root.join("project.json"))?;
    Ok(())
}
