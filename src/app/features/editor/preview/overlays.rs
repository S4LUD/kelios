use super::*;

#[derive(Clone, PartialEq)]
pub(super) struct PreviewOverlay {
    pub(super) overlay_id: String,
    pub(super) overlay_kind: AssetKind,
    pub(super) overlay_source: String,
    pub(super) overlay_start: f64,
    pub(super) overlay_end: f64,
    pub(super) overlay_source_start: f64,
    pub(super) overlay_source_duration: f64,
    pub(super) overlay_duration: u64,
    pub(super) overlay_visual: VisualAdjustment,
    pub(super) is_element: bool,
    pub(super) selected: bool,
    pub(super) overlay_shell_style: String,
    pub(super) overlay_media_style: String,
}

pub(super) fn media_overlays(
    project: &ProjectManifest,
    asset_paths: &[EditorAssetPath],
    timeline_ticks: u64,
    active_element_drag: Option<&PreviewElementDrag>,
    selected_clip: &str,
    read_only: bool,
) -> Vec<PreviewOverlay> {
    let ticks_per_second = f64::from(project.timebase.ticks_per_second.max(1));
    let media_overlays = project
        .tracks
        .iter()
        .filter(|track| {
            matches!(track.kind, TrackKind::Media | TrackKind::Stickers) && !track.muted
        })
        .flat_map(|track| &track.clips)
        .filter(|overlay| {
            timeline_ticks >= overlay.timeline_start_ticks
                && timeline_ticks
                    < overlay
                        .timeline_start_ticks
                        .saturating_add(overlay.duration_ticks)
        })
        .filter_map(|overlay| {
            let asset = project.assets.iter().find(|asset| {
                asset.id == overlay.asset_id
                    && matches!(asset.kind, AssetKind::Video | AssetKind::Image)
            })?;
            let path = asset_paths
                .iter()
                .find(|location| location.asset_id == asset.id)?
                .path
                .as_str();
            let visual = active_element_drag
                .as_ref()
                .filter(|drag| drag.clip_id == overlay.id)
                .map(|drag| drag.current)
                .unwrap_or(overlay.visual);
            let visual = if read_only {
                visual
            } else {
                element_editor::preview_visual(&overlay.id, visual)
            };
            let is_element = project
                .tracks
                .iter()
                .find(|track| track.clips.iter().any(|clip| clip.id == overlay.id))
                .is_some_and(|track| track.kind == TrackKind::Stickers);
            Some(PreviewOverlay {
                overlay_id: overlay.id.clone(),
                overlay_kind: asset.kind,
                overlay_source: editor_asset_source(path),
                overlay_start: overlay.timeline_start_ticks as f64 / ticks_per_second,
                overlay_end: overlay
                    .timeline_start_ticks
                    .saturating_add(overlay.duration_ticks) as f64
                    / ticks_per_second,
                overlay_source_start: overlay.source_start_ticks as f64 / ticks_per_second,
                overlay_source_duration: overlay.source_duration_ticks() as f64 / ticks_per_second,
                overlay_duration: overlay.duration_ticks,
                overlay_visual: visual,
                is_element: is_element,
                selected: overlay.id == selected_clip,
                overlay_shell_style: preview_overlay_style(
                    visual,
                    is_element,
                    overlay.timeline_start_ticks,
                    overlay.duration_ticks,
                    timeline_ticks,
                ),
                overlay_media_style: format!(
                    "{}clip-path: inset({:.2}% {:.2}% {:.2}% {:.2}%);",
                    if visual.composition.is_some() {
                        "height:100%;object-fit:cover;"
                    } else {
                        ""
                    },
                    visual.crop_top as f64 / 100.0,
                    visual.crop_right as f64 / 100.0,
                    visual.crop_bottom as f64 / 100.0,
                    visual.crop_left as f64 / 100.0,
                ),
            })
        })
        .collect::<Vec<_>>();
    media_overlays
}

pub(super) fn render_preview_overlays(
    project: &ProjectManifest,
    media_overlays: Vec<PreviewOverlay>,
    element_drag: Signal<Option<PreviewElementDrag>>,
    playhead_seconds: Signal<f64>,
    playing: Signal<bool>,
    read_only: bool,
    on_select_clip: EventHandler<String>,
    on_edit_element: EventHandler<String>,
    on_edit: EventHandler<EditOperation>,
) -> Element {
    rsx! {
    for PreviewOverlay {overlay_id, overlay_kind, overlay_source, overlay_start, overlay_end, overlay_source_start, overlay_source_duration, overlay_duration, overlay_visual, is_element, selected, overlay_shell_style, overlay_media_style} in media_overlays {
        {
            let element_id = preview_element_id(&overlay_id);
            let select_id = overlay_id.clone();
            let move_id = overlay_id.clone();
            let update_id = overlay_id.clone();
            let finish_id = overlay_id.clone();
            let cancel_id = overlay_id.clone();
            let lost_id = overlay_id.clone();
            let resize_id = overlay_id.clone();
            let edit_id = overlay_id.clone();
            let context_id = overlay_id.clone();
            let [selection_x, selection_y, selection_w, selection_h] = project.tracks.iter().flat_map(|track| &track.clips).find(|clip| clip.id == overlay_id)
                .and_then(|clip| project.element_designs.get(&clip.asset_id)).and_then(|design| design.bounds)
                .unwrap_or([0,0,10_000,10_000]);
            rsx! { div {
                key: "{overlay_id}",
                id: "{element_id}",
                class: if overlay_visual.region_blur.is_some() {if selected {"editor-preview-overlay-shell element selected editor-preview-blur-region"}else{"editor-preview-overlay-shell element editor-preview-blur-region"}}else if is_element && selected { "editor-preview-overlay-shell element selected" } else if is_element { "editor-preview-overlay-shell element" } else if overlay_visual.composition.is_some() {"editor-preview-overlay-shell recorded-camera"}else{ "editor-preview-overlay-shell" },
                style: "{overlay_shell_style}",
                onclick: move |event| { if is_element { event.stop_propagation(); } },
                oncontextmenu:move |event| {
                    if !is_element || read_only {return;}
                    event.prevent_default(); event.stop_propagation();
                    on_select_clip.call(context_id.clone());
                    let point=event.data().client_coordinates();
                    element_editor::request_element_menu(context_id.clone(),point.x,point.y);
                },
                ondoubleclick: move |event| {
                    if is_element && !read_only { event.stop_propagation(); on_edit_element.call(edit_id.clone()); }
                },
                onpointerdown: move |event| {
                    if !is_element || read_only { return; }
                    if !event.data().held_buttons().contains(dioxus::html::input_data::MouseButton::Primary) { return; }
                    event.stop_propagation();
                    event.prevent_default();
                    on_select_clip.call(select_id.clone());
                    let coordinates = event.data().client_coordinates();
                    begin_preview_element_drag(
                        element_drag,
                        move_id.clone(),
                        event.data().pointer_id(),
                        coordinates.x,
                        coordinates.y,
                        PreviewElementDragKind::Move,
                        overlay_visual,
                        overlay_duration,
                    );
                },
                onpointermove: move |event| {
                    if !event.data().held_buttons().contains(dioxus::html::input_data::MouseButton::Primary) {
                        finish_preview_element_drag(element_drag, &update_id, event.data().pointer_id(), on_edit);
                        return;
                    }
                    let coordinates = event.data().client_coordinates();
                    update_preview_element_drag(
                        element_drag,
                        &update_id,
                        event.data().pointer_id(),
                        coordinates.x,
                        coordinates.y,
                    );
                },
                onpointerup: move |event| finish_preview_element_drag(
                    element_drag,
                    &finish_id,
                    event.data().pointer_id(),
                    on_edit,
                ),
                onpointercancel: move |event| finish_preview_element_drag(
                    element_drag,
                    &cancel_id,
                    event.data().pointer_id(),
                    on_edit,
                ),
                onlostpointercapture: move |event| finish_preview_element_drag(
                    element_drag, &lost_id, event.data().pointer_id(), on_edit,
                ),
                if overlay_visual.region_blur.is_some() {
                    // Samples the composited WebView backdrop, not the marker asset.
                } else if overlay_kind == AssetKind::Image {
                    img {
                        class: "editor-preview-overlay-media",
                        src: "{overlay_source}",
                        style: "{overlay_media_style}",
                        alt: if is_element { "Element" } else { "Imported image" }
                    }
                } else {
                    video {
                        class: "editor-preview-overlay-media",
                        src: "{overlay_source}",
                        style: "{overlay_media_style}",
                        preload: "auto",
                        muted: true,
                        "data-timeline-start": "{overlay_start}",
                        "data-timeline-end": "{overlay_end}",
                        "data-source-start": "{overlay_source_start}",
                        "data-source-duration": "{overlay_source_duration}",
                        "data-duration": "{overlay_end - overlay_start}",
                        onloadedmetadata: move |_| {
                            seek_editor_media_to_timeline(playhead_seconds(), playing());
                        }
                    }
                }
                if is_element && !read_only {
                    div { class: if selected {"editor-preview-element-hit selected"}else{"editor-preview-element-hit"},
                        style:format!("left:{}%;top:{}%;width:{}%;height:{}%;",f64::from(selection_x)/100.0,f64::from(selection_y)/100.0,f64::from(selection_w)/100.0,f64::from(selection_h)/100.0),
                if selected {
                    button {
                        class: "editor-preview-element-resize",
                        title: "Resize element",
                        aria_label: "Resize element",
                        onpointerdown: move |event| {
                            if !event.data().held_buttons().contains(dioxus::html::input_data::MouseButton::Primary) { return; }
                            event.stop_propagation();
                            event.prevent_default();
                            let coordinates = event.data().client_coordinates();
                            begin_preview_element_drag(
                                element_drag,
                                resize_id.clone(),
                                event.data().pointer_id(),
                                coordinates.x,
                                coordinates.y,
                                PreviewElementDragKind::Resize,
                                overlay_visual,
                                overlay_duration,
                            );
                        }
                    }
                }
                    }
                }
            } }
        }
    }

    }
}
