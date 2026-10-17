use super::*;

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

pub fn markdown_inventory() -> String {
    let mut text = format!(
        "# Generated AI tool capabilities\n\nCapability version: {}. Mutations propose edits only; no Apply/export/filesystem/credentials tools.\n\n| Tool | Access | Scope |\n|---|---|---|\n",
        CAPABILITY_VERSION
    );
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
