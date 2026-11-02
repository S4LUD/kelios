use super::*;

fn outside_media_preview(x:f64,y:f64)->bool {
    web_sys::window().and_then(|window|window.document())
        .and_then(|document|document.get_element_by_id("media-asset-preview-dialog"))
        .is_some_and(|dialog|{let rect=dialog.get_bounding_client_rect();x<rect.left()||x>rect.right()||y<rect.top()||y>rect.bottom()})
}

#[component]
fn MediaAssetPreview(name:String,source:String,image:bool,on_close:EventHandler<()>) -> Element {
    let mut outside_pressed=use_signal(||false);
    use_effect(move || {
        let _=document::eval("requestAnimationFrame(()=>{const d=document.getElementById('media-asset-preview-dialog');if(d&&!d.open)d.showModal();});");
    });
    rsx! {dialog {id:"media-asset-preview-dialog",aria_label:name.clone(),tabindex:"-1",
        oncancel:move |event|{event.prevent_default();on_close.call(());},
        onpointerdown:move |event|{let point=event.data().client_coordinates();outside_pressed.set(outside_media_preview(point.x,point.y));},
        onclick:move |event|{
            event.stop_propagation();let point=event.data().client_coordinates();
            if outside_pressed()&&outside_media_preview(point.x,point.y){on_close.call(());}
            outside_pressed.set(false);
        },
        if image {img {src:source,alt:name.clone(),draggable:false}} else {video {src:source,controls:true,preload:"metadata"}}
        button {r#type:"button",class:"editor-preview-fullscreen-toggle editor-media-preview-close",aria_label:"Close dialog",title:"Close preview",
            onclick:move |event|{event.stop_propagation();on_close.call(());},X {size:18,stroke_width:2}
        }
    }}
}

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
    let mut preview_id=use_signal(||None::<String>);
    let visual_focus=try_consume_context::<ai_visual_context::VisualFocus>();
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
    let preview=preview_id().and_then(|id|assets.iter().find(|asset|asset.id==id)).and_then(|asset|{
        asset_paths.iter().find(|path|path.asset_id==asset.id).map(|path|(
            asset.id.clone(),asset.display_name.clone().unwrap_or_else(||"Media preview".into()),
            editor_asset_source(&path.path),asset.kind==AssetKind::Image))
    });
    rsx! {
        div { class: if audio {"editor-asset-library"}else{"editor-asset-library editor-media-library"},
            if audio && selected_audio.is_some() {
                InfoHeading {label:"Audio clip controls",text:"Right-click an audio clip for actions, or double-click to open its settings."}
            }
            if !audio {
                div {class:"editor-media-imports",
                    button {class:"app-primary-action editor-panel-primary-action",disabled:import_busy(),
                        onclick:move |_|submit_editor_asset_import("media",session,import_busy,error,can_undo,can_redo),
                        Plus {size:16,stroke_width:2}if import_busy() {"Importing…"}else{"Import media"}
                    }
                    div {class:"editor-media-import-alternate",
                        button {r#type:"button",disabled:import_busy(),aria_label:"Import Kelios recording",
                            onclick:move |_|submit_editor_asset_import("recording_track",session,import_busy,error,can_undo,can_redo),
                            Clapperboard {size:15} "Import recording"
                        }
                        InfoHint {label:"Import Kelios recording",text:"Imports original video, microphone, system audio and camera as separate clips. Project edits are not imported; the source stays unchanged."}
                    }
                }
            } else {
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
            }
            if assets.is_empty() {
                div { class: "editor-tools-empty",
                    span { class: "editor-tools-empty-icon", aria_hidden: "true",
                        if audio { AudioLines { size: 18, stroke_width: 2 } } else { Clapperboard { size: 18, stroke_width: 2 } }
                    }
                    strong { if audio { "No audio yet" } else { "No media yet" } }
                }
            } else {
                div { class: "editor-asset-list",
                    for asset in assets {
                        {
                            let asset_id = asset.id.clone();
                            let preview_asset_id=asset.id.clone();
                            let name = asset.display_name.clone().unwrap_or_else(|| String::from("Imported media"));
                            let path=asset_paths.iter().find(|path|path.asset_id==asset.id);
                            let thumbnail = path.and_then(|path|path.thumbnail_path.as_deref().or_else(||(asset.kind==AssetKind::Image).then_some(path.path.as_str()))).map(editor_asset_source);
                            let duration = asset.duration_ticks as f64 / f64::from(kelios_project::TIMELINE_TICKS_PER_SECOND);
                            rsx! { article { class: "editor-asset-card",key:"{asset.id}",
                                if audio {
                                div { class: "editor-asset-preview",
                                    if let Some(path) = thumbnail {
                                        img { src: path, alt: "" }
                                    } else {
                                    AudioLines { size: 22, stroke_width: 2 }
                                    }
                                }
                                } else {
                                    button {r#type:"button",class:"editor-asset-preview editor-media-thumbnail",title:"Preview {name}",aria_label:"Preview {name}",disabled:path.is_none(),
                                        onclick:move |_|{if let Some(mut focus)=visual_focus {focus.asset.set(Some(preview_asset_id.clone()));}preview_id.set(Some(preview_asset_id.clone()));},
                                        if let Some(source)=thumbnail {img {src:source,alt:"",loading:"lazy",decoding:"async"}}
                                        else if asset.kind==AssetKind::Video {Clapperboard {size:32,stroke_width:2}}
                                        else {Image {size:32,stroke_width:2}}
                                        span {class:"editor-media-expand",aria_hidden:"true",Maximize2 {size:18}}
                                    }
                                }
                                div { class: "editor-asset-meta",
                                    strong { title: "{name}", "{name}" }
                                    small {if !audio && asset.kind==AssetKind::Image {"Image"}else if !audio {"Video · {fmt_duration((duration * 1000.0) as u64)}"}else{"{fmt_duration((duration * 1000.0) as u64)}"}}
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
                                    if !audio {span {"Add"}}
                                }
                            } }
                        }
                    }
                }
            }

        }
        if let Some((id,name,source,image))=preview {
            MediaAssetPreview {key:"{id}",name,source,image,on_close:move |_|preview_id.set(None)}
        }
    }
}
