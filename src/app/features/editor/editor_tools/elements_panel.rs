use super::*;

#[component]
pub(super) fn EditorElementsPanel(
    session: Signal<Option<EditorSessionInfo>>,
    busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
    playhead_seconds: Signal<f64>,
) -> Element {
    let import_busy = use_signal(|| false);
    let create_busy = use_signal(|| false);
    let ticks_per_second = session
        .read()
        .as_ref()
        .map(|active| active.project.timebase.ticks_per_second)
        .unwrap_or(kelios_project::TIMELINE_TICKS_PER_SECOND);
    let image_assets = session
        .read()
        .as_ref()
        .map(|active| {
            let placed_elements = active
                .project
                .tracks
                .iter()
                .filter(|track| track.kind == TrackKind::Stickers)
                .flat_map(|track| track.clips.iter().map(|clip| clip.asset_id.as_str()))
                .collect::<std::collections::HashSet<_>>();
            active
                .project
                .assets
                .iter()
                .filter(|asset| {
                    let legacy_generated_shape = !asset.is_element
                        && asset
                            .relative_path
                            .rsplit('/')
                            .next()
                            .is_some_and(|name| name.starts_with("element-"));
                    asset.kind == AssetKind::Image
                        && asset.display_name.is_some()
                        && (asset.is_element || placed_elements.contains(asset.id.as_str()))
                        && !asset.generated
                        && !legacy_generated_shape
                })
                .cloned()
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let asset_paths = session
        .read()
        .as_ref()
        .map(|active| active.asset_paths.clone())
        .unwrap_or_default();
    let playhead_ticks =
        move || (playhead_seconds().max(0.0) * f64::from(ticks_per_second)).round() as u64;
    rsx! {
        div { class: "editor-elements-panel",
            div { class: "editor-element-actions",
                button {
                    class: "app-primary-action editor-panel-primary-action",
                    disabled: import_busy(),
                    onclick: move |_| submit_editor_asset_import("elements", session, import_busy, error, can_undo, can_redo),
                    Plus { size: 15, stroke_width: 2 }
                    "Import image"
                }
            }
            div {class:"context-help-heading",p { class: "editor-library-section-label", "Shapes & stickers" } InfoHint {label:"Element controls",text:"Right-click an element for actions, or double-click to open its settings."}}
            div {class:"context-help-action",
            button {class:"secondary",disabled:create_busy(),
                onclick:move |_|submit_editor_element_create("blur".into(),playhead_ticks(),None,None,None,None,None,session,create_busy,error,can_undo,can_redo),
                "Add blur region"
            }
            InfoHint {label:"Blur region",text:"Move and resize the region in the preview. Trim its element-track clip to set when it appears. Inspect the exported video before sharing."}
            }
            p {class:"editor-panel-hint","Blur is not secure redaction."}
            div { class: "editor-element-presets",
                for (kind, label) in [("rectangle", "Rectangle"), ("circle", "Circle"), ("arrow", "Arrow"), ("star", "Star"), ("callout", "Callout")] {
                    button {
                        disabled: create_busy(),
                        onclick: move |_| submit_editor_element_create(String::from(kind), playhead_ticks(), None, None, None, None, None, session, create_busy, error, can_undo, can_redo),
                        span { class: "editor-element-glyph editor-element-glyph-{kind}" }
                        "{label}"
                    }
                }
            }
            if !image_assets.is_empty() {
                p { class: "editor-library-section-label", "Images" }
                div { class: "editor-element-library",
                    for asset in image_assets {
                        {
                            let id = asset.id.clone();
                            let name = asset.display_name.clone().unwrap_or_else(|| String::from("Image"));
                            let thumbnail = asset_paths.iter().find(|path| path.asset_id == asset.id).and_then(|path| path.thumbnail_path.clone());
                            rsx! { button {
                                class: "editor-element-library-card",
                                disabled: false,
                                title: "Add {name} at playhead",
                                onclick: move |_| submit_editor_edit(EditOperation::AddAssetToTimeline {
                                    asset_id: id.clone(),
                                    timeline_start_ticks: playhead_ticks(),
                                    as_element: true,
                                }, session, busy, error, can_undo, can_redo),
                                if let Some(path) = thumbnail { img { src: "{convert_file_src(&path)}", alt: "" } }
                                span { "{name}" }
                            } }
                        }
                    }
                }
            }
        }
    }
}
