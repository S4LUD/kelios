use super::*;

fn editor_alias(alias: &str) -> Result<(), String> {
    if alias.is_empty()
        || alias.len() > 64
        || !alias
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err("invalid symbolic edit reference".into());
    }
    Ok(())
}

fn editor_resolve_ref(
    reference: &mut String,
    aliases: &BTreeMap<String, String>,
) -> Result<(), String> {
    if let Some(alias) = reference.strip_prefix('@') {
        *reference = aliases
            .get(alias)
            .ok_or("unknown symbolic edit reference")?
            .clone();
    }
    Ok(())
}

pub(super) fn compile_editor_steps(
    original: &ProjectManifest,
    steps: &[EditorBatchStep],
    id: &str,
    assets_folder: &str,
    render_text: impl Fn(&str) -> Result<Vec<u8>, String>,
    cancel: &AtomicBool,
) -> Result<(ProjectManifest, Vec<EditorStagedAsset>), String> {
    if steps.is_empty() || steps.len() > 100 {
        return Err("proposal must contain 1–100 steps".into());
    }
    let mut candidate = original.clone();
    let mut assets = Vec::new();
    let mut aliases = BTreeMap::new();
    // Ranges refer to the unchanged base timeline. Sort descending once, before
    // other edits, so ripple cuts cannot move a subsequent range's target.
    let mut ranges = Vec::new();
    for step in steps {
        if let EditorBatchStep::RemoveBaseRanges { ranges: selection } = step {
            ranges.extend(selection.iter().copied());
        }
    }
    if ranges.len() > 100 {
        return Err("too many removal ranges".into());
    }
    ranges.sort();
    if ranges
        .iter()
        .any(|&(a, b)| a >= b || b > original.duration_ticks)
        || ranges.windows(2).any(|pair| pair[0].1 > pair[1].0)
    {
        return Err("base removal ranges are invalid or overlap".into());
    }
    for &(start_ticks, end_ticks) in ranges.iter().rev() {
        if cancel.load(Ordering::Acquire) {
            return Err("edit preparation canceled".into());
        }
        candidate
            .apply_edit(EditOperation::DeleteRange {
                start_ticks,
                end_ticks,
            })
            .map_err(|e| e.to_string())?;
    }
    for (index, step) in steps.iter().enumerate() {
        if cancel.load(Ordering::Acquire) {
            return Err("edit preparation canceled".into());
        }
        match step {
            EditorBatchStep::RemoveBaseRanges { .. } => {}
            EditorBatchStep::Split {
                clip,
                timeline_ticks,
                right_alias,
            } => {
                editor_alias(right_alias)?;
                if aliases.contains_key(right_alias) {
                    return Err("duplicate symbolic reference".into());
                }
                let mut clip = clip.clone();
                editor_resolve_ref(&mut clip, &aliases)?;
                let track_index = candidate
                    .tracks
                    .iter()
                    .position(|t| t.clips.iter().any(|c| c.id == clip))
                    .ok_or("split clip unavailable")?;
                let before: std::collections::HashSet<_> = candidate.tracks[track_index]
                    .clips
                    .iter()
                    .map(|c| c.id.clone())
                    .collect();
                candidate
                    .apply_edit(EditOperation::Split {
                        clip_id: clip,
                        timeline_ticks: *timeline_ticks,
                    })
                    .map_err(|e| e.to_string())?;
                let right = candidate.tracks[track_index]
                    .clips
                    .iter()
                    .find(|c| !before.contains(&c.id))
                    .ok_or("split did not produce a right clip")?;
                aliases.insert(right_alias.clone(), right.id.clone());
            }
            EditorBatchStep::Text {
                text,
                timeline_ticks,
                alias,
                replace_clip,
            } => {
                editor_alias(alias)?;
                if aliases.contains_key(alias)
                    || text.trim().is_empty()
                    || text.chars().count() > 80
                    || text.chars().any(char::is_control)
                {
                    return Err("text or alias is invalid".into());
                }
                let bytes = render_text(&text_element_svg(text)?)?;
                let relative_path = format!("{assets_folder}/ai-{id}-{index}.png");
                editor_safe_relative(&relative_path)?;
                let asset_id = format!("asset-ai-{id}-{index}");
                let mut replacement = replace_clip.clone();
                if let Some(reference) = &mut replacement {
                    editor_resolve_ref(reference, &aliases)?;
                }
                let duration_ticks = if let Some(reference) = &replacement {
                    let old = candidate
                        .tracks
                        .iter()
                        .filter(|t| t.kind == TrackKind::Stickers)
                        .flat_map(|t| &t.clips)
                        .find(|c| &c.id == reference)
                        .and_then(|c| candidate.assets.iter().find(|a| a.id == c.asset_id))
                        .filter(|a| {
                            a.generated
                                && a.display_name
                                    .as_ref()
                                    .is_some_and(|n| n.starts_with("Text: "))
                        })
                        .ok_or("selected clip is not editable generated text")?;
                    old.duration_ticks
                } else {
                    candidate.duration_ticks
                };
                candidate.assets.push(ProjectAsset {
                    id: asset_id.clone(),
                    kind: AssetKind::Image,
                    display_name: Some(format!("Text: {}", text.trim())),
                    generated: true,
                    is_element: true,
                    relative_path: relative_path.clone(),
                    duration_ticks,
                    waveform: None,
                });
                if let Some(reference) = replacement {
                    let clip = candidate
                        .tracks
                        .iter_mut()
                        .flat_map(|t| &mut t.clips)
                        .find(|c| c.id == reference)
                        .ok_or("text clip unavailable")?;
                    clip.asset_id = asset_id;
                    aliases.insert(alias.clone(), reference);
                } else {
                    let before: std::collections::HashSet<_> = candidate
                        .tracks
                        .iter()
                        .flat_map(|t| &t.clips)
                        .map(|c| c.id.clone())
                        .collect();
                    candidate
                        .apply_edit(EditOperation::AddAssetToTimeline {
                            asset_id,
                            timeline_start_ticks: *timeline_ticks,
                            as_element: true,
                        })
                        .map_err(|e| e.to_string())?;
                    let placed = candidate
                        .tracks
                        .iter()
                        .flat_map(|t| &t.clips)
                        .find(|c| !before.contains(&c.id))
                        .ok_or("text did not create a timeline clip")?;
                    aliases.insert(alias.clone(), placed.id.clone());
                }
                assets.push(EditorStagedAsset {
                    relative_path,
                    bytes,
                });
            }
            EditorBatchStep::Shape {
                shape_kind,
                timeline_ticks,
                alias,
            } => {
                editor_alias(alias)?;
                if aliases.contains_key(alias) {
                    return Err("duplicate symbolic reference".into());
                }
                let (name, svg) =
                    editor_element_definition(shape_kind).ok_or("unsupported shape")?;
                let bytes = render_text(svg)?;
                let relative_path = format!("{assets_folder}/ai-{id}-{index}.png");
                editor_safe_relative(&relative_path)?;
                let asset_id = format!("asset-ai-{id}-{index}");
                candidate.assets.push(ProjectAsset {
                    id: asset_id.clone(),
                    kind: AssetKind::Image,
                    display_name: Some(name.into()),
                    generated: true,
                    is_element: true,
                    relative_path: relative_path.clone(),
                    duration_ticks: 5 * u64::from(candidate.timebase.ticks_per_second),
                    waveform: None,
                });
                let before: std::collections::HashSet<_> = candidate
                    .tracks
                    .iter()
                    .flat_map(|t| &t.clips)
                    .map(|c| c.id.clone())
                    .collect();
                candidate
                    .apply_edit(EditOperation::AddAssetToTimeline {
                        asset_id,
                        timeline_start_ticks: *timeline_ticks,
                        as_element: true,
                    })
                    .map_err(|e| e.to_string())?;
                let placed = candidate
                    .tracks
                    .iter()
                    .flat_map(|t| &t.clips)
                    .find(|c| !before.contains(&c.id))
                    .ok_or("shape did not produce a clip")?;
                aliases.insert(alias.clone(), placed.id.clone());
                assets.push(EditorStagedAsset {
                    relative_path,
                    bytes,
                });
            }
            EditorBatchStep::Edit { operation } => {
                let mut operation = operation.clone();
                if matches!(operation, EditOperation::SetClipSpeed { .. }) {
                    return Err("single-clip speed is unavailable in proposals".into());
                }
                match &mut operation {
                    EditOperation::TrimStart { clip_id, .. }
                    | EditOperation::TrimEnd { clip_id, .. }
                    | EditOperation::Split { clip_id, .. }
                    | EditOperation::Move { clip_id, .. }
                    | EditOperation::MoveElementToTrack { clip_id, .. }
                    | EditOperation::DuplicateElement { clip_id }
                    | EditOperation::DuplicateAudio { clip_id }
                    | EditOperation::DuplicateVideo { clip_id }
                    | EditOperation::MoveAudioToTrack { clip_id, .. }
                    | EditOperation::TrimAudioToVideoEnd { clip_id }
                    | EditOperation::DeleteClip { clip_id }
                    | EditOperation::SetCrop { clip_id, .. }
                    | EditOperation::SetVisual { clip_id, .. }
                    | EditOperation::PatchCameraLayout { clip_id, .. }
                    | EditOperation::SetAudio { clip_id, .. }
                    | EditOperation::SetAudioFades { clip_id, .. }
                    | EditOperation::PatchAudioFades { clip_id, .. }
                    | EditOperation::SetElementVisual { clip_id, .. }
                    | EditOperation::PatchElementVisual { clip_id, .. } => {
                        editor_resolve_ref(clip_id, &aliases)?
                    }
                    _ => {}
                }
                candidate.apply_edit(operation).map_err(|e| e.to_string())?;
            }
        }
    }
    candidate.validate().map_err(|e| e.to_string())?;
    if cancel.load(Ordering::Acquire) {
        return Err("edit preparation canceled".into());
    }
    if serde_json::to_vec(&candidate)
        .map_err(|e| e.to_string())?
        .len()
        > MAX_EDITOR_MANIFEST_BYTES as usize
        || assets.iter().map(|a| a.bytes.len()).sum::<usize>() > MAX_TRANSACTION_PAYLOAD
    {
        return Err("candidate exceeds project/resource limits".into());
    }
    Ok((candidate, assets))
}

pub(super) fn editor_changed_fields(
    before: &ProjectManifest,
    after: &ProjectManifest,
) -> Result<Vec<String>, String> {
    let before = serde_json::to_value(before).map_err(|e| e.to_string())?;
    let after = serde_json::to_value(after).map_err(|e| e.to_string())?;
    Ok(after
        .as_object()
        .ok_or("invalid candidate")?
        .iter()
        .filter(|(key, value)| before.get(*key) != Some(*value))
        .map(|(key, _)| key.clone())
        .collect())
}
