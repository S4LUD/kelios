use super::*;

/// Capture before changing maximize state so restore and interrupted toggles
/// start from the actual visible bounds, without touching playback state.
pub(crate) fn capture_editor_layout_transition(selector: &str) -> Option<serde_json::Value> {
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

pub(crate) fn animate_editor_layout_transition(config: Option<serde_json::Value>) {
    let Some(config) = config else {
        return;
    };
    spawn(async move {
        next_animation_frame().await;
        let evaluator = document::eval(include_str!(
            "../../../../../assets/editor-layout-transition.js"
        ));
        let _ = evaluator.send(config);
        let _ = evaluator.await;
    });
}

/// Keep both floating panels beside the rendered preview on wide layouts,
/// including ultrawide displays. Only layout CSS variables are changed.
pub(crate) fn position_editor_assistant_panel() {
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

pub(super) fn fitted_preview_canvas(width: f64, height: f64, aspect: f64) -> (f64, f64) {
    if width / height > aspect {
        (height * aspect, height)
    } else {
        (width, width / aspect)
    }
}

pub(crate) fn position_editor_camera_overlay() {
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
        .or_else(|| {
            canvas
                .get_attribute("data-source-aspect")
                .and_then(|value| value.parse::<f64>().ok())
                .filter(|aspect| aspect.is_finite() && *aspect > 0.0)
                .map(|aspect| (aspect, 1.0))
        })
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
    let (canvas_width, canvas_height) =
        fitted_preview_canvas(stage_width, stage_height, canvas_aspect);
    let captions = kelios_project::caption_layout(canvas_width, canvas_height);
    let _ = canvas.style().set_property("--preview-caption-size", &format!("{:.4}px", captions.font_size));
    let (mark_size, mark_inset) =
        kelios_project::export_watermark_layout(canvas_width, canvas_height);
    let _ = canvas
        .style()
        .set_property("--export-mark-size", &format!("{mark_size:.3}px"));
    let _ = canvas
        .style()
        .set_property("--export-mark-inset", &format!("{mark_inset:.3}px"));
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
    let mut available_width = (canvas_width - padding * 2.0).max(1.0);
    let mut available_height = (canvas_height - padding * 2.0).max(1.0);
    let mut viewport_left=padding;
    let mut viewport_top=padding;
    let video_aspect = canvas
        .get_attribute("data-source-aspect")
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(video_width / video_height);
    let mut settings=kelios_project::OutputCanvas {padding_percent:padding_percent as u8,..Default::default()};
    settings.framing.fit=if canvas.get_attribute("data-canvas-fit").as_deref()==Some("fill") {
        kelios_project::CanvasFit::Fill
    } else {kelios_project::CanvasFit::Fit};
    let position=|name:&str|canvas.get_attribute(name).and_then(|value|value.parse::<u8>().ok()).unwrap_or(50).min(100);
    settings.framing.x_percent=position("data-canvas-position-x");
    settings.framing.y_percent=position("data-canvas-position-y");
    let layout=canvas.get_attribute("data-reels-layout");
    settings.reels=match layout.as_deref() {
        Some("top")=>kelios_project::ReelsLayout::CameraTop,
        Some("bottom")=>kelios_project::ReelsLayout::CameraBottom,
        _=>kelios_project::ReelsLayout::Standard,
    };
    let reels=!settings.reels.is_standard();
    if reels {
        settings.aspect=kelios_project::OutputAspect::Portrait;
        let regions=settings.reels_regions(canvas.get_attribute("data-reels-camera-active").as_deref()==Some("true"));
        viewport_left=canvas_width*f64::from(regions.main.x_milli)/1000.0;
        viewport_top=canvas_height*f64::from(regions.main.y_milli)/1000.0;
        available_width=canvas_width*f64::from(regions.main.width_milli)/1000.0;
        available_height=canvas_height*f64::from(regions.main.height_milli)/1000.0;
    }
    let placement=if reels {settings.placement((video_aspect,1.0),(available_width,available_height))}
        else {settings.placement((video_aspect,1.0),(canvas_width,canvas_height))};
    let (content_width,content_height)=(placement.width,placement.height);
    if let Some(viewport)=document.get_element_by_id("editor-preview-viewport")
        .and_then(|element|element.dyn_into::<web_sys::HtmlElement>().ok()) {
        for (name,value) in [("left",viewport_left),("top",viewport_top),("width",available_width),("height",available_height)] {
            let _=viewport.style().set_property(name,&format!("{value:.3}px"));
        }
    }
    let _=content.style().set_property("position","absolute");
    let content_padding=if reels {0.0}else{padding};
    let _=content.style().set_property("left",&format!("{:.3}px",placement.left-content_padding));
    let _=content.style().set_property("top",&format!("{:.3}px",placement.top-content_padding));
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
    let style = content.style();
    let _ = style.set_property("--preview-content-width", &format!("{content_width:.2}px"));
    let _ = style.set_property(
        "--preview-content-height",
        &format!("{content_height:.2}px"),
    );
    let _ = style.set_property("--preview-inset-x", &format!("{inset_x:.2}px"));
    let _ = style.set_property("--preview-inset-y", &format!("{inset_y:.2}px"));
    let _ = style.set_property("--preview-camera-width", &format!("{camera_width:.2}px"));
    let _ = style.set_property(
        "--preview-camera-max-height",
        &format!("{camera_max_height:.2}px"),
    );
    canvas_follow::update_follow_preview(editor_preview_live_timeline().unwrap_or_default());
}
