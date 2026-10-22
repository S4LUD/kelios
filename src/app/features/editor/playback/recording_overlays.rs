use super::*;

pub(crate) static POINTER_ARROW_ASSET: Asset = asset!("/assets/cursors/mouse-pointer-2.svg");
static POINTER_HAND_ASSET: Asset = asset!("/assets/cursors/pointer.svg");
static POINTER_GRABBING_ASSET: Asset = asset!("/assets/cursors/hand-grab.svg");
static POINTER_PENCIL_ASSET: Asset = asset!("/assets/cursors/pencil.svg");
static POINTER_IBEAM_ASSET: Asset = asset!("/assets/cursors/text-cursor.svg");

pub(crate) fn apply_editor_auto_zoom(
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
    if let Some(content) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("editor-preview-content"))
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = content
            .style()
            .set_property("--transition-zoom", &zoom.scale.to_string());
        let _ = content.style().set_property(
            "--transition-focus",
            &format!("{}% {}%", zoom.focus_x * 100.0, zoom.focus_y * 100.0),
        );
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

pub(crate) fn apply_editor_pointer_overlay(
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
            let pointer_scale =
                zoom.scale * preview_scale * kelios_project::cursor_size_scale(cursor_size_percent);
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

pub(crate) fn apply_editor_caption_overlay(project: &ProjectManifest, timeline_seconds: f64) {
    let Some(caption) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("editor-preview-caption"))
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    else {
        return;
    };
    let mut active_word=None;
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
            .map(|segment| {active_word=project.active_caption_word(segment,ticks);segment.text()})
    } else {
        None
    };
    let visible = text.as_ref().is_some_and(|text| !text.is_empty());
    let signature=format!("{:?}:{}:{}",active_word,project.caption_highlight.color_rgb,text.as_deref().unwrap_or_default());
    if caption.get_attribute("data-word-render").as_deref()!=Some(signature.as_str()) {
        caption.set_text_content(None);
        if let (Some(text),Some(document))=(text.as_deref(),web_sys::window().and_then(|w|w.document())) {
            if let Some((a,b))=active_word.filter(|&(a,b)|a<b && b<=text.len() && text.is_char_boundary(a) && text.is_char_boundary(b)) {
                for (part,highlight) in [(&text[..a],false),(&text[a..b],true),(&text[b..],false)] {
                    if let Ok(span)=document.create_element("span") {
                        span.set_text_content(Some(part));
                        if highlight {let _=span.set_attribute("style",&format!("color:#{:06x}",project.caption_highlight.color_rgb));}
                        let _=caption.append_child(&span);
                    }
                }
            } else {caption.set_text_content(Some(text));}
        }
        let _=caption.set_attribute("data-word-render",&signature);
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
