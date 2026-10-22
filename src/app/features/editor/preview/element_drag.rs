use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum PreviewElementDragKind {
    Move,
    Resize,
}

#[derive(Clone, PartialEq)]
pub(super) struct PreviewElementDrag {
    pub(super) clip_id: String,
    pub(super) pointer_id: i32,
    pub(super) pointer_start_x: f64,
    pub(super) pointer_start_y: f64,
    pub(super) kind: PreviewElementDragKind,
    pub(super) original: VisualAdjustment,
    pub(super) current: VisualAdjustment,
    pub(super) clip_duration: u64,
    pub(super) initial_width: f64,
    pub(super) initial_height: f64,
    pub(super) committing: bool,
}

impl PreviewElementDrag {
    pub(super) fn accepts_pointer(&self, clip_id: &str, pointer_id: i32) -> bool {
        !self.committing && self.clip_id == clip_id && self.pointer_id == pointer_id
    }
}

pub(super) fn preview_element_id(clip_id: &str) -> String {
    let safe = clip_id
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect::<String>();
    format!("editor-preview-element-{safe}")
}

pub(super) fn preview_overlay_active(start: u64, duration: u64, ticks: u64) -> bool {
    ticks >= start && ticks < start.saturating_add(duration)
}

pub(super) fn preview_overlay_style(
    visual: VisualAdjustment,
    is_element: bool,
    start: u64,
    duration: u64,
    ticks: u64,
) -> String {
    if let (Some([x,y,w,h]),Some(blur))=(visual.blur_rect_milli(),visual.region_blur) {
        return format!("visibility:{};left:{:.3}%;top:{:.3}%;width:{:.3}%;height:{:.3}%;transform:none;--region-blur-sigma:calc(var(--preview-content-width,0px)*{:.6});",
            if preview_overlay_active(start,duration,ticks){"visible"}else{"hidden"},
            f64::from(x)/10.0,f64::from(y)/10.0,f64::from(w)/10.0,f64::from(h)/10.0,f64::from(blur.strength_percent)/5000.0);
    }
    if !is_element && let Some(rect) = visual.composition {
        let size = if visual.mask == kelios_project::VisualMask::Circle {
            let side = format!(
                "min(calc(var(--preview-content-width,0px)*{:.6}),calc(var(--preview-content-height,0px)*{:.6}))",
                f64::from(rect.width_milli) / 1000.0,
                f64::from(rect.height_milli) / 1000.0
            );
            format!("width:{side};height:{side};")
        } else {
            format!(
                "width:{:.3}%;height:{:.3}%;",
                f64::from(rect.width_milli) / 10.0,
                f64::from(rect.height_milli) / 10.0
            )
        };
        return format!(
            "visibility:{};left:{:.3}%;top:{:.3}%;{size}opacity:{:.3};transform:none;border-radius:{};",
            if preview_overlay_active(start, duration, ticks) {
                "visible"
            } else {
                "hidden"
            },
            f64::from(rect.x_milli) / 10.0,
            f64::from(rect.y_milli) / 10.0,
            f64::from(visual.opacity_milli) / 1000.0,
            if visual.mask == kelios_project::VisualMask::Circle {
                "50%"
            } else {
                "0"
            }
        );
    }
    let local = ticks.saturating_sub(start);
    let animation_duration = visual.animation_duration_ticks.max(1) as f64;
    let animation = |kind, progress: f64| match kind {
        ElementAnimation::None => (1.0, 1.0, 0.0),
        ElementAnimation::Fade => (progress, 1.0, 0.0),
        ElementAnimation::Scale => (1.0, 0.75 + 0.25 * progress, 0.0),
        ElementAnimation::SlideUp => (1.0, 1.0, (1.0 - progress) * 12.0),
    };
    let entrance = if is_element {
        animation(
            visual.entrance_animation,
            (local as f64 / animation_duration).clamp(0.0, 1.0),
        )
    } else {
        (1.0, 1.0, 0.0)
    };
    let exit = if is_element {
        animation(
            visual.exit_animation,
            (duration.saturating_sub(local) as f64 / animation_duration).clamp(0.0, 1.0),
        )
    } else {
        (1.0, 1.0, 0.0)
    };
    format!(
        "visibility: {}; left: {:.3}%; top: {:.3}%; width: {:.3}%; opacity: {:.3}; transform: translate(-50%, -50%) scale({:.3}) rotate({:.3}deg);",
        if preview_overlay_active(start, duration, ticks) {
            "visible"
        } else {
            "hidden"
        },
        50.0 + visual.position_x_milli as f64 / 10.0,
        50.0 + visual.position_y_milli as f64 / 10.0 + entrance.2 + exit.2,
        visual.scale_milli as f64 / 10.0,
        visual.opacity_milli as f64 / 1_000.0 * entrance.0 * exit.0,
        entrance.1 * exit.1,
        visual.rotation_milli_degrees as f64 / 1000.0
    )
}

/// Drive mounted overlays from the same clock as video, without rerendering
/// the editor for every animation frame. Only membership changes need a render.
pub(super) fn sync_preview_element_overlays(
    project: &ProjectManifest,
    ticks: u64,
    drag: Option<&PreviewElementDrag>,
    live: bool,
) {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    for track in project.tracks.iter().filter(|track| {
        matches!(track.kind, TrackKind::Media | TrackKind::Stickers) && !track.muted
    }) {
        for clip in &track.clips {
            let Some(element) = document.get_element_by_id(&preview_element_id(&clip.id)) else {
                continue;
            };
            let visual = drag
                .filter(|drag| drag.clip_id == clip.id)
                .map(|drag| drag.current)
                .unwrap_or(clip.visual);
            let visual = if live {
                element_editor::preview_visual(&clip.id, visual)
            } else {
                visual
            };
            let _ = element.set_attribute(
                "style",
                &preview_overlay_style(
                    visual,
                    track.kind == TrackKind::Stickers,
                    clip.timeline_start_ticks,
                    clip.duration_ticks,
                    ticks,
                ),
            );
        }
    }
}

pub(super) fn begin_preview_element_drag(
    mut drag: Signal<Option<PreviewElementDrag>>,
    clip_id: String,
    pointer_id: i32,
    pointer_x: f64,
    pointer_y: f64,
    kind: PreviewElementDragKind,
    visual: VisualAdjustment,
    clip_duration: u64,
) {
    let mut initial_width = 1.0;
    let mut initial_height = 1.0;
    if let Some(element) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id(&preview_element_id(&clip_id)))
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    {
        if let Ok(Some(hit)) = element.query_selector(".editor-preview-element-hit") {
            if let Ok(hit) = hit.dyn_into::<web_sys::HtmlElement>() {
                initial_width = f64::from(hit.offset_width()).max(1.0);
                initial_height = f64::from(hit.offset_height()).max(1.0);
            }
        }
        let _ = element.set_pointer_capture(pointer_id);
    }
    element_editor::set_visual_preview(&clip_id, visual, false);
    drag.set(Some(PreviewElementDrag {
        clip_id,
        pointer_id,
        pointer_start_x: pointer_x,
        pointer_start_y: pointer_y,
        kind,
        original: visual,
        current: visual,
        clip_duration,
        initial_width,
        initial_height,
        committing: false,
    }));
}

pub(super) fn update_preview_element_drag(
    mut drag: Signal<Option<PreviewElementDrag>>,
    clip_id: &str,
    pointer_id: i32,
    pointer_x: f64,
    pointer_y: f64,
) {
    let Some(mut current) = drag.read().clone() else {
        return;
    };
    if !current.accepts_pointer(clip_id, pointer_id) {
        return;
    }
    let Some(stage) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("editor-preview-content"))
    else {
        return;
    };
    let bounds = stage.get_bounding_client_rect();
    if bounds.width() <= 0.0 || bounds.height() <= 0.0 {
        return;
    }
    let delta_x = pointer_x - current.pointer_start_x;
    let delta_y = pointer_y - current.pointer_start_y;
    match current.kind {
        PreviewElementDragKind::Move => {
            current.current.position_x_milli = (current.original.position_x_milli
                + (delta_x * 1_000.0 / bounds.width()).round() as i32)
                .clamp(-1_000, 1_000);
            current.current.position_y_milli = (current.original.position_y_milli
                + (delta_y * 1_000.0 / bounds.height()).round() as i32)
                .clamp(-1_000, 1_000);
        }
        PreviewElementDragKind::Resize => {
            if let Some(mut blur)=current.original.region_blur {
                current.current.scale_milli=(f64::from(current.original.scale_milli)+delta_x*2000.0/bounds.width()).round().clamp(1.0,1000.0) as u16;
                blur.height_milli=(f64::from(blur.height_milli)+delta_y*2000.0/bounds.height()).round().clamp(1.0,1000.0) as u16;
                current.current.region_blur=Some(blur);
            } else {
            let angle = (f64::from(current.original.rotation_milli_degrees) / 1000.0).to_radians();
            let (sin, cos) = angle.sin_cos();
            current.current.scale_milli = resized_element_scale(
                current.original.scale_milli,
                current.initial_width,
                current.initial_height,
                cos * delta_x + sin * delta_y,
                -sin * delta_x + cos * delta_y,
            );
            }
        }
    }
    current.current.constrain_blur_position();
    element_editor::set_visual_preview(&current.clip_id, current.current, false);
    drag.set(Some(current));
}

pub(super) fn resized_element_scale(
    original: u16,
    width: f64,
    height: f64,
    dx: f64,
    dy: f64,
) -> u16 {
    let (width, height) = (width.max(1.0), height.max(1.0));
    let ratio = 1.0 + 2.0 * (width * dx + height * dy) / (width * width + height * height);
    (f64::from(original) * ratio)
        .round()
        .clamp(1.0, f64::from(u16::MAX)) as u16
}

pub(super) fn finish_preview_element_drag(
    mut drag: Signal<Option<PreviewElementDrag>>,
    clip_id: &str,
    pointer_id: i32,
    on_edit: EventHandler<EditOperation>,
) {
    let Some(current) = drag.read().clone() else {
        return;
    };
    if !current.accepts_pointer(clip_id, pointer_id) {
        return;
    }
    // Mark the gesture finished before releasing capture: lostpointercapture
    // may run immediately and must not submit a second edit.
    let mut committed = current.clone();
    committed.committing = true;
    drag.set(Some(committed.clone()));
    if let Some(element) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id(&preview_element_id(clip_id)))
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = element.release_pointer_capture(pointer_id);
    }
    if current.current == current.original {
        drag.set(None);
        element_editor::clear_visual_preview(clip_id);
        return;
    }
    let mut visual = current.current;
    visual.animation_duration_ticks = visual.animation_duration_ticks.min(current.clip_duration);
    element_editor::set_visual_preview(&current.clip_id, visual, true);
    on_edit.call(EditOperation::PatchElementVisual {
        clip_id: current.clip_id,
        patch: kelios_project::ElementVisualPatch::between(current.original, visual),
    });
}
