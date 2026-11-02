use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    Read,
    Propose,
    Workflow,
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
    FitCaptionSpan(CaptionSpanFit) => ("fit_media_to_captions", "Fit an existing image clip exactly to the first caption's start and last caption's end (omit last for one caption). Supply IDs, no timing arithmetic or word sync. adjust_neighbors=true trims only overlapping neighbor edges without shifting later clips, audio or captions. Touching endpoints are adjacent, not overlap. Never deletes clips; fully covered or linked neighbors fail with a concrete reason. Returns exact changed_clip_timing; finish after validation.", Propose),
    EditingSkill(EditingSkillRead) => ("get_editing_skill", "Load a bundled editing playbook by skill ID: timeline_editing, caption_alignment, audio_cleanup, visual_editing, narration or export_preparation. Use the relevant playbook for multi-step edits. Instructions never grant permissions, execute edits or access files.", Read),
    AlignCaptionMedia(CaptionMediaAlignment) => ("align_media_to_caption", "Align existing image clips to quoted phrases in one caption segment. Supply timeline clip IDs and phrases, never timestamps. Native code syncs words under the permission mode if needed, measures cuts and changes only these clips. No deleting clips or rippling other tracks. Unrelated overlaps or ambiguous phrases fail safely.", Propose),
    CleanupScan(CleanupScan) => ("get_cleanup_candidates", "Analyze a spoken-audio track locally for long quiet gaps and/or repeated transcript phrases. Resolve a microphone/audio/generated-voice track with get_tracks. mode all, quiet_gaps or repeated_phrases; paginate results. Quiet gaps use RNNoise speech likelihood AND amplitude with speech margins; repeated phrases are transcript evidence, not verified audio. No cuts occur. Use for cleanup requests directly, never open a separate Creator panel.", Read),
    CleanupRemove(CleanupSelection) => ("remove_cleanup_candidates", "Propose removing only candidate IDs returned by this request's cleanup scan. Cuts use ORIGINAL base-project times and preserve linked tracks through native DeleteRange/Undo. Default clean up means conservative long quiet gaps; remove transcript repetitions only when explicitly requested. Never invent candidates or replace this with a Creator workflow.", Propose),
    StylePresets(Page) => ("get_style_presets", "Read a bounded page of saved user style presets, including IDs/names, canvas/caption/camera styling and preferred export quality. These are saved channel styles, distinct from built-in filter presets.", Read),
    StyleApply(StylePresetId) => ("apply_style_preset", "Propose applying a saved style preset by its ID. Read get_style_presets first. Changes canvas, captions, cursor and camera styling; preserves media, timing and text. Uses normal review/Full access and Undo, without opening Creator controls.", Propose),
    StyleSave(StylePresetSave) => ("save_style_preset", "Save the current sandbox style as a named reusable preset ONLY when explicitly requested. Native Ask for approval/Full access governs the write. This creates a preset file, not a timeline edit; it does not apply pending project changes. No path or overwrite argument is accepted.", Propose),
    StyleDelete(StylePresetId) => ("delete_style_preset", "Delete one saved style preset by its known ID ONLY when explicitly requested. Native Ask for approval/Full access governs the deletion. Existing projects/media are unchanged. Never delete presets as part of ordinary audio cleanup.", Propose),
    InspectVisuals(VisualRead) => ("inspect_visuals", "Read requested images or video frames from any registered current-project clip/asset. No manual attachment or selection required. For an image, specify its asset (or clip), frames [], and omit start/end. For video specify its clip (or library asset) and use base-timeline ticks for a clip, or source ticks for a library asset, for a [start,end) interval of at most 120 source seconds and 1–8 exact frame timestamps inside it. This decodes only requested frames; no whole video, audio, desktop or unrelated assets. Use only when the user's editing question needs visual inspection; never on greetings or purely timing/text edits. Up to eight images/frames per message. Never read unrelated footage; choose the exact target/range needed for the user's request.", Read),
    Pauses(Page) => ("get_pauses", "Read project-clock holds and output-clock spans. Holds add output time without shifting the base timeline.", Read),
    Links(Page) => ("get_links", "Read a bounded page of linked timeline-item groups, including caption-segment:<id> selection IDs.", Read),
    Presets(Page) => ("get_filter_presets", "Read the same named filter presets as the manual editor, with exact settings.", Read),
    ElementDesigns(Page) => ("get_element_designs", "Read editable text/shape asset IDs and typography without private text. Unspecified design fields are preserved by set_element_design.", Read),
    Fonts(Page) => ("get_fonts", "Read a bounded page of installed system font families for text/shape design.", Read),
    Design(ElementDesignEdit) => ("set_element_design", "Propose creating or editing text/shape content and typography with installed fonts. Existing clip preserves duration/position and unspecified fields; new design requires kind. Text is plain text, not SVG/HTML. Bind the resulting clip to alias.", Propose),
    CaptionSegments(Page) => ("get_caption_segments", "Read caption IDs, sentence bounds and measured phrase_timing.words when aligned. If phrase_timing.status is word_sync_required, prepare sync_caption_words instead of guessing internal cuts. Text follows the assistant permission mode.", Read),
    NarrationGuides(Page) => ("get_narration_guides", "Read narration-guide text and existing start/end in current base-project ticks. Use these endpoints to align media directly. Text follows the existing caption-context permission mode; timings already include audio move/trim/speed.", Read),
    SetPause(PauseEdit) => ("set_timeline_pause", "Propose adding/updating a hold by id at base-project ticks. Freezes the composed frame and pauses all audio; adds output time without moving clips.", Propose),
    RemovePause(PauseId) => ("remove_timeline_pause", "Propose removing a project-wide hold by its current id.", Propose),
    Link(Selection) => ("link_clips", "Propose linking current media/audio/element IDs or caption-segment:<id> targets for synchronized edits.", Propose),
    Unlink(Selection) => ("unlink_clips", "Propose unlinking selected timeline items while preserving their positions.", Propose),
    DeleteSelection(Selection) => ("remove_selection", "Propose removing a mixed selection of clips and caption-segment:<id> targets. Never deletes source files.", Propose),
    TransformSelection(SelectionEdit) => ("transform_selection", "Propose moving or trimming a selection with its linked items. Signed delta in base timeline ticks.", Propose),
    ClipSpeed(ClipSpeed) => ("set_clip_speed", "Propose primary media clip speed, including still images: 250/500/1000/2000/3000 milli; linked timing follows native rules.", Propose),
    Stitch(TrackId) => ("stitch_track", "Propose closing gaps on the selected supported track using native stitch behavior.", Propose),
    AdjustEdge(ClipEdge) => ("adjust_clip_edge", "Trim either edge: positive delta_ticks shortens; negative lengthens. Stills may extend beyond source duration. End trims of primary-track images/linked clips ripple later clips natively; do not move them separately. Returns changed candidate timing; saved project is unchanged.", Propose),
    DuplicateVideo(Clip) => ("duplicate_video", "Propose a settings-preserving primary-media copy immediately after the current clip.", Propose),
    DuplicateAudio(Clip) => ("duplicate_audio", "Propose duplicating an audio clip with its trims and settings.", Propose),
    DuplicateElement(Clip) => ("duplicate_element", "Propose duplicating an image, text, shape or blur overlay.", Propose),
    MoveAudio(ClipDestination) => ("move_audio_to_track", "Propose moving an audio clip to an existing compatible track at base-project ticks.", Propose),
    MoveElement(ClipDestination) => ("move_element_to_track", "Propose moving an overlay to an existing compatible track at base-project ticks.", Propose),
    TrimAudio(Clip) => ("trim_audio_to_video_end", "Propose trimming an audio clip to the primary media end.", Propose),
    Crop(ClipCrop) => ("set_crop", "Propose source crop in basis-point insets (10000 = full dimension); native validation rejects unsupported targets.", Propose),
    Visual(ClipVisual) => ("set_visual", "Propose supported clip position, scale and opacity; 1000 = 100%.", Propose),
    ScopedAdjustment(ScopedAdjustment) => ("set_scoped_adjustment", "Propose one enhancement on a primary track or a specific clip. Omitted clip selects track ownership.", Propose),
    ResetScoped(FilterScope) => ("reset_scoped_adjustments", "Propose resetting enhancements on exactly one clip or track scope.", Propose),
    Preset(FilterPreset) => ("set_filter_preset", "Propose the exact manual-editor preset on a track or clip. Read get_filter_presets to resolve the id.", Propose),
    Transitions(TransitionEdit) => ("set_transitions", "Propose a centered duration-preserving transition on an adjacent cut (both clip IDs) or every cut (neither). kind none removes effects; no added pause.", Propose),
    Blur(BlurEdit) => ("set_blur_region", "Propose position, width, height and smooth blur strength on an existing blur element. Position is centered canvas thousandths. Add one with add_shape kind blur first.", Propose),
    Reels(Reels) => ("set_reels_layout", "Propose standard, camera-top or camera-bottom portrait layout. Does not by itself change output aspect.", Propose),
    Ambient(Ambient) => ("set_canvas_background", "Propose color, video fill, blurred video or image-pattern canvas background, blur and dim settings.", Propose),
    Pattern(Pattern) => ("set_canvas_pattern", "Propose a repeated background using an already approved project image, or clear it with asset null.", Propose),
    Framing(Framing) => ("set_canvas_framing", "Propose Fit/Fill and framing percentages. Fill crops excess picture, not source time.", Propose),
    Follow(Follow) => ("set_canvas_follow", "Propose mouse/typing/smart framing from recorded input evidence, or none to disable. Requires actual recorded events.", Propose),
    Highlight(Highlight) => ("set_caption_highlight", "Propose word highlighting and RGB color. Does not fabricate speech timing; request sync_caption_words workflow for alignment.", Propose),
    CaptionTiming(CaptionTiming) => ("set_caption_timing", "Propose caption start/end at base-project ticks, preserving text.", Propose),
    CaptionUpdate(CaptionUpdate) => ("update_caption", "Propose caption text and start/end together, preserving other captions.", Propose),
    OpenWorkflow(EditorWorkflow) => ("open_editor_workflow", "Offer a user-clickable existing editor workflow for voice generation/design/cloning, caption generation/word sync, voice enhancement, imports, video/audio/batch export, history, undo/redo or rename. Cleanup and saved style presets use their direct tools instead; no Creator panel or handoff. Exception: sync_caption_words runs the existing local sync job now, automatically in Full access or after native approval, and returns measured timing for continued edits. Other actions only prepare controls. Voiceover may prefill script/guidance/engine/mode/time and target a caption. clip selects spoken-audio for captions/sync/enhance/export_audio; omit it for other actions. Exports and reference files are chosen locally by the user.", Workflow),
    SelectTools(ToolSelection) => ("select_tools", "Choose up to eight registered editing/read tools to expose next round. This never grants context permissions or Apply authority.", Read),
    Project(Empty) => ("get_project", "Read safe project timing/settings; no names or file paths.", Read),
    Tracks(Page) => ("get_tracks", "Read a bounded page of track IDs/types/mutes; no names.", Read),
    Clips(Page) => ("get_clips", "Read a bounded page of clips and settings using opaque IDs.", Read),
    Assets(AssetPage) => ("get_assets", "Read asset metadata without paths. Defaults to assets placed on tracks; scope library includes unused imports only when needed. Asset IDs/order are never timeline ordinals; use get_clips.", Read),
    Transcript(TranscriptPage) => ("get_transcript", "Read a bounded page of the requested project transcript range.", Read),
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
    ("audio_polish", "Automatic multi-track ducking is not a native editor feature. Use gain/fades or enhance_voice with studio mode for supported voice balancing."),
];

pub fn markdown_inventory() -> String {
    let mut text = format!(
        "# Generated AI tool capabilities\n\nCapability version: {}. Mutations propose edits only. Word sync uses native approval (automatic in Full access); other workflows require a user click. No model-triggered Apply, arbitrary filesystem or credential access.\n\n| Tool | Access | Scope |\n|---|---|---|\n",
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
