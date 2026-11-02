use super::*;

pub enum CreatorAction {
    RemoveCleanup(CleanupSelection),
    ApplyStyle(StylePresetId),
    SaveStyle(StylePresetSave),
    DeleteStyle(StylePresetId),
}

pub enum Instruction {
    CaptionMediaAlignment(CaptionMediaAlignment),
    Creator(CreatorAction),
    DesignedElement(ElementDesignEdit),
    Edit(EditOperation),
    Split {
        clip: String,
        at: u64,
        alias: String,
    },
    Text {
        text: String,
        at: u64,
        alias: String,
        replace_clip: Option<String>,
    },
    Shape {
        kind: String,
        at: u64,
        alias: String,
    },
    RemoveRanges(Vec<(u64, u64)>),
}

fn enum_value<T: serde::de::DeserializeOwned>(value: &str) -> Result<T, String> {
    serde_json::from_value(json!(value)).map_err(|_| "unsupported enum value".into())
}
pub fn instruction(call: ValidatedCall) -> Result<Instruction, String> {
    use ValidatedCall::*;
    let operation = match call {
        AlignCaptionMedia(args)=>return Ok(Instruction::CaptionMediaAlignment(args)),
        CleanupRemove(args)=>return Ok(Instruction::Creator(CreatorAction::RemoveCleanup(args))),
        StyleApply(args)=>return Ok(Instruction::Creator(CreatorAction::ApplyStyle(args))),
        StyleSave(args)=>return Ok(Instruction::Creator(CreatorAction::SaveStyle(args))),
        StyleDelete(args)=>return Ok(Instruction::Creator(CreatorAction::DeleteStyle(args))),
        Design(a)=>return Ok(Instruction::DesignedElement(a)),
        SetZoom(a) => EditOperation::SetZoomOverride {
            zoom: ZoomOverride {
                id: a.id.0,
                start_ticks: a.start.value()?,
                end_ticks: a.end.value()?,
                enter_ticks: a.enter.value()?,
                exit_ticks: a.exit.value()?,
                scale_milli: a.scale_milli,
                focus_x: a.focus_x,
                focus_y: a.focus_y,
            },
        },
        RemoveZoom(a) => EditOperation::RemoveZoomOverride { id: a.id.0 },
        Camera(a) => {
            if a.mask.is_none() && a.composition.is_none() {
                return Err("empty camera patch".into());
            }
            EditOperation::PatchCameraLayout {
                clip_id: a.clip.0,
                mask: a.mask.map(|v| enum_value(&v)).transpose()?,
                composition: a.composition.map(|v| CompositionRect {
                    x_milli: v.x_milli,
                    y_milli: v.y_milli,
                    width_milli: v.width_milli,
                    height_milli: v.height_milli,
                }),
            }
        }
        SetDrawing(a) => EditOperation::SetDrawingDocument {
            asset_id: a.asset.0,
            document: AnnotationDocument {
                version: 1,
                snapshots: a
                    .snapshots
                    .into_iter()
                    .map(|s| {
                        Ok(AnnotationSnapshot {
                            at_ticks: s.at.value()?,
                            view_box: AnnotationViewBox {
                                x: s.view_box.x,
                                y: s.view_box.y,
                                width: s.view_box.width,
                                height: s.view_box.height,
                            },
                            strokes: s
                                .strokes
                                .into_iter()
                                .map(|v| {
                                    Ok(AnnotationStroke {
                                        id: v.id.value()?,
                                        tool: enum_value(&v.tool)?,
                                        color: v.color,
                                        width_milli: v.width_milli,
                                        points: v
                                            .points
                                            .into_iter()
                                            .map(|p| AnnotationPoint { x: p.x, y: p.y })
                                            .collect(),
                                    })
                                })
                                .collect::<Result<Vec<_>, String>>()?,
                        })
                    })
                    .collect::<Result<Vec<_>, String>>()?,
            },
        },
        ResetDrawing(a) => EditOperation::ResetDrawingDocument {
            asset_id: a.asset.0,
        },
        SetAdjustment(a) => {
            if a.value < a.property.0.minimum() {
                return Err("property value is outside its range".into());
            }
            EditOperation::SetVideoAdjustment {
                property: a.property.0,
                value: a.value,
            }
        }
        ResetAdjustments(_) => EditOperation::ResetVideoAdjustments,
        TrimStart(a) => EditOperation::TrimStart {
            clip_id: a.clip.0,
            delta_ticks: i64::try_from(a.removed.value()?).map_err(|_| "trim overflow")?,
        },
        TrimEnd(a) => EditOperation::TrimEnd {
            clip_id: a.clip.0,
            delta_ticks: i64::try_from(a.removed.value()?).map_err(|_| "trim overflow")?,
        },
        SplitClip(a) => {
            return Ok(Instruction::Split {
                clip: a.clip.0,
                at: a.at.value()?,
                alias: a.right_alias.0,
            });
        }
        Move(a) => EditOperation::Move {
            clip_id: a.clip.0,
            delta_ticks: a.delta_ticks,
        },
        Delete(a) => EditOperation::DeleteClip { clip_id: a.clip.0 },
        RemoveRanges(a) => {
            let ranges: Result<Vec<_>, String> = a
                .ranges
                .into_iter()
                .map(|r| Ok((r.start.value()?, r.end.value()?)))
                .collect();
            return Ok(Instruction::RemoveRanges(ranges?));
        }
        Speed(a) => {
            if !SPEEDS.contains(&a.speed_milli) {
                return Err("unsupported whole-track speed".into());
            }
            EditOperation::SetTrackSpeed {
                track_id: a.track.0,
                speed_milli: a.speed_milli,
            }
        }
        SetCanvas(a) => {
            if a.aspect.is_none() && a.background_rgb.is_none() && a.padding_percent.is_none() {
                return Err("empty Canvas patch".into());
            }
            EditOperation::PatchOutputCanvas {
                aspect: a.aspect.map(|v| enum_value(&v)).transpose()?,
                background_rgb: a.background_rgb,
                padding_percent: a.padding_percent,
            }
        }
        AudioGain(a) => EditOperation::SetAudio {
            clip_id: a.clip.0,
            gain_milli: a.gain_milli,
            muted: a.muted,
        },
        AudioFades(a) => {
            if a.fade_in.is_none() && a.fade_out.is_none() {
                return Err("empty audio fade patch".into());
            }
            EditOperation::PatchAudioFades {
                clip_id: a.clip.0,
                fade_in_ticks: a.fade_in.map(|v| v.value()).transpose()?,
                fade_out_ticks: a.fade_out.map(|v| v.value()).transpose()?,
            }
        }
        MuteTrack(a) => EditOperation::SetTrackMuted {
            track_id: a.track.0,
            muted: a.muted,
        },
        Place(a) => EditOperation::AddAssetToTimeline {
            asset_id: a.asset.0,
            timeline_start_ticks: a.at.value()?,
            as_element: a.as_element,
        },
        Append(a) => EditOperation::AppendAssetToVideoTrack {
            asset_id: a.asset.0,
        },
        AddText(a) => {
            return Ok(Instruction::Text {
                text: a.text,
                at: a.at.value()?,
                alias: a.alias.0,
                replace_clip: a.replace_clip.map(|v| v.0),
            });
        }
        AddShape(a) => {
            return Ok(Instruction::Shape {
                kind: a.kind,
                at: a.at.value()?,
                alias: a.alias.0,
            });
        }
        Element(a) => {
            let patch = ElementVisualPatch {
                position_x_milli: a.x_milli,
                position_y_milli: a.y_milli,
                scale_milli: a.scale_milli,
                opacity_milli: a.opacity_milli,
                rotation_milli_degrees: a.rotation_milli_degrees,
                entrance_animation: a.entrance.map(|v| enum_value(&v)).transpose()?,
                exit_animation: a.exit.map(|v| enum_value(&v)).transpose()?,
                animation_duration_ticks: a.animation_duration.map(|v| v.value()).transpose()?,
                region_blur: None,
            };
            if patch == ElementVisualPatch::default() {
                return Err("empty element patch".into());
            }
            EditOperation::PatchElementVisual {
                clip_id: a.clip.0,
                patch,
            }
        }
        AddCaption(a) => EditOperation::AddCaption {
            start_ticks: a.start.value()?,
            end_ticks: a.end.value()?,
            text: a.text,
        },
        RemoveCaption(a) => EditOperation::RemoveCaption {
            segment_id: a.segment.0,
        },
        CorrectCaption(a) => EditOperation::SetTranscriptSegmentText {
            transcript_id: a.transcript.0,
            segment_id: a.segment.0,
            text: a.text,
        },
        CorrectWord(a) => EditOperation::SetTranscriptWordText {
            transcript_id: a.transcript.0,
            word_id: a.word.0,
            text: a.text,
        },
        RemoveWords(a) => EditOperation::DeleteTranscriptWords {
            transcript_id: a.transcript.0,
            word_ids: a.words.into_iter().map(|v| v.0).collect(),
        },
        EnableCaptions(a) => EditOperation::SetCaptionsEnabled { enabled: a.enabled },
        CaptionStyle(a) => EditOperation::SetCaptionStyle {
            style: enum_value(&a.style)?,
        },
        other => editing_operations::operation(other)?,
    };
    Ok(Instruction::Edit(operation))
}
