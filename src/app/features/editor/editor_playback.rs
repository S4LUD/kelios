use super::*;

/// Capture before changing maximize state so restore and interrupted toggles
/// start from the actual visible bounds, without touching playback state.
pub(super) fn capture_editor_layout_transition(selector: &str) -> Option<serde_json::Value> {
    let element = web_sys::window()?
        .document()?
        .query_selector(selector)
        .ok()??;
    let rect = element.get_bounding_client_rect();
    let generation = element
        .get_attribute("data-layout-transition")
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0)
        .wrapping_add(1)
        .to_string();
    element
        .set_attribute("data-layout-transition", &generation)
        .ok()?;
    Some(serde_json::json!({
        "selector": selector, "generation": generation,
        "from": {"left": rect.left(), "top": rect.top(), "width": rect.width(), "height": rect.height()}
    }))
}

pub(super) fn animate_editor_layout_transition(config: Option<serde_json::Value>) {
    let Some(config) = config else {
        return;
    };
    spawn(async move {
        next_animation_frame().await;
        let evaluator = document::eval(include_str!(
            "../../../../assets/editor-layout-transition.js"
        ));
        let _ = evaluator.send(config);
        let _ = evaluator.await;
    });
}

/// Keep both floating panels beside the rendered preview on wide layouts,
/// including ultrawide displays. Only layout CSS variables are changed.
pub(super) fn position_editor_assistant_panel() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let Some(document) = window.document() else {
        return;
    };
    let Ok(Some(workspace)) = document.query_selector(".editor-upper-workspace") else {
        return;
    };
    let Ok(Some(preview)) = workspace.query_selector(".editor-preview:not(.fullscreen)") else {
        return;
    };
    let Some(workspace) = workspace.dyn_ref::<web_sys::HtmlElement>() else {
        return;
    };
    let wide = window
        .inner_width()
        .ok()
        .and_then(|v| v.as_f64())
        .is_some_and(|width| width >= 1600.0);
    let workspace_rect = workspace.get_bounding_client_rect();
    let preview_rect = preview.get_bounding_client_rect();
    for (selector, property, left) in [
        (".editor-panel-slot-left", "--editor-tools-inset", true),
        (".editor-panel-slot-right", "--editor-ai-inset", false),
    ] {
        let Ok(Some(panel)) = workspace.query_selector(selector) else {
            continue;
        };
        let inset = if wide {
            let clearance = if left {
                preview_rect.left() - workspace_rect.left()
            } else {
                workspace_rect.right() - preview_rect.right()
            };
            (clearance - panel.get_bounding_client_rect().width() - 20.0).max(0.0)
        } else {
            0.0
        };
        let value = format!("{inset:.2}px");
        if workspace
            .style()
            .get_property_value(property)
            .ok()
            .as_deref()
            != Some(value.as_str())
        {
            let _ = workspace.style().set_property(property, &value);
        }
    }
}

/// Only native-generated PNG data URIs are used for proposal-only assets.
/// Ordinary recording/media paths retain the existing file protocol resolver.
pub(super) fn editor_asset_source(path: &str) -> String {
    if path.starts_with("data:image/png;base64,") {
        path.to_owned()
    } else {
        convert_file_src(path)
    }
}

pub(super) static POINTER_ARROW_ASSET: Asset = asset!("/assets/cursors/mouse-pointer-2.svg");
static POINTER_HAND_ASSET: Asset = asset!("/assets/cursors/pointer.svg");
static POINTER_GRABBING_ASSET: Asset = asset!("/assets/cursors/hand-grab.svg");
static POINTER_PENCIL_ASSET: Asset = asset!("/assets/cursors/pencil.svg");
static POINTER_IBEAM_ASSET: Asset = asset!("/assets/cursors/text-cursor.svg");

pub(super) fn editor_preview_slot_media(slot_id: &str) -> Option<web_sys::HtmlMediaElement> {
    web_sys::window()?
        .document()?
        .get_element_by_id(slot_id)?
        .dyn_into::<web_sys::HtmlMediaElement>()
        .ok()
}

pub(super) fn editor_preview_media() -> Option<web_sys::HtmlMediaElement> {
    web_sys::window()?
        .document()?
        .query_selector("[data-editor-video-active=\"true\"]")
        .ok()??
        .dyn_into::<web_sys::HtmlMediaElement>()
        .ok()
}

pub(super) fn editor_preview_next_media() -> Option<web_sys::HtmlMediaElement> {
    web_sys::window()?
        .document()?
        .query_selector("[data-editor-video-active=\"false\"][src]")
        .ok()??
        .dyn_into::<web_sys::HtmlMediaElement>()
        .ok()
}

pub(super) fn editor_preview_camera() -> Option<web_sys::HtmlMediaElement> {
    web_sys::window()?
        .document()?
        .get_element_by_id("editor-preview-camera")?
        .dyn_into::<web_sys::HtmlMediaElement>()
        .ok()
}

pub(super) fn apply_editor_auto_zoom(
    plan: Option<&kelios_project::AutoZoomPlan>,
    ticks_per_second: u32,
    timeline_seconds: f64,
) {
    let Some(media) = editor_preview_media() else {
        return;
    };
    let ticks = (timeline_seconds.max(0.0) * f64::from(ticks_per_second.max(1))).round() as u64;
    let zoom = plan
        .map(|plan| plan.transform_at(ticks))
        .unwrap_or_default();
    let x = editor_media_number(&media, "data-position-x-percent");
    let y = editor_media_number(&media, "data-position-y-percent");
    let scale = editor_media_number(&media, "data-visual-scale") * zoom.scale;
    let Ok(element) = media.dyn_into::<web_sys::HtmlElement>() else {
        return;
    };
    let style = element.style();
    if let Some(content)=web_sys::window().and_then(|window|window.document()).and_then(|document|document.get_element_by_id("editor-preview-content")).and_then(|element|element.dyn_into::<web_sys::HtmlElement>().ok()) {
        let _=content.style().set_property("--transition-zoom",&zoom.scale.to_string());
        let _=content.style().set_property("--transition-focus",&format!("{}% {}%",zoom.focus_x*100.0,zoom.focus_y*100.0));
    }
    let _ = style.set_property(
        "transform-origin",
        &format!("{:.3}% {:.3}%", zoom.focus_x * 100.0, zoom.focus_y * 100.0),
    );
    let _ = style.set_property(
        "transform",
        &format!("translate({x:.2}%, {y:.2}%) scale({scale:.5})"),
    );
}

pub(super) fn apply_editor_pointer_overlay(
    enabled: bool,
    baked_cursor: bool,
    cursor_size_percent: u16,
    interactions: &[kelios_project::InteractionEvent],
    plan: Option<&kelios_project::AutoZoomPlan>,
    ticks_per_second: u32,
    timeline_seconds: f64,
) {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    if !enabled {
        if let Some(cursor) = document
            .get_element_by_id("editor-pointer-cursor")
            .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
        {
            let _ = cursor.style().set_property("display", "none");
        }
        for index in 0..4 {
            if let Some(ripple) = document
                .get_element_by_id(&format!("editor-click-ripple-{index}"))
                .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
            {
                let _ = ripple.style().set_property("display", "none");
            }
        }
        return;
    }
    let ticks = (timeline_seconds.max(0.0) * f64::from(ticks_per_second.max(1))).round() as u64;
    let zoom = plan
        .map(|plan| plan.transform_at(ticks))
        .unwrap_or_default();
    let preview_scale = editor_pointer_preview_scale(&document);
    if baked_cursor
        && let Some(cursor) = document
            .get_element_by_id("editor-pointer-cursor")
            .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = cursor.style().set_property("display", "none");
    } else if let Some(cursor) = document
        .get_element_by_id("editor-pointer-cursor")
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let sample = kelios_project::interpolated_cursor_at(interactions, ticks);
        if let Some(sample) =
            sample.filter(|sample| sample.cursor != kelios_project::CursorAppearance::Hidden)
        {
            let (x, y) = mapped_normalized_pointer_position(sample.x, sample.y, zoom);
            let (source, hotspot_x, hotspot_y) = pointer_asset(sample.cursor);
            let _ = cursor.set_attribute("src", &source.to_string());
            let style = cursor.style();
            let _ = style.set_property("display", "block");
            let _ = style.set_property("left", &format!("{:.4}%", x * 100.0));
            let _ = style.set_property("top", &format!("{:.4}%", y * 100.0));
            let pointer_scale = zoom.scale * preview_scale * kelios_project::cursor_size_scale(cursor_size_percent);
            let cursor_size = 32.0 * pointer_scale;
            let _ = style.set_property("width", &format!("{cursor_size:.3}px"));
            let _ = style.set_property("height", &format!("{cursor_size:.3}px"));
            let _ = style.set_property(
                "transform",
                &format!(
                    "translate(-{:.3}px, -{:.3}px)",
                    f64::from(hotspot_x) * pointer_scale,
                    f64::from(hotspot_y) * pointer_scale
                ),
            );
        } else {
            let _ = cursor.style().set_property("display", "none");
        }
    }

    let active_clicks = interactions
        .iter()
        .rev()
        .filter(|event| {
            event.kind == kelios_project::InteractionKind::Click
                && event.at_ticks <= ticks
                && ticks.saturating_sub(event.at_ticks) <= 450_000
        })
        .take(4)
        .collect::<Vec<_>>();
    for index in 0..4 {
        let Some(ripple) = document
            .get_element_by_id(&format!("editor-click-ripple-{index}"))
            .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
        else {
            continue;
        };
        let Some(click) = active_clicks.get(index).copied() else {
            let _ = ripple.style().set_property("display", "none");
            continue;
        };
        let progress = ticks.saturating_sub(click.at_ticks) as f64 / 450_000.0;
        let eased = 1.0 - (1.0 - progress).powi(3);
        let diameter = (10.0 + 34.0 * eased) * 2.0 * preview_scale;
        let (x, y) = mapped_pointer_position(click, zoom);
        let style = ripple.style();
        let _ = style.set_property("display", "block");
        let _ = style.set_property("left", &format!("{:.4}%", x * 100.0));
        let _ = style.set_property("top", &format!("{:.4}%", y * 100.0));
        let _ = style.set_property("width", &format!("{diameter:.2}px"));
        let _ = style.set_property("height", &format!("{diameter:.2}px"));
        let _ = style.set_property("border-width", &format!("{:.2}px", 3.0 * preview_scale));
        let _ = style.set_property(
            "box-shadow",
            &format!("0 0 0 {:.2}px rgba(10, 10, 10, .7)", 1.5 * preview_scale),
        );
        let _ = style.set_property("opacity", &format!("{:.4}", 1.0 - progress));
    }
}

pub(super) fn apply_editor_caption_overlay(project: &ProjectManifest, timeline_seconds: f64) {
    let Some(caption) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("editor-preview-caption"))
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    else {
        return;
    };
    let text = if project.captions_enabled {
        let ticks = (timeline_seconds.max(0.0)
            * f64::from(project.timebase.ticks_per_second.max(1)))
        .round() as u64;
        project
            .transcripts
            .first()
            .and_then(|transcript| {
                transcript
                    .segments
                    .iter()
                    .find(|segment| segment.start_ticks <= ticks && ticks < segment.end_ticks)
            })
            .map(|segment| segment.text())
    } else {
        None
    };
    let visible = text.as_ref().is_some_and(|text| !text.is_empty());
    if caption.text_content() != text {
        caption.set_text_content(text.as_deref());
    }
    let _ = caption
        .style()
        .set_property("display", if visible { "block" } else { "none" });
}

fn editor_pointer_preview_scale(document: &web_sys::Document) -> f64 {
    let Some(stage) = document.get_element_by_id("editor-preview-content") else {
        return 1.0;
    };
    let Some(video) =
        editor_preview_media().and_then(|media| media.dyn_into::<web_sys::HtmlVideoElement>().ok())
    else {
        return 1.0;
    };
    let video_width = f64::from(video.video_width());
    let video_height = f64::from(video.video_height());
    if video_width <= 0.0 || video_height <= 0.0 {
        return 1.0;
    }
    let scale = (f64::from(stage.client_width()) / video_width)
        .min(f64::from(stage.client_height()) / video_height);
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}

fn mapped_pointer_position(
    event: &kelios_project::InteractionEvent,
    zoom: kelios_project::AutoZoomTransform,
) -> (f64, f64) {
    mapped_normalized_pointer_position(
        f64::from(event.x) / 10_000.0,
        f64::from(event.y) / 10_000.0,
        zoom,
    )
}

fn mapped_normalized_pointer_position(
    x: f64,
    y: f64,
    zoom: kelios_project::AutoZoomTransform,
) -> (f64, f64) {
    (
        zoom.focus_x + (x - zoom.focus_x) * zoom.scale,
        zoom.focus_y + (y - zoom.focus_y) * zoom.scale,
    )
}

fn pointer_asset(appearance: kelios_project::CursorAppearance) -> (Asset, u8, u8) {
    match appearance {
        kelios_project::CursorAppearance::Arrow => (POINTER_ARROW_ASSET, 5, 5),
        kelios_project::CursorAppearance::Hand => (POINTER_HAND_ASSET, 11, 3),
        kelios_project::CursorAppearance::Grabbing => (POINTER_GRABBING_ASSET, 16, 16),
        kelios_project::CursorAppearance::Pencil => (POINTER_PENCIL_ASSET, 3, 29),
        kelios_project::CursorAppearance::IBeam => (POINTER_IBEAM_ASSET, 16, 16),
        kelios_project::CursorAppearance::Hidden => (POINTER_ARROW_ASSET, 0, 0),
    }
}

fn fitted_preview_canvas(width: f64, height: f64, aspect: f64) -> (f64, f64) {
    if width / height > aspect {
        (height * aspect, height)
    } else {
        (width, width / aspect)
    }
}

#[cfg(test)]
mod preview_geometry_tests {
    use super::fitted_preview_canvas;

    #[test]
    fn canvas_fills_remaining_workspace_without_overflow_or_distortion() {
        // Open/closed dock, normal/minimized timeline, and compact window.
        for (width, height) in [(1468.0, 858.0), (1828.0, 858.0), (1468.0, 626.0), (680.0, 300.0)] {
            for aspect in [16.0 / 9.0, 1.0, 9.0 / 16.0] {
                let (w, h) = fitted_preview_canvas(width, height, aspect);
                assert!(w <= width + 0.001 && h <= height + 0.001);
                assert!((w / h - aspect).abs() < 0.000001);
                assert!((w - width).abs() < 0.001 || (h - height).abs() < 0.001);
            }
        }
        let (w, _) = fitted_preview_canvas(1468.0, 858.0, 16.0 / 9.0);
        assert_eq!(w, 1468.0, "Open dock must not leave the obsolete 57vw width cap");
    }
}

pub(super) fn position_editor_camera_overlay() {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Some(stage) = document
        .query_selector(".editor-preview-stage")
        .ok()
        .flatten()
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    else {
        return;
    };
    let Some(canvas) = document
        .get_element_by_id("editor-preview-canvas")
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    else {
        return;
    };
    let Some(content) = document
        .get_element_by_id("editor-preview-content")
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    else {
        return;
    };
    let Some((video_width, video_height)) = editor_preview_media()
        .and_then(|media| media.dyn_into::<web_sys::HtmlVideoElement>().ok())
        .map(|video| {
            (
                f64::from(video.video_width()),
                f64::from(video.video_height()),
            )
        })
        .or_else(|| {
            document
                .query_selector("#editor-preview-content > img.editor-preview-media")
                .ok()
                .flatten()
                .and_then(|element| element.dyn_into::<web_sys::HtmlImageElement>().ok())
                .map(|image| {
                    (
                        f64::from(image.natural_width()),
                        f64::from(image.natural_height()),
                    )
                })
        })
        .or_else(||canvas.get_attribute("data-source-aspect")
            .and_then(|value|value.parse::<f64>().ok())
            .filter(|aspect|aspect.is_finite() && *aspect>0.0)
            .map(|aspect|(aspect,1.0)))
    else {
        return;
    };
    let stage_bounds = stage.get_bounding_client_rect();
    let stage_width = stage_bounds.width();
    let stage_height = stage_bounds.height();
    if stage_width <= 0.0 || stage_height <= 0.0 || video_width <= 0.0 || video_height <= 0.0 {
        return;
    }
    let canvas_aspect = canvas
        .get_attribute("data-canvas-aspect")
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(video_width / video_height);
    let (canvas_width, canvas_height) = fitted_preview_canvas(stage_width, stage_height, canvas_aspect);
    let (mark_size, mark_inset) = kelios_project::export_watermark_layout(canvas_width, canvas_height);
    let _ = canvas.style().set_property("--export-mark-size", &format!("{mark_size:.3}px"));
    let _ = canvas.style().set_property("--export-mark-inset", &format!("{mark_inset:.3}px"));
    let _ = canvas
        .style()
        .set_property("width", &format!("{canvas_width:.2}px"));
    let _ = canvas
        .style()
        .set_property("height", &format!("{canvas_height:.2}px"));
    let padding_percent = canvas
        .get_attribute("data-canvas-padding")
        .and_then(|value| value.parse::<f64>().ok())
        .unwrap_or_default()
        .clamp(0.0, 20.0);
    let padding = canvas_width.min(canvas_height) * padding_percent / 100.0;
    let available_width = (canvas_width - padding * 2.0).max(1.0);
    let available_height = (canvas_height - padding * 2.0).max(1.0);
    let video_aspect = canvas
        .get_attribute("data-source-aspect")
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(video_width / video_height);
    let (content_width, content_height) = if available_width / available_height > video_aspect {
        (available_height * video_aspect, available_height)
    } else {
        (available_width, available_width / video_aspect)
    };
    let _ = content
        .style()
        .set_property("width", &format!("{content_width:.2}px"));
    let _ = content
        .style()
        .set_property("height", &format!("{content_height:.2}px"));
    let inset_x = 0.0;
    let inset_y = 0.0;
    let camera_width = (content_width * 0.24)
        .clamp(120.0_f64.min(content_width * 0.4), 320.0)
        .min(content_width * 0.4);
    let camera_max_height = content_height * 0.34;
    let caption_size = (content_height * 0.05).max(10.0);
    let style = content.style();
    let _ = style.set_property("--preview-content-width", &format!("{content_width:.2}px"));
    let _ = style.set_property("--preview-content-height", &format!("{content_height:.2}px"));
    let _ = style.set_property("--preview-inset-x", &format!("{inset_x:.2}px"));
    let _ = style.set_property("--preview-inset-y", &format!("{inset_y:.2}px"));
    let _ = style.set_property("--preview-camera-width", &format!("{camera_width:.2}px"));
    let _ = style.set_property(
        "--preview-camera-max-height",
        &format!("{camera_max_height:.2}px"),
    );
    let _ = style.set_property("--preview-caption-size", &format!("{caption_size:.2}px"));
}

pub(super) fn freeze_editor_preview_frame() {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Some(video) = document
        .query_selector("[data-editor-video-active=\"true\"]")
        .ok()
        .flatten()
        .and_then(|element| element.dyn_into::<web_sys::HtmlVideoElement>().ok())
    else {
        return;
    };
    if video.video_width() == 0 || video.video_height() == 0 {
        return;
    }
    let Some(canvas) = document
        .get_element_by_id("editor-preview-freeze-frame")
        .and_then(|element| element.dyn_into::<web_sys::HtmlCanvasElement>().ok())
    else {
        return;
    };
    canvas.set_width(video.video_width());
    canvas.set_height(video.video_height());
    let Ok(Some(context)) = canvas.get_context("2d") else {
        return;
    };
    let Ok(context) = context.dyn_into::<web_sys::CanvasRenderingContext2d>() else {
        return;
    };
    let adjusted = document
        .get_element_by_id("editor-preview-adjusted-frame")
        .and_then(|element| element.dyn_into::<web_sys::HtmlCanvasElement>().ok())
        .filter(|canvas| {
            canvas.style().get_property_value("display").ok().as_deref() == Some("block")
                && canvas.width() > 0
        });
    let drawn = if let Some(adjusted) = adjusted {
        context.draw_image_with_html_canvas_element(&adjusted, 0.0, 0.0)
    } else {
        context.draw_image_with_html_video_element(&video, 0.0, 0.0)
    };
    if drawn.is_err() {
        return;
    }
    if let Some(style) = video.get_attribute("style") {
        let _ = canvas.set_attribute("style", &style);
    }
    canvas.set_class_name("editor-preview-freeze-frame visible");
    let _ = canvas.set_attribute("data-release-frames", "2");
}

pub(super) fn release_editor_preview_frame(media: &web_sys::HtmlMediaElement) {
    if editor_replay_pending() || media.seeking() || media.ended() || media
        .get_attribute("class")
        .is_some_and(|classes| classes.contains("editor-preview-media-buffered"))
        || media.ready_state() < 2
    {
        return;
    }
    let Some(canvas) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("editor-preview-freeze-frame"))
        .and_then(|element| element.dyn_into::<web_sys::HtmlCanvasElement>().ok())
    else {
        return;
    };
    if canvas.class_name() != "editor-preview-freeze-frame visible" {
        return;
    }
    let remaining = canvas
        .get_attribute("data-release-frames")
        .and_then(|value| value.parse::<u8>().ok())
        .unwrap_or(0);
    if remaining == 0 {
        canvas.set_class_name("editor-preview-freeze-frame");
        let _ = canvas.remove_attribute("style");
    } else {
        let _ = canvas.set_attribute("data-release-frames", &(remaining - 1).to_string());
    }
}

pub(super) fn editor_replay_pending()->bool {
    web_sys::window().and_then(|window|window.document()).and_then(|document|document.get_element_by_id("editor-video-preview"))
        .is_some_and(|root|root.has_attribute("data-replay-pending"))
}

#[derive(Clone,Copy)]
pub(super) struct EditorPlaybackFeedback {pub error:Signal<String>}

fn preview_replay_requested(duration:f64,timeline:f64,playhead:f64)->bool {
    duration.is_finite()&&duration>0.0&&(timeline>=duration-0.001||playhead>=duration-0.001)
}

fn replay_frame_ready(expected_clip:&str,actual_clip:&str,ready_state:u16,seeking:bool,ended:bool,current:f64,source_start:f64)->bool {
    expected_clip==actual_clip && ready_state>=2 && !seeking && !ended && current.is_finite() && (current-source_start).abs()<=0.08
}

fn restart_editor_preview(mut playing:Signal<bool>,mut playhead:Signal<f64>) {
    let feedback=try_consume_context::<EditorPlaybackFeedback>();
    let Some(root)=web_sys::window().and_then(|window|window.document()).and_then(|document|document.get_element_by_id("editor-video-preview"))else{return;};
    // Capture before changing the playhead/source or requesting an ended media
    // element to play (which can implicitly rewind it outside retained trims).
    freeze_editor_preview_frame();
    let generation=root.get_attribute("data-replay-generation").and_then(|value|value.parse::<u64>().ok()).unwrap_or(0).wrapping_add(1).to_string();
    let _=root.set_attribute("data-replay-generation",&generation);
    let _=root.set_attribute("data-replay-pending",&generation);
    let owner=root.get_attribute("data-project-owner");
    let expected=root.get_attribute("data-replay-video-id").unwrap_or_default();
    let expected_image=root.get_attribute("data-replay-image-id").unwrap_or_default();
    if let Some(media)=editor_preview_media(){let _=media.pause();}
    if let Some(media)=editor_preview_next_media(){let _=media.pause();}
    playhead.set(0.0);playing.set(true);
    seek_editor_media_to_timeline(0.0,false);
    dioxus::dioxus_core::Runtime::current().in_scope(playing.origin_scope(),||{spawn(async move {
        let started=js_sys::Date::now();let mut ready_frames=0;
        loop {
            next_animation_frame().await;
            if !root.is_connected()||root.get_attribute("data-replay-pending").as_deref()!=Some(generation.as_str()){return;}
            if root.get_attribute("data-project-owner")!=owner || root.get_attribute("data-replay-video-id").unwrap_or_default()!=expected || root.get_attribute("data-replay-image-id").unwrap_or_default()!=expected_image || !playing() || playhead().abs()>0.001 {
                let _=root.remove_attribute("data-replay-pending");clear_editor_preview_freeze();return;
            }
            let media=editor_preview_media();
            let ready=if !expected_image.is_empty(){web_sys::window().and_then(|window|window.document()).and_then(|document|document.query_selector("#editor-preview-content > img.editor-preview-media").ok().flatten()).and_then(|image|image.dyn_into::<web_sys::HtmlImageElement>().ok()).is_some_and(|image|image.get_attribute("data-clip-id").as_deref()==Some(expected_image.as_str())&&image.complete()&&image.natural_width()>0)}
                else if expected.is_empty(){true}else{media.as_ref().is_some_and(|media|replay_frame_ready(&expected,&media.get_attribute("data-clip-id").unwrap_or_default(),media.ready_state(),media.seeking(),media.ended(),media.current_time(),editor_media_number(media,"data-source-start")))};
            ready_frames=if ready{ready_frames+1}else{0};
            if ready_frames>=2 {
                let _=root.remove_attribute("data-replay-pending");
                seek_editor_media_to_timeline(0.0,true);
                if let Some(media)=media {if !expected.is_empty(){let _=media.play();}}
                if expected.is_empty(){clear_editor_preview_freeze();}
                return;
            }
            if js_sys::Date::now()-started>10_000.0 {
                let _=root.remove_attribute("data-replay-pending");playing.set(false);clear_editor_preview_freeze();
                if let Some(mut feedback)=feedback{feedback.error.set("Could not prepare the first preview frame. Check that the source is available and try Play again.".into());}return;
            }
        }
    });});
}

fn clear_editor_preview_freeze(){
    if let Some(canvas)=web_sys::window().and_then(|window|window.document()).and_then(|document|document.get_element_by_id("editor-preview-freeze-frame")){
        canvas.set_class_name("editor-preview-freeze-frame");let _=canvas.remove_attribute("style");
    }
}

pub(super) fn editor_preview_master_audio() -> Option<web_sys::HtmlMediaElement> {
    let document = web_sys::window()?.document()?;
    let elements = document.query_selector_all(".editor-preview-audio").ok()?;
    let mut fallback = None;
    for index in 0..elements.length() {
        let Some(audio) = elements
            .item(index)
            .and_then(|node| node.dyn_into::<web_sys::HtmlMediaElement>().ok())
        else {
            continue;
        };
        if audio.get_attribute("data-muted").as_deref() == Some("true")
            || audio.get_attribute("data-active").as_deref() != Some("true")
        {
            continue;
        }
        if !audio.paused() && !audio.ended() {
            return Some(audio);
        }
        if fallback.is_none() {
            fallback = Some(audio);
        }
    }
    fallback
}

pub(super) fn editor_audio_timeline_seconds(audio: &web_sys::HtmlMediaElement) -> f64 {
    let timeline_start = editor_media_number(audio, "data-timeline-start");
    let timeline_end = editor_media_number(audio, "data-timeline-end");
    let source_start = editor_media_number(audio, "data-source-start");
    (timeline_start + (audio.current_time() - source_start).max(0.0) / editor_media_rate(audio))
        .clamp(timeline_start, timeline_end)
}

pub(super) fn editor_playback_timeline_seconds() -> Option<f64> {
    editor_preview_master_audio()
        .filter(|audio| !audio.ended())
        .map(|audio| editor_audio_timeline_seconds(&audio))
        .or_else(|| editor_preview_media().filter(|media| {
            !media.ended() && (media.get_attribute("data-has-next").as_deref() == Some("true")
                || editor_media_timeline_seconds(media) < editor_media_number(media,"data-timeline-end"))
        }).map(|media| editor_media_timeline_seconds(&media)))
}

pub(super) fn sync_editor_audio_tail(timeline: f64) {
    if let Some(cover) = web_sys::window().and_then(|w|w.document())
        .and_then(|d|d.get_element_by_id("editor-preview-audio-tail"))
        .and_then(|e|e.dyn_into::<web_sys::HtmlElement>().ok()) {
        let end = cover.get_attribute("data-video-end").and_then(|v|v.parse::<f64>().ok()).unwrap_or(f64::INFINITY);
        let _=cover.style().set_property("display",if timeline >= end {"block"}else{"none"});
    }
}

pub(super) fn advance_editor_visual_boundary(
    timeline_seconds: f64,
    mut active_video_slot: Signal<bool>,
) -> Option<f64> {
    let media = editor_preview_media()?;
    let next = editor_preview_next_media()?;
    let timeline_end = editor_media_number(&media, "data-timeline-end");
    if timeline_seconds < timeline_end {
        return None;
    }

    let next_duration = editor_media_number(&next, "data-duration");
    let overshoot = (timeline_seconds - timeline_end).clamp(0.0, next_duration.max(0.0));
    let next_source_start = editor_media_number(&next, "data-source-start");
    let desired_source = next_source_start + overshoot * editor_media_rate(&next);
    if (next.current_time() - desired_source).abs() > 0.035 {
        let _ = next.set_attribute("data-ready", "false");
        let _ = next.remove_attribute("data-handoff");
        let _ = next.set_attribute(
            "class",
            "editor-preview-media editor-preview-media-buffered",
        );
        next.set_current_time(desired_source);
        return None;
    }
    if next.get_attribute("data-ready").as_deref() != Some("true") || next.ready_state() < 2 {
        return None;
    }

    if next.get_attribute("data-handoff").as_deref() != Some("primed") {
        // `visibility: hidden` videos are not reliably painted by WebView2 even when
        // HAVE_CURRENT_DATA is reported. Composite one decoded frame underneath the
        // outgoing clip first, then promote it on the next animation frame.
        let _ = next.play();
        let _ = next.set_attribute(
            "class",
            "editor-preview-media editor-preview-media-underlay",
        );
        let _ = next.set_attribute("data-handoff", "primed");
        return None;
    }

    // Audio is deliberately untouched here: visual cuts must never restart the
    // continuous clock.
    freeze_editor_preview_frame();
    let _ = next.remove_attribute("data-handoff");
    let _ = next.set_attribute("class", "editor-preview-media");
    let _ = media.set_attribute(
        "class",
        "editor-preview-media editor-preview-media-buffered",
    );
    let _ = media.set_attribute("data-editor-video-active", "false");
    let _ = next.set_attribute("data-editor-video-active", "true");
    active_video_slot.set(!active_video_slot());
    Some(timeline_seconds)
}

pub(super) fn sync_editor_preview_video(timeline_seconds: f64) {
    sync_editor_audio_tail(timeline_seconds);
    position_editor_camera_overlay();
    sync_editor_preview_camera(timeline_seconds);
    sync_editor_preview_overlays(timeline_seconds);
    let Some(media) = editor_preview_media() else {
        return;
    };
    let timeline_start = editor_media_number(&media, "data-timeline-start");
    let timeline_end = editor_media_number(&media, "data-timeline-end");
    if timeline_seconds < timeline_start || timeline_seconds >= timeline_end {
        if timeline_seconds >= timeline_end && media.get_attribute("data-has-next").as_deref() != Some("true") {
            let _=media.pause();
        }
        media.set_playback_rate(editor_media_rate(&media));
        return;
    }
    release_editor_preview_frame(&media);

    let video_timeline = editor_media_timeline_seconds(&media);
    let drift = timeline_seconds - video_timeline;
    if drift.abs() > 0.25 {
        let source_start = editor_media_number(&media, "data-source-start");
        media.set_current_time(
            source_start + (timeline_seconds - timeline_start) * editor_media_rate(&media),
        );
        media.set_playback_rate(editor_media_rate(&media));
    } else {
        // Correct small decoder drift gradually. The audio clock is never rate-shifted,
        // so cut boundaries cannot create an audible pitch change or crack.
        let rate = editor_media_rate(&media);
        media.set_playback_rate(rate * (1.0 + drift * 0.12).clamp(0.98, 1.02));
    }
}

fn sync_editor_preview_overlays(timeline_seconds: f64) {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Ok(elements) = document.query_selector_all("video.editor-preview-overlay-media") else {
        return;
    };
    for index in 0..elements.length() {
        let Some(media) = elements
            .item(index)
            .and_then(|node| node.dyn_into::<web_sys::HtmlMediaElement>().ok())
        else {
            continue;
        };
        let start = editor_media_number(&media, "data-timeline-start");
        let end = editor_media_number(&media, "data-timeline-end");
        if timeline_seconds < start || timeline_seconds >= end {
            let _ = media.pause();
            continue;
        }
        let current = editor_media_timeline_seconds(&media);
        let drift = timeline_seconds - current;
        if drift.abs() > 0.2 {
            media.set_current_time(
                editor_media_number(&media, "data-source-start")
                    + (timeline_seconds - start) * editor_media_rate(&media),
            );
            media.set_playback_rate(editor_media_rate(&media));
        } else {
            media.set_playback_rate(
                editor_media_rate(&media) * (1.0 + drift * 0.12).clamp(0.98, 1.02),
            );
        }
        if media.paused() && !media.ended() {
            let _ = media.play();
        }
    }
}

pub(super) fn sync_editor_preview_camera(timeline_seconds: f64) {
    let Some(camera) = editor_preview_camera() else {
        return;
    };
    let timeline_start = editor_media_number(&camera, "data-timeline-start");
    let timeline_end = editor_media_number(&camera, "data-timeline-end");
    if camera.get_attribute("data-playback-enabled").as_deref() != Some("true")
        || timeline_seconds < timeline_start
        || timeline_seconds >= timeline_end
    {
        let _ = camera.pause();
        return;
    }
    let camera_timeline = editor_media_timeline_seconds(&camera);
    let drift = timeline_seconds - camera_timeline;
    if drift.abs() > 0.25 {
        let source_start = editor_media_number(&camera, "data-source-start");
        camera.set_current_time(
            source_start + (timeline_seconds - timeline_start) * editor_media_rate(&camera),
        );
        camera.set_playback_rate(editor_media_rate(&camera));
    } else {
        camera
            .set_playback_rate(editor_media_rate(&camera) * (1.0 + drift * 0.12).clamp(0.98, 1.02));
    }
    if camera.paused() && !camera.ended() {
        let _ = camera.play();
    }
}

pub(super) fn editor_media_number(media: &web_sys::HtmlMediaElement, name: &str) -> f64 {
    media
        .get_attribute(name)
        .and_then(|value| value.parse::<f64>().ok())
        .unwrap_or(0.0)
}

pub(super) fn editor_media_timeline_seconds(media: &web_sys::HtmlMediaElement) -> f64 {
    let timeline_start = editor_media_number(media, "data-timeline-start");
    let timeline_end = editor_media_number(media, "data-timeline-end");
    let source_start = editor_media_number(media, "data-source-start");
    (timeline_start + (media.current_time() - source_start).max(0.0) / editor_media_rate(media))
        .clamp(timeline_start, timeline_end)
}

fn editor_media_rate(media: &web_sys::HtmlMediaElement) -> f64 {
    let source_duration = editor_media_number(media, "data-source-duration");
    let duration = editor_media_number(media, "data-duration");
    if source_duration > 0.0 && duration > 0.0 {
        source_duration / duration
    } else {
        1.0
    }
}

pub(super) fn seek_editor_media_to_timeline(timeline_seconds: f64, playing: bool) {
    let playing=playing&&!editor_replay_pending();
    sync_editor_audio_tail(timeline_seconds);
    if let Some(media) = editor_preview_media() {
        let timeline_start = editor_media_number(&media, "data-timeline-start");
        let timeline_end = editor_media_number(&media, "data-timeline-end");
        if timeline_seconds >= timeline_start && timeline_seconds <= timeline_end {
            let source_start = editor_media_number(&media, "data-source-start");
            let target=source_start+(timeline_seconds-timeline_start)*editor_media_rate(&media);
            if (media.current_time()-target).abs()>0.001 {media.set_current_time(target);}
            media.set_playback_rate(editor_media_rate(&media));
        }
    }
    if let Some(camera) = editor_preview_camera() {
        let camera_start = editor_media_number(&camera, "data-timeline-start");
        let camera_end = editor_media_number(&camera, "data-timeline-end");
        if timeline_seconds >= camera_start && timeline_seconds <= camera_end {
            let source_start = editor_media_number(&camera, "data-source-start");
            camera.set_current_time(
                source_start + (timeline_seconds - camera_start) * editor_media_rate(&camera),
            );
            camera.set_playback_rate(editor_media_rate(&camera));
            if playing && camera.paused() && !camera.ended() {
                let _ = camera.play();
            }
        } else {
            let _ = camera.pause();
        }
    }
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        sync_editor_preview_audio(timeline_seconds, playing, true);
        return;
    };
    if let Ok(elements) = document.query_selector_all("video.editor-preview-overlay-media") {
        for index in 0..elements.length() {
            let Some(media) = elements
                .item(index)
                .and_then(|node| node.dyn_into::<web_sys::HtmlMediaElement>().ok())
            else {
                continue;
            };
            let start = editor_media_number(&media, "data-timeline-start");
            let end = editor_media_number(&media, "data-timeline-end");
            if timeline_seconds >= start && timeline_seconds < end {
                media.set_current_time(
                    editor_media_number(&media, "data-source-start")
                        + (timeline_seconds - start) * editor_media_rate(&media),
                );
                media.set_playback_rate(editor_media_rate(&media));
                if playing {
                    let _ = media.play();
                } else {
                    let _ = media.pause();
                }
            } else {
                let _ = media.pause();
            }
        }
    }
    sync_editor_preview_audio(timeline_seconds, playing, true);
}

pub(super) fn sync_editor_preview_audio(timeline_seconds: f64, playing: bool, force_seek: bool) {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Ok(elements) = document.query_selector_all(".editor-preview-audio") else {
        return;
    };
    for index in 0..elements.length() {
        let Some(audio) = elements
            .item(index)
            .and_then(|node| node.dyn_into::<web_sys::HtmlMediaElement>().ok())
        else {
            continue;
        };
        let number = |name: &str| {
            audio
                .get_attribute(name)
                .and_then(|value| value.parse::<f64>().ok())
                .unwrap_or(0.0)
        };
        let timeline_start = number("data-timeline-start");
        let timeline_end = number("data-timeline-end");
        let base_volume = number("data-volume").clamp(0.0, 4.0);
        let local_time = (timeline_seconds - timeline_start).max(0.0);
        let remaining = (timeline_end - timeline_seconds).max(0.0);
        let fade_in = number("data-fade-in");
        let fade_out = number("data-fade-out");
        let fade_gain = if fade_in > 0.0 && local_time < fade_in {
            local_time / fade_in
        } else if fade_out > 0.0 && remaining < fade_out {
            remaining / fade_out
        } else {
            1.0
        };
        let volume = (base_volume * fade_gain).clamp(0.0, 4.0);
        let muted = audio
            .get_attribute("data-muted")
            .is_some_and(|value| value == "true");
        editor_audio_playback::set_editor_audio_gain(
            &audio,
            if muted { 0.0 } else { volume },
            playing,
        );
        audio.set_muted(muted);
        let active = timeline_seconds >= timeline_start && timeline_seconds < timeline_end;
        let was_active = audio.get_attribute("data-active").as_deref() == Some("true");
        let _ = audio.set_attribute("data-active", if active { "true" } else { "false" });
        if !active {
            audio.set_playback_rate(1.0);
            let _ = audio.pause();
            continue;
        }
        let rate = (number("data-source-duration")
            / (timeline_end - timeline_start).max(0.000_001))
        .max(0.001);
        let desired_time = number("data-source-start") + (timeline_seconds - timeline_start) * rate;
        if should_seek_preview_audio(
            force_seek,
            was_active,
            audio.seeking(),
            audio.current_time(),
            desired_time,
        ) {
            audio.set_current_time(desired_time.max(0.0));
        }
        audio.set_playback_rate(rate);
        audio.set_muted(audio.get_attribute("data-muted").as_deref() == Some("true"));
        if playing {
            if audio.paused() && !audio.ended() {
                let _ = audio.play();
            }
        } else {
            let _ = audio.pause();
        }
    }
}

fn should_seek_preview_audio(
    force_seek: bool,
    was_active: bool,
    seeking: bool,
    current_time: f64,
    desired_time: f64,
) -> bool {
    // Re-entering a clip must rewind an ended element and account for any
    // frame overshoot. During continuous playback, leave synchronized media
    // alone; repeatedly seeking would prevent decoding and audible playback.
    force_seek || !was_active || (!seeking && (current_time - desired_time).abs() > 0.2)
}

#[cfg(test)]
mod audio_scheduling_tests {
    use super::{should_seek_preview_audio,preview_replay_requested,replay_frame_ready};

    #[test]
    fn replay_uses_the_end_positioned_playhead_when_decoder_clock_stops_short() {
        assert!(preview_replay_requested(6.480,6.400,6.480));
        assert!(preview_replay_requested(6.480,6.480,6.400));
        assert!(!preview_replay_requested(6.480,3.0,3.0));
        assert!(!preview_replay_requested(0.0,0.0,0.0));
        assert!(!preview_replay_requested(f64::NAN,6.0,6.0));
    }

    #[test]
    fn replay_requires_the_correct_decoded_clip_at_its_retained_start() {
        assert!(replay_frame_ready("first","first",2,false,false,12.3,12.3));
        assert!(!replay_frame_ready("first","last",4,false,false,12.3,12.3));
        assert!(!replay_frame_ready("first","first",1,false,false,12.3,12.3));
        assert!(!replay_frame_ready("first","first",4,true,false,12.3,12.3));
        assert!(!replay_frame_ready("first","first",4,false,true,12.3,12.3));
        assert!(!replay_frame_ready("first","first",4,false,false,0.0,12.3));
        assert!(!replay_frame_ready("first","first",4,false,false,f64::NAN,12.3));
    }

    #[test]
    fn entering_a_later_clip_aligns_to_the_live_clock() {
        assert!(should_seek_preview_audio(false, false, false, 0.0, 0.08));
    }

    #[test]
    fn replay_rewinds_an_ended_clip() {
        assert!(should_seek_preview_audio(false, false, false, 3.52, 0.0));
    }

    #[test]
    fn explicit_seeks_apply_even_with_a_pending_seek() {
        assert!(should_seek_preview_audio(true, true, true, 1.0, 2.0));
    }

    #[test]
    fn continuous_playback_does_not_seek_every_frame() {
        assert!(!should_seek_preview_audio(false, true, false, 1.0, 1.03));
        assert!(!should_seek_preview_audio(false, true, true, 1.0, 1.5));
    }

    #[test]
    fn late_or_stalled_audio_is_realigned() {
        assert!(should_seek_preview_audio(false, true, false, 1.0, 1.5));
    }
}

pub(super) fn toggle_editor_preview(mut playing: Signal<bool>, mut playhead_seconds: Signal<f64>) {
    if playing() {
        let media = editor_preview_media();
        let timeline_seconds = if editor_replay_pending(){playhead_seconds()}else{
            editor_playback_timeline_seconds().unwrap_or_else(&*playhead_seconds)};
        if let Some(root)=web_sys::window().and_then(|window|window.document()).and_then(|document|document.get_element_by_id("editor-video-preview")){let _=root.remove_attribute("data-replay-pending");}
        playhead_seconds.set(timeline_seconds);
        playing.set(false);
        if let Some(media) = media {
            let _ = media.pause();
        }
        if let Some(next) = editor_preview_next_media() {
            let _ = next.pause();
        }
        if let Some(camera) = editor_preview_camera() {
            let _ = camera.set_attribute("data-playback-enabled", "false");
            let _ = camera.pause();
        }
        if let Some(canvas) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("editor-preview-freeze-frame"))
        {
            canvas.set_class_name("editor-preview-freeze-frame");
            let _ = canvas.remove_attribute("style");
        }
        seek_editor_media_to_timeline(timeline_seconds, false);
        return;
    }

    let Some(media) = editor_preview_media() else {
        let duration = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("editor-video-preview"))
            .and_then(|element| element.get_attribute("data-project-duration"))
            .and_then(|value| value.parse::<f64>().ok())
            .unwrap_or(0.0);
        if duration <= 0.0 { return; }
        let target = if duration > 0.0 && playhead_seconds() >= duration - 0.001 {
            0.0
        } else {
            playhead_seconds()
        };
        playhead_seconds.set(target);
        playing.set(true);
        sync_editor_preview_audio(target, true, true);
        return;
    };
    let timeline_seconds = editor_playback_timeline_seconds().unwrap_or(playhead_seconds());
    let project_duration = editor_media_number(&media, "data-project-duration");
    if preview_replay_requested(project_duration,timeline_seconds,playhead_seconds()) {
        restart_editor_preview(playing,playhead_seconds);
        return;
    }
    playing.set(true);
    sync_editor_preview_audio(timeline_seconds, true, true);
    if let Some(camera) = editor_preview_camera() {
        let _ = camera.set_attribute("data-playback-enabled", "true");
    }
    sync_editor_preview_camera(timeline_seconds);
    if timeline_seconds < editor_media_number(&media,"data-timeline-end") { let _ = media.play(); }
}

pub(super) fn seek_editor_preview(
    seconds: f64,
    duration_seconds: f64,
    mut playhead_seconds: Signal<f64>,
    playing: Signal<bool>,
) {
    let target = (playhead_seconds() + seconds).clamp(0.0, duration_seconds);
    playhead_seconds.set(target);
    seek_editor_media_to_timeline(target, playing());
}

pub(super) fn sync_editor_playhead_position() -> Option<f64> {
    let duration = web_sys::window().and_then(|window|window.document())
        .and_then(|document|document.get_element_by_id("editor-video-preview"))
        .and_then(|element|element.get_attribute("data-project-duration"))
        .and_then(|value|value.parse::<f64>().ok())?;
    if duration <= 0.0 {
        return None;
    }
    let timeline_seconds = editor_playback_timeline_seconds()?;
    let position = (timeline_seconds * 100.0 / duration).clamp(0.0, 100.0);
    if let Some(timeline) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("editor-timeline"))
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = timeline
            .style()
            .set_property("--playhead-position", &format!("{position:.5}%"));
    }
    Some(timeline_seconds)
}

// Continuous playback is DOM-driven to avoid rebuilding a long waveform and
// timeline at video frame rate. Readouts must use that same live media clock,
// not the reactive seek position (which changes only at edit/seek boundaries).
pub(super) fn sync_editor_playback_readouts(timeline_seconds: f64, duration_seconds: f64) {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else { return; };
    let current = if timeline_seconds.is_finite() { timeline_seconds.clamp(0.0, duration_seconds.max(0.0)) } else { 0.0 };
    if let Some(preview)=document.get_element_by_id("editor-video-preview"){let _=preview.set_attribute("data-effect-time",&current.to_string());}
    if let Some(timeline)=document.get_element_by_id("editor-timeline")
        .and_then(|element|element.dyn_into::<web_sys::HtmlElement>().ok()) {
        let position=if duration_seconds>0.0 {(current*100.0/duration_seconds).clamp(0.0,100.0)}else{0.0};
        let _=timeline.style().set_property("--playhead-position",&format!("{position:.5}%"));
    }
    if let Ok(readouts) = document.query_selector_all("[data-editor-playback-clock=\"true\"]") {
        for index in 0..readouts.length() {
            let Some(element) = readouts.item(index).and_then(|node| node.dyn_into::<web_sys::Element>().ok()) else { continue; };
            let milliseconds = element.get_attribute("data-clock-milliseconds").as_deref() == Some("true");
            let text = playback_readout_text(current, duration_seconds, milliseconds);
            // Preserve the renderer-owned text node so later pause/seek
            // renders still update the same node rather than a detached one.
            if let Some(node) = element.first_child().filter(|node| node.node_type() == web_sys::Node::TEXT_NODE) {
                if node.node_value().as_deref() != Some(text.as_str()) { node.set_node_value(Some(&text)); }
            }
        }
    }
    if let Some(scrubber) = document.query_selector(".editor-preview-fullscreen-scrubber").ok().flatten() {
        // Paused seeking still uses normal reactive renders; only advance the
        // range property while playback owns the clock.
        let _ = js_sys::Reflect::set(scrubber.as_ref(), &JsValue::from_str("value"), &JsValue::from_str(&current.to_string()));
    }
}

fn playback_readout_text(current: f64, duration: f64, milliseconds: bool) -> String {
    format!("{} / {}", fmt_timeline_time(current, milliseconds), fmt_timeline_time(duration, milliseconds))
}

#[cfg(test)]
mod playback_readout_tests {
    use super::*;
    #[test]
    fn live_media_time_formats_long_and_short_recordings() {
        assert_eq!(playback_readout_text(90.0, 3920.0, false), "01:30 / 01:05:20");
        assert_eq!(playback_readout_text(0.125, 5.924, true), "00:00.125 / 00:05.924");
        assert_ne!(playback_readout_text(2.0, 3920.0, false), playback_readout_text(0.0, 3920.0, false));
    }
}
