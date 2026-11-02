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
            EditorBatchStep::CaptionMediaAlignment {settings} => {
                candidate=kelios_ai_contract::align_media_to_caption(&candidate,settings)?;
            }
            EditorBatchStep::CaptionWordSync {track,words} => {
                candidate.sync_caption_words(track,words)?;
            }
            EditorBatchStep::StylePreset {preset} => {
                candidate=preset.preview(&candidate)?;
            }
            EditorBatchStep::DesignedElement {settings:a} => {
                editor_alias(&a.alias.0)?;
                if aliases.contains_key(&a.alias.0){return Err("duplicate symbolic reference".into());}
                let mut target=a.clip.as_ref().map(|id|id.0.clone());
                if let Some(id)=&mut target {editor_resolve_ref(id,&aliases)?;}
                let old=target.as_ref().map(|id|candidate.tracks.iter().filter(|t|t.kind==TrackKind::Stickers).flat_map(|t|&t.clips).find(|c|&c.id==id).cloned().ok_or("editable text/shape clip unavailable")).transpose()?;
                let mut design=old.as_ref().and_then(|c|candidate.element_designs.get(&c.asset_id)).cloned()
                    .unwrap_or(kelios_project::ElementDesign {kind:a.kind.clone().unwrap_or_else(||"text".into()),text:None,font_family:"Arial".into(),text_size_percent:100,text_style:Default::default(),bounds:None});
                if old.is_none()&&a.kind.is_none(){return Err("new element design requires kind".into());}
                if old.is_some()&&!candidate.element_designs.contains_key(&old.as_ref().unwrap().asset_id)&&a.text.is_none(){return Err("legacy element has no editable design; supply its text explicitly".into());}
                if let Some(v)=&a.kind {design.kind=v.clone();}
                if let Some(v)=&a.text {design.text=Some(v.clone());}
                if let Some(v)=&a.font_family {design.font_family=v.clone();}
                if let Some(v)=a.text_size_percent {design.text_size_percent=v;}
                let style=&mut design.text_style;
                if let Some(v)=a.font_size {style.font_size=v;}
                if let Some(v)=&a.weight {style.weight=v.parse().map_err(|_|"invalid font weight")?;}
                if let Some(v)=a.italic {style.italic=v;}
                if let Some(v)=&a.alignment {style.alignment=v.clone();}
                if let Some(v)=&a.vertical_alignment {style.vertical_alignment=v.clone();}
                if let Some(v)=a.line_height_percent {style.line_height_percent=v;}
                if let Some(v)=a.letter_spacing {style.letter_spacing=v;}
                if let Some(v)=a.color_rgb {style.color_rgb=v;}
                if let Some(v)=&a.effect {style.effect=v.clone();}
                if !style.is_valid(){return Err("invalid typography settings".into());}
                let fonts=kelios_encode::system_font_families();
                design.font_family=fonts.into_iter().find(|font|font.eq_ignore_ascii_case(&design.font_family)).ok_or("font is not installed; choose a system font")?;
                let text=design.text.as_deref().unwrap_or("");
                let svg=if design.kind=="text" {styled_text_element_svg(text,&design.font_family,&design.text_style)?}
                    else {shape_text_svg_sized(&design.kind,text,&design.font_family,design.text_size_percent)?};
                let bytes=render_text(&svg)?;
                let relative_path=format!("{assets_folder}/ai-{id}-{index}.png");
                editor_safe_relative(&relative_path)?;
                let asset_id=format!("asset-ai-{id}-{index}");
                candidate.assets.push(ProjectAsset {id:asset_id.clone(),kind:AssetKind::Image,display_name:Some(if design.kind=="text"{"Text".into()}else{design.kind.clone()}),generated:true,is_element:true,relative_path:relative_path.clone(),duration_ticks:old.as_ref().map_or(5*u64::from(candidate.timebase.ticks_per_second),|c|c.duration_ticks),waveform:None});
                candidate.element_designs.insert(asset_id.clone(),design);
                let clip_id=if let Some(old)=old {
                    let clip=candidate.tracks.iter_mut().flat_map(|t|&mut t.clips).find(|c|c.id==old.id).ok_or("element disappeared")?;
                    clip.asset_id=asset_id;clip.source_start_ticks=0;clip.id.clone()
                } else {
                    let before:std::collections::HashSet<_>=candidate.tracks.iter().flat_map(|t|&t.clips).map(|c|c.id.clone()).collect();
                    candidate.apply_edit(EditOperation::AddAssetToTimeline {asset_id,timeline_start_ticks:a.at.value()?,as_element:true}).map_err(|e|e.to_string())?;
                    candidate.tracks.iter().flat_map(|t|&t.clips).find(|c|!before.contains(&c.id)).ok_or("element was not placed")?.id.clone()
                };
                aliases.insert(a.alias.0.clone(),clip_id);
                assets.push(EditorStagedAsset {relative_path,bytes});
            }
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
                candidate.element_designs.insert(asset_id.clone(),kelios_project::ElementDesign {kind:"text".into(),text:Some(text.clone()),font_family:"Arial".into(),text_size_percent:100,text_style:Default::default(),bounds:None});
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
                if shape_kind!="blur" {candidate.element_designs.insert(asset_id.clone(),kelios_project::ElementDesign {kind:shape_kind.clone(),text:None,font_family:"Arial".into(),text_size_percent:100,text_style:Default::default(),bounds:None});}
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
                let placed_id=placed.id.clone();
                if shape_kind=="blur" {
                    candidate.apply_edit(EditOperation::PatchElementVisual {clip_id:placed_id.clone(),patch:kelios_project::ElementVisualPatch {
                        scale_milli:Some(300),region_blur:Some(kelios_project::RegionBlur {height_milli:200,strength_percent:60}),..Default::default()
                    }}).map_err(|e|e.to_string())?;
                }
                aliases.insert(alias.clone(), placed_id);
                assets.push(EditorStagedAsset {
                    relative_path,
                    bytes,
                });
            }
            EditorBatchStep::Edit { operation } => {
                let mut operation = operation.clone();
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
                    | EditOperation::SetClipSpeed { clip_id, .. }
                    | EditOperation::SetTransition { clip_id, .. }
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
                    EditOperation::LinkClips {ids}|EditOperation::UnlinkClips {ids}|EditOperation::DeleteSelection {ids}|EditOperation::TransformSelection {ids,..} => {
                        for id in ids {editor_resolve_ref(id,&aliases)?;}
                    }
                    EditOperation::SetScopedVideoAdjustment {scope,..}|EditOperation::SetScopedVideoAdjustments {scope,..}|EditOperation::ResetScopedVideoAdjustments {scope} => {
                        if let kelios_project::VideoFilterScope::Clip {clip_id,..}=scope {editor_resolve_ref(clip_id,&aliases)?;}
                    }
                    EditOperation::SetTransitions {scope:kelios_project::TransitionEditScope::Cut {from_clip_id,to_clip_id,..},..}=>{
                        editor_resolve_ref(from_clip_id,&aliases)?;editor_resolve_ref(to_clip_id,&aliases)?;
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
