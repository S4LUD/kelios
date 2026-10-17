#[derive(Clone, PartialEq)]
pub(in crate::app) struct EditorPreviewAudio {
    pub(in crate::app) key: String,
    pub(in crate::app) source: String,
    pub(in crate::app) timeline_start: f64,
    pub(in crate::app) timeline_end: f64,
    pub(in crate::app) source_start: f64,
    pub(in crate::app) source_duration: f64,
    pub(in crate::app) volume: f64,
    pub(in crate::app) muted: bool,
    pub(in crate::app) fade_in: f64,
    pub(in crate::app) fade_out: f64,
}

#[derive(Clone, PartialEq)]
pub(in crate::app) struct EditorPreviewVideo {
    pub(in crate::app) clip_id: String,
    pub(in crate::app) source: String,
    pub(in crate::app) timeline_start: f64,
    pub(in crate::app) timeline_end: f64,
    pub(in crate::app) source_start: f64,
    pub(in crate::app) source_duration: f64,
    pub(in crate::app) duration: f64,
    pub(in crate::app) project_duration: f64,
    pub(in crate::app) style: String,
    pub(in crate::app) position_x_percent: f64,
    pub(in crate::app) position_y_percent: f64,
    pub(in crate::app) scale: f64,
    pub(in crate::app) active: bool,
    pub(in crate::app) has_next: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub(in crate::app) enum TimelineClipDragKind {
    Move,
    TrimStart,
    TrimEnd,
}

#[derive(Clone, PartialEq)]
pub(in crate::app) struct TimelineClipDrag {
    pub(in crate::app) snap_target: Option<u64>,
    pub(in crate::app) audio: bool,
    pub(in crate::app) original_track_id: Option<String>,
    pub(in crate::app) target_track_id: Option<String>,
    pub(in crate::app) drop_valid: bool,
    pub(in crate::app) clip_id: String,
    pub(in crate::app) element_id: String,
    pub(in crate::app) pointer_id: i32,
    pub(in crate::app) pointer_start_x: f64,
    pub(in crate::app) pointer_start_y: f64,
    pub(in crate::app) active: bool,
    pub(in crate::app) kind: TimelineClipDragKind,
    pub(in crate::app) original_start_ticks: u64,
    pub(in crate::app) proposed_start_ticks: u64,
    pub(in crate::app) original_duration_ticks: u64,
    pub(in crate::app) proposed_duration_ticks: u64,
    pub(in crate::app) ripple: bool,
    pub(in crate::app) committing: bool,
}

impl TimelineClipDrag {
    /// Pointer capture starts on press, but visual drag feedback and edits
    /// start only after intentional movement (in CSS pixels, independent of zoom).
    pub(in crate::app) fn activate_at(&mut self, x: f64, y: f64) -> bool {
        if self.active {
            return true;
        }
        let dx = x - self.pointer_start_x;
        let dy = y - self.pointer_start_y;
        let distance = if matches!(self.kind, TimelineClipDragKind::Move)
            && self.original_track_id.is_some()
        {
            dx.hypot(dy)
        } else {
            dx.abs()
        };
        self.active = distance.is_finite() && distance >= 4.0;
        self.active
    }

    pub(in crate::app) fn should_commit(&self, commit: bool) -> bool {
        commit
            && self.active
            && !self.committing
            && self.drop_valid
            && (self.target_track_id != self.original_track_id
                || self.proposed_start_ticks != self.original_start_ticks
                || self.proposed_duration_ticks != self.original_duration_ticks)
    }
}
