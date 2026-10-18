use super::*;

#[component]
pub(super) fn EditorAssetLibrary(
    kind: String,
    session: Signal<Option<EditorSessionInfo>>,
    busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
    playhead_seconds: Signal<f64>,
    selected_clip: Signal<String>,
) -> Element {
    let audio = kind == "audio";
    let import_busy = use_signal(|| false);
    let assets = session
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
                    let legacy_generated_shape = asset.kind == AssetKind::Image
                        && asset
                            .relative_path
                            .rsplit('/')
                            .next()
                            .is_some_and(|name| name.starts_with("element-"));
                    if audio {
                        asset.kind == AssetKind::Audio
                            && asset.display_name.is_some()
                            && (!ProjectManifest::is_generated_voiceover(asset)
                                || active.project.asset_is_in_use(&asset.id))
                    } else {
                        matches!(asset.kind, AssetKind::Video | AssetKind::Image)
                            && asset.display_name.is_some()
                            && !asset.is_element
                            && !asset.generated
                            && !legacy_generated_shape
                            && !placed_elements.contains(asset.id.as_str())
                    }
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
    let selected_audio = session.read().as_ref().and_then(|active| {
        active
            .project
            .tracks
            .iter()
            .flat_map(|track| &track.clips)
            .find(|clip| clip.id == selected_clip() && active.project.clip_has_audio(&clip.id))
            .cloned()
    });
    rsx! {
        div { class: "editor-asset-library",
            if !audio {
                button {class:"app-primary-action editor-panel-primary-action",disabled:import_busy(),
                    onclick:move |_|submit_editor_asset_import("recording_track",session,import_busy,error,can_undo,can_redo),
                    Clapperboard {size:15}if import_busy() {"Importing…"}else{"Import Kelios recording"}
                }
                p {class:"editor-panel-hint","Import original video, microphone, system audio and camera as separate clips. Project edits are not imported; the source stays unchanged."}
            }
            button {
                class: "app-primary-action editor-panel-primary-action",
                disabled: import_busy(),
                onclick: move |_| submit_editor_asset_import(
                    if audio { "audio" } else { "media" },
                    session,
                    import_busy,
                    error,
                    can_undo,
                    can_redo,
                ),
                Plus { size: 16, stroke_width: 2 }
                if audio { "Import audio" } else { "Import media" }
            }
            if assets.is_empty() {
                div { class: "editor-tools-empty",
                    span { class: "editor-tools-empty-icon", aria_hidden: "true",
                        if audio { AudioLines { size: 18, stroke_width: 2 } } else { Clapperboard { size: 18, stroke_width: 2 } }
                    }
                    strong { if audio { "No audio yet" } else { "No media yet" } }
                    p { if audio { "Import music, voiceovers, or sound effects." } else { "Import videos or images, then place them at the playhead." } }
                }
            } else {
                div { class: "editor-asset-list",
                    for asset in assets {
                        {
                            let asset_id = asset.id.clone();
                            let name = asset.display_name.clone().unwrap_or_else(|| String::from("Imported media"));
                            let thumbnail = asset_paths.iter().find(|path| path.asset_id == asset.id).and_then(|path| path.thumbnail_path.clone());
                            let duration = asset.duration_ticks as f64 / f64::from(kelios_project::TIMELINE_TICKS_PER_SECOND);
                            rsx! { article { class: "editor-asset-card",
                                div { class: "editor-asset-preview",
                                    if let Some(path) = thumbnail {
                                        img { src: "{convert_file_src(&path)}", alt: "" }
                                    } else {
                                    AudioLines { size: 22, stroke_width: 2 }
                                    }
                                }
                                div { class: "editor-asset-meta",
                                    strong { title: "{name}", "{name}" }
                                    small { "{fmt_duration((duration * 1000.0) as u64)}" }
                                }
                                button {
                                    class: "editor-asset-add",
                                    title: if audio { "Add at playhead" } else { "Add to video track" },
                                    aria_label: if audio { "Add {name} at playhead" } else { "Add {name} to video track" },
                                    disabled: false,
                                    onclick: move |_| {
                                        let operation = if audio {
                                            EditOperation::AddAssetToTimeline {
                                                asset_id: asset_id.clone(),
                                                timeline_start_ticks: (playhead_seconds().max(0.0)
                                                    * f64::from(kelios_project::TIMELINE_TICKS_PER_SECOND)) as u64,
                                                as_element: false,
                                            }
                                        } else {
                                            EditOperation::AppendAssetToVideoTrack {
                                                asset_id: asset_id.clone(),
                                            }
                                        };
                                        submit_editor_edit(
                                            operation, session, busy, error, can_undo, can_redo,
                                        );
                                    },
                                    Plus { size: 15, stroke_width: 2 }
                                }
                            } }
                        }
                    }
                }
            }
            if audio && selected_audio.is_some() {
                p {class:"editor-panel-hint","Right-click an audio clip for actions, or double-click to open its settings."}
            }
        }
    }
}
