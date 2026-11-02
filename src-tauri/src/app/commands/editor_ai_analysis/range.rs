use super::*;

pub(super) fn editor_analysis_mapping(
    project: &ProjectManifest,
    range: &EditorAnalysisRange,
) -> Result<(String, u64, u64), String> {
    let start = kelios_ai_contract::Ticks(range.start.clone()).value()?;
    let end = kelios_ai_contract::Ticks(range.end.clone()).value()?;
    if range.clip.len() > 256
        || range
            .transcript_id
            .as_ref()
            .is_some_and(|id| id.len() > 256)
        || range
            .transcription_model
            .as_ref()
            .is_some_and(|model| model.len() > 256)
    {
        return Err("analysis identifiers exceed limits".into());
    }
    let clip = project
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .find(|c| c.id == range.clip)
        .ok_or("analysis clip unavailable")?;
    if !matches!(
        range.modality.as_str(),
        "audio" | "frames" | "transcribe" | "transcript"
    ) || start >= end
        || start < clip.timeline_start_ticks
        || end
            > clip
                .timeline_start_ticks
                .saturating_add(clip.duration_ticks)
        || end > project.duration_ticks
    {
        return Err("analysis must stay inside one approved clip and timeline range".into());
    }
    let source_start = clip
        .source_start_ticks
        .checked_add(clip.source_offset_at(start - clip.timeline_start_ticks))
        .ok_or("analysis time overflow")?;
    let source_end = clip
        .source_start_ticks
        .checked_add(clip.source_offset_at(end - clip.timeline_start_ticks))
        .ok_or("analysis time overflow")?;
    if source_start >= source_end
        || source_end - source_start > u64::from(project.timebase.ticks_per_second) * 120
    {
        return Err("analysis source range exceeds 120 seconds or is empty".into());
    }
    let asset = project
        .assets
        .iter()
        .find(|a| a.id == clip.asset_id)
        .ok_or("analysis asset unavailable")?;
    if (asset.kind != AssetKind::Image && source_end > asset.duration_ticks)
        || !match range.modality.as_str() {
            "frames" => matches!(asset.kind, AssetKind::Video | AssetKind::Image),
            "audio" | "transcribe" | "transcript" => {
                matches!(asset.kind, AssetKind::Audio | AssetKind::Video)
            }
            _ => false,
        }
    {
        return Err("asset does not support the requested evidence range".into());
    }
    Ok((asset.id.clone(), source_start, source_end))
}

pub(super) fn editor_analysis_guard(
    state: &AppState,
    revision: &EditorRevision,
    cancel: &AtomicBool,
) -> Result<EditorSession, String> {
    if cancel.load(Ordering::Acquire)
        || !state.18.lock().unwrap().editor_active
        || recording_blocks_editor_actions(&state)
        || state
            .14
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|task| task.outcome.lock().unwrap().is_none())
    {
        return Err("local analysis canceled or editor is recording/exporting".into());
    }
    let session = state.10.lock().unwrap().clone().ok_or("editor closed")?;
    revision.require_current(&session.edit_revision)?;
    Ok(session)
}
