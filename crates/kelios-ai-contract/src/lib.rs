//! Closed editor tools: schemas, local validation, redacted reads and intentions.
//! No HTTP, credentials, filesystem access, Apply or source deletion exists here.
use kelios_project::*;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema, schema_for};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{borrow::Cow, sync::OnceLock};

pub const CAPABILITY_VERSION: u32 = 2;
pub const MAX_CALL_BYTES: usize = 64 * 1024;
pub const MAX_RESPONSE_BYTES: usize = 64 * 1024;
const SPEEDS: [u16; 5] = [250, 500, 1000, 2000, 3000];

fn restrict_adjustment(schema: &mut Schema) {
    let nonnegative: Vec<_> = VideoAdjustmentProperty::ALL
        .iter()
        .filter(|(p, _)| p.minimum() == 0)
        .map(|(p, _)| serde_json::to_value(p).unwrap())
        .collect();
    schema.insert("allOf".into(), json!([{"if":{"properties":{"property":{"enum":nonnegative}},"required":["property"]},"then":{"properties":{"value":{"minimum":0}}}}]));
}
fn restrict_speed(schema: &mut Schema) {
    schema
        .as_object_mut()
        .unwrap()
        .get_mut("properties")
        .unwrap()["speed_milli"]["enum"] = json!(SPEEDS);
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(transparent)]
pub struct Ticks(pub String);
impl Ticks {
    pub fn value(&self) -> Result<u64, String> {
        let value = self
            .0
            .parse::<u64>()
            .map_err(|_| "invalid decimal tick value")?;
        if value.to_string() != self.0 {
            return Err("ticks must be a canonical unsigned decimal string".into());
        }
        Ok(value)
    }
}
impl JsonSchema for Ticks {
    fn schema_name() -> Cow<'static, str> {
        "Ticks".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"type":"string","pattern":"^(0|[1-9][0-9]{0,19})$","maxLength":20})
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(transparent)]
pub struct Entity(pub String);
impl JsonSchema for Entity {
    fn schema_name() -> Cow<'static, str> {
        "Entity".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"type":"string","minLength":1,"maxLength":128})
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(transparent)]
pub struct Effect(pub VideoAdjustmentProperty);
impl JsonSchema for Effect {
    fn schema_name() -> Cow<'static, str> {
        "Effect".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        let names: Vec<_> = VideoAdjustmentProperty::ALL
            .iter()
            .map(|(p, _)| serde_json::to_value(p).unwrap())
            .collect();
        json_schema!({"type":"string","enum":names})
    }
}

macro_rules! args {
    ($name:ident { $($(#[$attribute:meta])* $field:ident : $kind:ty),* $(,)? }) => {
        #[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
        #[serde(deny_unknown_fields)]
        pub struct $name { $($(#[$attribute])* pub $field: $kind),* }
    };
}
args!(Empty {});
args!(ToolSelection {#[schemars(length(min=1,max=8))] names: Vec<Entity>});
args!(Page {
    #[schemars(range(max = 100000))]
    offset: usize,
    #[schemars(range(min = 1, max = 50))]
    limit: usize
});
args!(TranscriptPage {
    transcript: Entity,
    start: Ticks,
    end: Ticks,
    #[schemars(range(max = 1000000))]
    offset: usize,
    #[schemars(range(min = 1, max = 50))]
    limit: usize
});
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(transform=restrict_adjustment)]
pub struct Adjustment {
    pub property: Effect,
    #[schemars(range(min=-100,max=100))]
    pub value: i16,
}
args!(Clip { clip: Entity });
args!(ZoomEdit {
    id: Entity,
    start: Ticks,
    end: Ticks,
    enter: Ticks,
    exit: Ticks,
    #[schemars(range(min = 1000, max = 4000))]
    scale_milli: u16,
    #[schemars(range(max = 10000))]
    focus_x: u16,
    #[schemars(range(max = 10000))]
    focus_y: u16
});
args!(ZoomId { id: Entity });
args!(CameraRect {
    #[schemars(range(max = 1000))]
    x_milli: u16,
    #[schemars(range(max = 1000))]
    y_milli: u16,
    #[schemars(range(min = 1, max = 1000))]
    width_milli: u16,
    #[schemars(range(min = 1, max = 1000))]
    height_milli: u16
});
args!(CameraPatch {clip: Entity, #[schemars(regex(pattern="^(none|circle)$"))] mask: Option<String>, composition: Option<CameraRect>});
args!(DrawingPoint {
    #[schemars(range(max = 10000))]
    x: u16,
    #[schemars(range(max = 10000))]
    y: u16
});
args!(DrawingViewBox {
    #[schemars(range(max = 10000))]
    x: u16,
    #[schemars(range(max = 10000))]
    y: u16,
    #[schemars(range(min = 1, max = 10000))]
    width: u16,
    #[schemars(range(min = 1, max = 10000))]
    height: u16
});
args!(DrawingStroke {
    id: Ticks,
    #[schemars(regex(pattern="^(pen|highlighter|line|arrow|rectangle|ellipse)$"))] tool: String,
    color: [u8;4],
    #[schemars(range(min=1,max=1000))] width_milli: u16,
    #[schemars(length(min=1,max=4096))] points: Vec<DrawingPoint>
});
args!(DrawingSnapshot {at: Ticks, view_box: DrawingViewBox, #[schemars(length(max=256))] strokes: Vec<DrawingStroke>});
args!(DrawingDocument {asset: Entity, #[schemars(length(max=1024))] snapshots: Vec<DrawingSnapshot>});
args!(DrawingRead {
    asset: Entity,
    #[schemars(range(max = 100000))]
    offset: usize,
    #[schemars(range(min = 1, max = 50))]
    limit: usize
});
args!(Trim {
    clip: Entity,
    removed: Ticks
});
args!(Split {
    clip: Entity,
    at: Ticks,
    right_alias: Entity
});
args!(MoveClip {
    clip: Entity,
    #[schemars(range(min=-9007199254740991i64,max=9007199254740991i64))]
    delta_ticks: i64
});
args!(TrackMute {
    track: Entity,
    muted: bool
});
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(transform=restrict_speed)]
pub struct TrackSpeed {
    pub track: Entity,
    #[schemars(range(min = 250, max = 3000))]
    pub speed_milli: u16,
}
args!(Canvas { #[schemars(regex(pattern="^(source|wide|square|portrait)$"))] aspect: Option<String>, #[schemars(range(max=16777215))] background_rgb: Option<u32>, #[schemars(range(max=20))] padding_percent: Option<u8> });
args!(Gain {
    clip: Entity,
    #[schemars(range(max = 2000))]
    gain_milli: u16,
    muted: bool
});
args!(Fades { clip: Entity, fade_in: Option<Ticks>, fade_out: Option<Ticks> });
args!(Range {
    start: Ticks,
    end: Ticks
});
args!(RemoveRanges { #[schemars(length(min=1,max=100))] ranges: Vec<Range> });
args!(Placement {
    asset: Entity,
    at: Ticks,
    as_element: bool
});
args!(Asset { asset: Entity });
args!(Text { #[schemars(length(min=1,max=80))] text: String, at: Ticks, alias: Entity, replace_clip: Option<Entity> });
args!(Shape {
    #[schemars(regex(pattern = "^(rectangle|circle|arrow|star|callout)$"))]
    kind: String,
    at: Ticks,
    alias: Entity
});
args!(ElementPatch {
    clip: Entity,
    #[schemars(range(min=-100000,max=100000))] x_milli: Option<i32>,
    #[schemars(range(min=-100000,max=100000))] y_milli: Option<i32>,
    #[schemars(range(min=100,max=10000))] scale_milli: Option<u16>,
    #[schemars(range(max=1000))] opacity_milli: Option<u16>,
    #[schemars(range(min=-360000,max=360000))] rotation_milli_degrees: Option<i32>,
    #[schemars(regex(pattern="^(none|fade|scale|slide_up)$"))] entrance: Option<String>,
    #[schemars(regex(pattern="^(none|fade|scale|slide_up)$"))] exit: Option<String>,
    animation_duration: Option<Ticks>
});
args!(Caption {
    start: Ticks,
    end: Ticks,
    #[schemars(length(min = 1, max = 512))]
    text: String
});
args!(CaptionRemove { segment: Entity });
args!(CaptionCorrection {
    transcript: Entity,
    segment: Entity,
    #[schemars(length(min = 1, max = 4096))]
    text: String
});
args!(WordCorrection {
    transcript: Entity,
    word: Entity,
    #[schemars(length(min = 1, max = 512))]
    text: String
});
args!(WordRemoval { transcript: Entity, #[schemars(length(min=1,max=100))] words: Vec<Entity> });
args!(CaptionsEnabled { enabled: bool });
args!(Style {
    #[schemars(regex(pattern = "^(box|outline|minimal)$"))]
    style: String
});

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    Read,
    Propose,
}
#[derive(Clone, Serialize)]
pub struct Capability {
    pub name: &'static str,
    pub description: &'static str,
    pub access: Access,
    pub parameters: Value,
}

macro_rules! catalog {
    ($( $variant:ident($args:ty) => ($name:literal, $description:literal, $access:ident)),* $(,)?) => {
        #[derive(Clone, Debug)]
        pub enum ValidatedCall { $( $variant($args)),* }
        pub fn capabilities() -> &'static [Capability] {
            static REGISTRY: OnceLock<Vec<Capability>> = OnceLock::new();
            REGISTRY.get_or_init(|| vec![$(Capability { name:$name, description:$description, access:Access::$access, parameters:serde_json::to_value(schema_for!($args)).unwrap() }),*])
        }
        pub fn validate_call(name: &str, arguments: Value) -> Result<ValidatedCall,String> {
            if serde_json::to_vec(&arguments).map_err(|_| "invalid tool arguments")?.len() > MAX_CALL_BYTES || json_depth(&arguments) > 16 { return Err("tool payload exceeds limits".into()); }
            let index = capabilities().iter().position(|c| c.name == name).ok_or("unknown or forbidden tool")?;
            static VALIDATORS: OnceLock<Vec<Result<jsonschema::Validator,String>>> = OnceLock::new();
            let validators=VALIDATORS.get_or_init(||capabilities().iter().map(|c|jsonschema::validator_for(&c.parameters).map_err(|_|"internal tool schema error".into())).collect());
            let validator = validators[index].as_ref().map_err(Clone::clone)?;
            if !validator.is_valid(&arguments) { return Err("tool arguments do not match the capability schema".into()); }
            match name { $( $name => serde_json::from_value::<$args>(arguments).map(ValidatedCall::$variant).map_err(|_| "invalid typed tool arguments".into()), )* _ => Err("unknown tool".into()) }
        }
    };
}
catalog! {
    SelectTools(ToolSelection) => ("select_tools", "Choose up to eight registered editing/read tools to expose next round. This never grants context permissions or Apply authority.", Read),
    Project(Empty) => ("get_project", "Read safe project timing/settings; no names or file paths.", Read),
    Tracks(Page) => ("get_tracks", "Read a bounded page of track IDs/types/mutes; no names.", Read),
    Clips(Page) => ("get_clips", "Read a bounded page of clips and settings using opaque IDs.", Read),
    Assets(Page) => ("get_assets", "Read registered asset types/timing, never filesystem paths.", Read),
    Transcript(TranscriptPage) => ("get_transcript", "Read only explicitly consented transcript ranges.", Read),
    Zooms(Page) => ("get_zooms", "Read bounded source-clock corrections and resolved timeline zoom blocks. Each list explicitly identifies its clock; convert timeline ranges through recording clips before source corrections.", Read),
    Drawings(DrawingRead) => ("get_drawings", "Read bounded source-clock drawing snapshots from the authorized project asset.", Read),
    SetZoom(ZoomEdit) => ("set_zoom", "Propose a source-clock correction on the original recording. Scale 1000 suppresses overlapping auto blocks; ranges cannot overlap. Cuts/moves/speed follow source mapping.", Propose),
    RemoveZoom(ZoomId) => ("remove_zoom_override", "Propose removing a correction and restoring automatic behavior in its source range.", Propose),
    Camera(CameraPatch) => ("patch_camera", "Propose camera mask/placement fields on one camera segment; omitted fields and other segments remain unchanged. Rectangular/portrait use none plus explicit placement.", Propose),
    SetDrawing(DrawingDocument) => ("set_drawing_document", "Propose a complete source-clock drawing document version; replaces drawings for this annotation asset only, never its source file.", Propose),
    ResetDrawing(Asset) => ("reset_drawing_document", "Propose discarding a project drawing override and restoring its original sidecar.", Propose),
    SetAdjustment(Adjustment) => ("set_video_adjustment", "Propose one primary-video enhancement; overlays/camera unchanged.", Propose),
    ResetAdjustments(Empty) => ("reset_video_adjustments", "Propose resetting primary-video enhancements only.", Propose),
    TrimStart(Trim) => ("trim_start", "Propose removing ticks from the selected clip's start; no source deletion.", Propose),
    TrimEnd(Trim) => ("trim_end", "Propose removing ticks from the selected clip's end; no source deletion.", Propose),
    SplitClip(Split) => ("split_clip", "Propose a split at candidate timeline ticks; bind right clip to @alias.", Propose),
    Move(MoveClip) => ("move_clip", "Propose a bounded signed timeline displacement; primary-track moves ripple.", Propose),
    Delete(Clip) => ("remove_clip", "Propose removing a timeline clip, never its source file.", Propose),
    RemoveRanges(RemoveRanges) => ("remove_ranges", "Propose non-overlapping base-timeline ranges; native sorts descending.", Propose),
    Speed(TrackSpeed) => ("set_track_speed", "Propose whole primary-video-track speed: 250/500/1000/2000/3000 milli.", Propose),
    SetCanvas(Canvas) => ("set_canvas", "Propose Canvas fields; source resolution retained and output may grow.", Propose),
    AudioGain(Gain) => ("set_audio", "Propose gain/mute on an audio-bearing clip; linear milli gain, not dB.", Propose),
    AudioFades(Fades) => ("set_audio_fades", "Propose supplied fades only; total bounded by clip duration.", Propose),
    MuteTrack(TrackMute) => ("set_track_muted", "Propose project audio-track mute, never recorder capture settings.", Propose),
    Place(Placement) => ("place_asset", "Propose placing an already registered, user-approved asset.", Propose),
    Append(Asset) => ("append_asset", "Propose appending registered media to the primary track.", Propose),
    AddText(Text) => ("set_text", "Propose adding/updating an immutable text element; @alias result reference.", Propose),
    AddShape(Shape) => ("add_shape", "Propose a native allowlisted shape with a result alias.", Propose),
    Element(ElementPatch) => ("patch_element", "Propose supplied fields on an existing element; omitted fields unchanged.", Propose),
    AddCaption(Caption) => ("add_caption", "Propose a manual caption at candidate timeline ticks.", Propose),
    RemoveCaption(CaptionRemove) => ("remove_caption", "Propose removing a caption only, not linked media.", Propose),
    CorrectCaption(CaptionCorrection) => ("correct_caption", "Propose text correction without changing timing.", Propose),
    CorrectWord(WordCorrection) => ("correct_word", "Propose correcting a timed word without removing media.", Propose),
    RemoveWords(WordRemoval) => ("remove_transcript_words", "Propose cutting linked words/media; require explicit transcript permission.", Propose),
    EnableCaptions(CaptionsEnabled) => ("set_captions_enabled", "Propose caption-layer visibility.", Propose),
    CaptionStyle(Style) => ("set_caption_style", "Propose Box, Outline or Minimal captions.", Propose),
}

fn json_depth(value: &Value) -> usize {
    match value {
        Value::Array(v) => 1 + v.iter().map(json_depth).max().unwrap_or(0),
        Value::Object(v) => 1 + v.values().map(json_depth).max().unwrap_or(0),
        _ => 1,
    }
}

pub const BLOCKED: &[(&str, &str)] = &[
    (
        "audio_polish",
        "Deterministic loudness/ducking operations are not implemented.",
    ),
    (
        "transitions",
        "Explicitly unavailable in the native editor.",
    ),
    (
        "single_clip_speed",
        "Not exposed through AI tools. Available manually in the video clip context menu.",
    ),
    (
        "automatic_transcription",
        "Model-initiated transcription stays blocked. The reviewed-range native analysis service has no current chat UI; see AI_ANALYSIS_API_CONTRACT.md.",
    ),
    (
        "primary_crop_transform",
        "Native-only operations lack verified current manual UI scope.",
    ),
];

pub enum Instruction {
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
        _ => return Err("read-only tool cannot produce an edit".into()),
    };
    Ok(Instruction::Edit(operation))
}

/// Native-owned permission, never deserialized from a model tool call.
#[derive(Default)]
pub struct ReadPermission {
    pub transcript: Option<(String, u64, u64)>,
}
pub fn read(
    project: &ProjectManifest,
    call: ValidatedCall,
    permission: &ReadPermission,
) -> Result<Value, String> {
    use ValidatedCall::*;
    let value = match call {
        SelectTools(a) => {
            if a.names.iter().any(|n|!capabilities().iter().any(|c|c.name==n.0 && c.name!="select_tools")) {return Err("unknown capability selection".into());}
            json!({"selected":a.names.iter().map(|n|&n.0).collect::<Vec<_>>()})
        }
        Zooms(a) => {
            let resolved = project.timeline_auto_zoom();
            let segments = resolved
                .as_ref()
                .map(|p| p.segments.as_slice())
                .unwrap_or_default();
            let source=project.zoom_overrides.iter().map(|v|json!({"id":v.id,"clock":"recording_source","kind":"override","start_ticks":v.start_ticks.to_string(),"end_ticks":v.end_ticks.to_string(),"enter_ticks":v.enter_ticks.to_string(),"exit_ticks":v.exit_ticks.to_string(),"scale_milli":v.scale_milli,"focus_x":v.focus_x,"focus_y":v.focus_y}));
            let timeline=segments.iter().map(|v|json!({"clock":"timeline","kind":"resolved","start_ticks":v.start_ticks.to_string(),"end_ticks":v.end_ticks.to_string(),"enter_until_ticks":v.enter_until_ticks.to_string(),"hold_until_ticks":v.hold_until_ticks.to_string(),"scale_milli":v.scale_milli,"focus":v.focus.iter().map(|p|json!({"at_ticks":p.at_ticks.to_string(),"x":p.x,"y":p.y})).collect::<Vec<_>>()}));
            json!({"total":project.zoom_overrides.len()+segments.len(),"offset":a.offset,"items":source.chain(timeline).skip(a.offset).take(a.limit).collect::<Vec<_>>()})
        }
        Drawings(a) => {
            let doc = project
                .drawing_document(&a.asset.0)
                .ok_or("drawing document requires native loading")?;
            json!({"total":doc.snapshots.len(),"offset":a.offset,"clock":"annotation_source","items":doc.snapshots.iter().skip(a.offset).take(a.limit).map(|s|json!({"at_ticks":s.at_ticks.to_string(),"view_box":s.view_box,"strokes":s.strokes.iter().map(|v|json!({"id":v.id.to_string(),"tool":v.tool,"color":v.color,"width_milli":v.width_milli,"points":v.points})).collect::<Vec<_>>()})).collect::<Vec<_>>()})
        }
        Project(_) => {
            json!({"timebase":project.timebase,"duration_ticks":project.duration_ticks.to_string(),"frame_rate":project.frame_rate,"canvas":project.output_canvas,"adjustments":project.video_adjustments,"captions_enabled":project.captions_enabled,"caption_style":project.caption_style,"track_count":project.tracks.len(),"asset_count":project.assets.len(),"transcript_count":project.transcripts.len(),"recording_source_asset_id":project.recording_source_asset_id,"transcript_permission":permission.transcript.as_ref().map(|(id,start,end)|json!({"transcript_id":id,"start_ticks":start.to_string(),"end_ticks":end.to_string()}))})
        }
        Tracks(a) => {
            json!({"total":project.tracks.len(),"offset":a.offset,"items":project.tracks.iter().skip(a.offset).take(a.limit).map(|t|json!({"id":t.id,"kind":t.kind,"muted":t.muted,"clip_count":t.clips.len()})).collect::<Vec<_>>()})
        }
        Clips(a) => {
            let clips = project
                .tracks
                .iter()
                .flat_map(|t| t.clips.iter().map(move |c| (t, c)));
            let total: usize = project.tracks.iter().map(|t| t.clips.len()).sum();
            let items: Vec<_> = clips.skip(a.offset).take(a.limit).map(|(t,c)| {
                let mut visual=serde_json::to_value(c.visual).expect("visual settings serialize");
                visual["animation_duration_ticks"]=json!(c.visual.animation_duration_ticks.to_string());
                json!({"id":c.id,"track_id":t.id,"asset_id":c.asset_id,"start_ticks":c.timeline_start_ticks.to_string(),"duration_ticks":c.duration_ticks.to_string(),"source_start_ticks":c.source_start_ticks.to_string(),"source_duration_ticks":c.source_duration_ticks().to_string(),"speed_milli":c.speed_milli,"visual":visual,"audio":{"gain_milli":c.audio.gain_milli,"muted":c.audio.muted,"fade_in_ticks":c.audio.fade_in_ticks.to_string(),"fade_out_ticks":c.audio.fade_out_ticks.to_string()}})
            }).collect();
            json!({"total":total,"offset":a.offset,"items":items})
        }
        Assets(a) => {
            json!({"total":project.assets.len(),"offset":a.offset,"items":project.assets.iter().skip(a.offset).take(a.limit).map(|asset|json!({"id":asset.id,"kind":asset.kind,"duration_ticks":asset.duration_ticks.to_string(),"generated":asset.generated,"element":asset.is_element})).collect::<Vec<_>>() })
        }
        Transcript(a) => {
            let (start, end) = (a.start.value()?, a.end.value()?);
            let Some((id, allowed_start, allowed_end)) = &permission.transcript else {
                return Err("transcript permission required".into());
            };
            if id != &a.transcript.0 || start >= end || start < *allowed_start || end > *allowed_end
            {
                return Err("transcript range exceeds consent".into());
            }
            let transcript = project
                .transcripts
                .iter()
                .find(|t| t.id == a.transcript.0)
                .ok_or("transcript unavailable")?;
            let words = transcript
                .segments
                .iter()
                .flat_map(|s| s.words.iter().map(move |w| (s, w)))
                .filter(|(_, w)| w.start_ticks >= start && w.end_ticks <= end);
            let total = words.clone().count();
            json!({"total":total,"offset":a.offset,"source_track_id":transcript.source_track_id,
                "evidence":{"kind":"stored_transcript","clock":"candidate_timeline","audio_alignment":"unverified","limitations":"Imported subtitle word times may be estimated. Text and stored timing are not proof of audible speech, silence, mistakes or intentional pauses."},
                "items":words.skip(a.offset).take(a.limit).map(|(s,w)|json!({"id":w.id,"segment_id":s.id,"linked_media":s.linked_media,"text":w.text,"start_ticks":w.start_ticks.to_string(),"end_ticks":w.end_ticks.to_string()})).collect::<Vec<_>>()})
        }
        _ => return Err("mutation tool cannot run as a read".into()),
    };
    if serde_json::to_vec(&value)
        .map_err(|_| "invalid read response")?
        .len()
        > MAX_RESPONSE_BYTES
    {
        return Err("read response exceeds limits; request a smaller page".into());
    }
    Ok(value)
}

pub fn markdown_inventory() -> String {
    let mut text = format!("# Generated AI tool capabilities\n\nCapability version: {}. Mutations propose edits only; no Apply/export/filesystem/credentials tools.\n\n| Tool | Access | Scope |\n|---|---|---|\n",CAPABILITY_VERSION);
    for c in capabilities() {
        text.push_str(&format!(
            "| `{}` | {:?} | {} |\n",
            c.name, c.access, c.description
        ));
    }
    text.push_str("\n## Blocked capabilities\n\n");
    for (name, reason) in BLOCKED {
        text.push_str(&format!("- `{name}`: {reason}\n"));
    }
    text
}

#[cfg(test)]
pub mod fake_provider {
    use super::*;
    /// Scripted fixture only. It is not a production natural-language fallback.
    pub fn plan(script: &[(String, Value)]) -> Result<Vec<Instruction>, String> {
        if script.len() > 32 {
            return Err("fake provider call budget exceeded".into());
        }
        script
            .iter()
            .map(|(name, args)| instruction(validate_call(name, args.clone())?))
            .collect()
    }
}

#[cfg(test)]
mod tests;
