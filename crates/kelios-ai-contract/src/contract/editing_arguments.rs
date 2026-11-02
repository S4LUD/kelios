use super::*;

macro_rules! args {
    ($name:ident { $($(#[$attr:meta])* $field:ident : $kind:ty),* $(,)? }) => {
        #[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
        #[serde(deny_unknown_fields)]
        pub struct $name { $($(#[$attr])* pub $field: $kind),* }
    };
}
args!(MediaPhrase {clip:Entity, #[schemars(length(min=1,max=2000))] phrase:String});
args!(CaptionSpanFit {clip:Entity,transcript:Entity,first:Entity,#[serde(default)] last:Option<Entity>,adjust_neighbors:bool});
args!(CaptionMediaAlignment {track:Entity, transcript:Entity, segment:Entity, #[schemars(length(min=1,max=12))] items:Vec<MediaPhrase>});
args!(PauseEdit {id:Entity, at:Ticks, duration:Ticks});
args!(PauseId {id:Entity});
args!(Selection {#[schemars(length(min=1,max=100))] ids:Vec<Entity>});
args!(SelectionEdit {#[schemars(length(min=1,max=100))] ids:Vec<Entity>,
    #[schemars(regex(pattern="^(move|trim_start|trim_end)$"))] mode:String,
    #[schemars(range(min=-9007199254740991i64,max=9007199254740991i64))] delta_ticks:i64});
fn restrict_clip_speed(schema:&mut Schema){schema.as_object_mut().unwrap().get_mut("properties").unwrap()["speed_milli"]["enum"]=json!(SPEEDS);}
#[derive(Clone,Debug,Deserialize,Serialize,JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(transform=restrict_clip_speed)]
pub struct ClipSpeed {pub clip:Entity,pub speed_milli:u16}
args!(TrackId {track:Entity});
args!(ClipEdge {clip:Entity, #[schemars(regex(pattern="^(start|end)$"))] edge:String,
    /// Amount removed, in project ticks. Positive shortens; negative extends,
    /// for BOTH edges. Example: end=-1000000 extends by 1s at 1000000 ticks/s.
    #[schemars(range(min=-9007199254740991i64,max=9007199254740991i64))] delta_ticks:i64});
args!(ClipDestination {clip:Entity,track:Entity,at:Ticks});
args!(ClipCrop {clip:Entity, #[schemars(range(max=9999))] left:u16,
    #[schemars(range(max=9999))] top:u16, #[schemars(range(max=9999))] right:u16,
    #[schemars(range(max=9999))] bottom:u16});
args!(ClipVisual {clip:Entity, #[schemars(range(min=-100000,max=100000))] x_milli:i32,
    #[schemars(range(min=-100000,max=100000))] y_milli:i32,
    #[schemars(range(min=100,max=10000))] scale_milli:u16,
    #[schemars(range(max=1000))] opacity_milli:u16});
args!(FilterScope {track:Entity,clip:Option<Entity>});
args!(ScopedAdjustment {scope:FilterScope,property:Effect,#[schemars(range(min=-100,max=100))] value:i16});
args!(FilterPreset {scope:FilterScope, #[schemars(regex(pattern="^[a-z][a-z0-9_-]{0,63}$"))] preset:String});
args!(TransitionEdit {track:Entity, from_clip:Option<Entity>, to_clip:Option<Entity>,
    #[schemars(regex(pattern="^(none|fade|dip_to_black|slide_left|white_flash|blur|move_right|move_up|move_down|swipe_left|swipe_right|swipe_up|swipe_down|zoom_in|zoom_out|swirl_in|swirl_out)$"))] kind:String,
    duration:Ticks});
args!(BlurEdit {clip:Entity, #[schemars(range(min=-500,max=500))] x_milli:i32,
    #[schemars(range(min=-500,max=500))] y_milli:i32,
    #[schemars(range(min=1,max=1000))] width_milli:u16,
    #[schemars(range(min=1,max=1000))] height_milli:u16,
    #[schemars(range(min=1,max=100))] strength_percent:u8});
args!(Reels {#[schemars(regex(pattern="^(standard|camera_top|camera_bottom)$"))] layout:String});
args!(Ambient {#[schemars(regex(pattern="^(color|video_fill|blurred_video|image_pattern)$"))] mode:String,
    #[schemars(range(max=100))] blur_percent:u8,#[schemars(range(max=100))] dim_percent:u8});
args!(Pattern {asset:Option<Entity>,#[schemars(range(min=5,max=30))] size_percent:u8,
    #[schemars(range(max=100))] spacing_percent:u8});
args!(Framing {#[schemars(regex(pattern="^(fit|fill)$"))] fit:String,
    #[schemars(range(max=100))] x_percent:u8,#[schemars(range(max=100))] y_percent:u8});
args!(Follow {#[schemars(regex(pattern="^(none|mouse|typing|smart)$"))] mode:String,
    #[schemars(range(min=100,max=10000))] source_aspect_milli:u32});
args!(Highlight {enabled:bool,#[schemars(range(max=16777215))] color_rgb:u32});
args!(CaptionTiming {segment:Entity,start:Ticks,end:Ticks});
args!(CaptionUpdate {transcript:Entity,segment:Entity,#[schemars(length(min=1,max=4096))] text:String,start:Ticks,end:Ticks});
args!(VisualRead {
    clip:Option<Entity>,asset:Option<Entity>,start:Option<Ticks>,end:Option<Ticks>,
    #[schemars(length(max=8))] frames:Vec<Ticks>
});
args!(ElementDesignEdit {
    clip:Option<Entity>,alias:Entity,at:Ticks,
    #[schemars(regex(pattern="^(text|rectangle|circle|arrow|star|callout)$"))] kind:Option<String>,
    #[schemars(length(max=80))] text:Option<String>,
    #[schemars(length(min=1,max=128))] font_family:Option<String>,
    #[schemars(range(min=1,max=500))] text_size_percent:Option<u16>,
    #[schemars(range(min=8,max=160))] font_size:Option<u16>,
    #[schemars(regex(pattern="^(400|500|600|700|800)$"))] weight:Option<String>,
    italic:Option<bool>,
    #[schemars(regex(pattern="^(left|center|right)$"))] alignment:Option<String>,
    #[schemars(regex(pattern="^(top|middle|bottom)$"))] vertical_alignment:Option<String>,
    #[schemars(range(min=80,max=240))] line_height_percent:Option<u16>,
    #[schemars(range(min=-5,max=30))] letter_spacing:Option<i16>,
    #[schemars(range(max=16777215))] color_rgb:Option<u32>,
    #[schemars(regex(pattern="^(none|outline|shadow)$"))] effect:Option<String>
});

// A request to open an existing, user-reviewed editor workflow. Never runs a
// job, reads a file, exports or supplies consent during model inference.
args!(EditorWorkflow {
    #[schemars(regex(pattern="^(voiceover|generate_captions|sync_caption_words|enhance_voice|import_media|import_audio|import_subtitles|import_recording|import_canvas_pattern|export_video|export_audio|batch_export|history|undo|redo|rename_project)$"))]
    action:String,
    clip:Option<Entity>,
    #[schemars(length(max=4000))] script:Option<String>,
    #[schemars(length(max=1000))] guidance:Option<String>,
    #[schemars(regex(pattern="^(kokoro|voxcpm2)$"))] engine:Option<String>,
    #[schemars(regex(pattern="^(narration|voice_design|controllable_cloning|ultimate_cloning)$"))] voice_mode:Option<String>,
    #[schemars(regex(pattern="^(af|af_bella|af_nicole|af_sarah|af_sky|am_adam|am_michael|bf_emma|bf_isabella|bm_george|bm_lewis)$"))] voice_id:Option<String>,
    story:Option<bool>,create_captions:Option<bool>,
    #[schemars(regex(pattern="^(standard|high|original)$"))] quality:Option<String>,
    #[schemars(regex(pattern="^(standard|studio)$"))] enhancement_mode:Option<String>,
    #[schemars(regex(pattern="^(deepfilternet3|rnnoise)$"))] noise_backend:Option<String>,
    at:Option<Ticks>
});

args!(CleanupScan {
    track:Entity,
    #[schemars(regex(pattern="^(all|quiet_gaps|repeated_phrases)$"))] mode:String,
    #[schemars(range(max=100000))] offset:usize,
    #[schemars(range(min=1,max=50))] limit:usize
});
args!(CleanupSelection {#[schemars(length(min=1,max=100))] candidates:Vec<Entity>});
args!(StylePresetId {id:Entity});
args!(StylePresetSave {
    #[schemars(length(min=1,max=80))] name:String,
    #[schemars(regex(pattern="^(standard|high|original)$"))] quality:String
});
