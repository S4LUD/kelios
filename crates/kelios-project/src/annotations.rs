use serde::{Deserialize, Serialize};

pub const ANNOTATION_COORDINATE_MAX: u16 = 10_000;
pub const MAX_ANNOTATION_STROKES: usize = 256;
pub const MAX_ANNOTATION_POINTS: usize = 4_096;
/// Allows a fixed on-screen brush size to remain visually consistent even
/// for the minimum supported capture region.
pub const MAX_ANNOTATION_WIDTH_MILLI: u16 = 1_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnnotationPoint {
    pub x: u16,
    pub y: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnnotationTool {
    Pen,
    Highlighter,
    Line,
    Arrow,
    Rectangle,
    Ellipse,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnnotationStroke {
    pub id: u64,
    pub tool: AnnotationTool,
    pub color: [u8; 4],
    /// Stroke width in thousandths of the shorter output dimension.
    pub width_milli: u16,
    pub points: Vec<AnnotationPoint>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnnotationScene {
    pub revision: u64,
    pub strokes: Vec<AnnotationStroke>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnnotationSnapshot {
    pub at_ticks: u64,
    pub strokes: Vec<AnnotationStroke>,
    /// Source-space crop that was expanded into the recorded output frame.
    #[serde(default)]
    pub view_box: AnnotationViewBox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnnotationViewBox {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}

impl Default for AnnotationViewBox {
    fn default() -> Self {
        Self {
            x: 0,
            y: 0,
            width: ANNOTATION_COORDINATE_MAX,
            height: ANNOTATION_COORDINATE_MAX,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnnotationDocument {
    pub version: u32,
    pub snapshots: Vec<AnnotationSnapshot>,
}

impl AnnotationScene {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.strokes.len() > MAX_ANNOTATION_STROKES {
            return Err("annotation stroke limit exceeded");
        }
        let mut total_points = 0usize;
        for stroke in &self.strokes {
            if stroke.points.is_empty()
                || stroke.width_milli == 0
                || stroke.width_milli > MAX_ANNOTATION_WIDTH_MILLI
            {
                return Err("annotation stroke is invalid");
            }
            if stroke.points.iter().any(|point| {
                point.x > ANNOTATION_COORDINATE_MAX || point.y > ANNOTATION_COORDINATE_MAX
            }) {
                return Err("annotation point is outside the canvas");
            }
            total_points = total_points.saturating_add(stroke.points.len());
            if total_points > MAX_ANNOTATION_POINTS {
                return Err("annotation point limit exceeded");
            }
        }
        Ok(())
    }
}

impl AnnotationDocument {
    pub fn snapshot_at(&self, ticks: u64) -> Option<&AnnotationSnapshot> {
        self.snapshots
            .iter()
            .rev()
            .find(|snapshot| snapshot.at_ticks <= ticks)
    }

    pub fn scene_at(&self, ticks: u64) -> &[AnnotationStroke] {
        self.snapshot_at(ticks)
            .map(|snapshot| snapshot.strokes.as_slice())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke(id: u64) -> AnnotationStroke {
        AnnotationStroke {
            id,
            tool: AnnotationTool::Pen,
            color: [255, 255, 255, 255],
            width_milli: 5,
            points: vec![AnnotationPoint { x: 100, y: 200 }],
        }
    }

    #[test]
    fn document_returns_latest_snapshot_at_time() {
        let document = AnnotationDocument {
            version: 1,
            snapshots: vec![
                AnnotationSnapshot {
                    at_ticks: 10,
                    strokes: vec![stroke(1)],
                    view_box: AnnotationViewBox::default(),
                },
                AnnotationSnapshot {
                    at_ticks: 20,
                    strokes: vec![stroke(2)],
                    view_box: AnnotationViewBox::default(),
                },
            ],
        };
        assert!(document.scene_at(9).is_empty());
        assert_eq!(document.scene_at(10)[0].id, 1);
        assert_eq!(document.scene_at(25)[0].id, 2);
    }

    #[test]
    fn scene_rejects_out_of_bounds_points() {
        let scene = AnnotationScene {
            revision: 1,
            strokes: vec![AnnotationStroke {
                points: vec![AnnotationPoint {
                    x: ANNOTATION_COORDINATE_MAX + 1,
                    y: 0,
                }],
                ..stroke(1)
            }],
        };
        assert!(scene.validate().is_err());
    }
}
