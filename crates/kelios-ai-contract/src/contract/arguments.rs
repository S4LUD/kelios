use super::*;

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
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all="snake_case")]
pub enum AssetScope {
    #[default]
    Timeline,
    Library,
}
args!(AssetPage {
    #[schemars(range(max = 100000))]
    offset: usize,
    #[schemars(range(min = 1, max = 50))]
    limit: usize,
    #[serde(default)]
    scope: AssetScope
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
    #[schemars(regex(pattern = "^(rectangle|circle|arrow|star|callout|blur)$"))]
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
