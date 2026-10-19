use super::*;
use automatic_captions::caption_call;
#[derive(Deserialize, Clone)]
struct Preset {
    id: String,
    preset: kelios_project::BrandPreset,
}
#[component]
pub(super) fn CreatorTools(
    #[props(default = false)] compact: bool,
    mut session: Signal<Option<EditorSessionInfo>>,
    mut can_undo: Signal<bool>,
    mut can_redo: Signal<bool>,
    mut playing: Signal<bool>,
    mut playhead_seconds: Signal<f64>,
) -> Element {
    let mut open = use_signal(|| false);
    let mut page = use_signal(|| "cleanup".to_owned());
    let mut candidates = use_signal(Vec::<kelios_project::CleanupCandidate>::new);
    let mut selected = use_signal(Vec::<String>::new);
    let mut owner = use_signal(|| None::<EditorRevisionInfo>);
    let mut presets = use_signal(Vec::<Preset>::new);
    let mut name = use_signal(String::new);
    let quality = use_signal(|| "high".to_owned());
    let mut preview = use_signal(|| None::<Preset>);
    let mut deleting = use_signal(|| None::<Preset>);
    let mut scanning = use_signal(|| false);
    let mut saving = use_signal(|| false);
    let mut applying = use_signal(|| false);
    let mut removing = use_signal(|| false);
    let mut error = use_signal(String::new);
    let mut notice = use_signal(String::new);
    let mut cleanup_track = use_signal(String::new);
    let close = use_callback(move |()| {
        open.set(false);
        spawn(async move {
            let _ = invoke("cancel_editor_cleanup", JsValue::UNDEFINED).await;
        });
    });
    use_drop(move || {
        wasm_bindgen_futures::spawn_local(async move {
            let _ = invoke("cancel_editor_cleanup", JsValue::UNDEFINED).await;
        });
    });
    use_effect(move || {
        let show = open();
        let _ = document::eval(&format!(
            "requestAnimationFrame(()=>{{const d=document.getElementById('creator-tools-dialog');if(d){{if({show}&&!d.open)d.showModal();else if(!{show}&&d.open)d.close();}}}});"
        ));
    });
    let refresh = use_callback(move |()| {
        spawn(async move {
            let result =
                caption_call::<Vec<Preset>>("list_brand_presets", serde_json::json!({})).await;
            if presets.try_read().is_err() {
                return;
            }
            match result {
                Ok(list) => presets.set(list),
                Err(e) => error.set(e),
            }
        });
    });
    let publish = use_callback(move |result: EditorEditResult| {
        can_undo.set(result.can_undo);
        can_redo.set(result.can_redo);
        spawn(async move {
            if let Ok(Some(active)) = serde_wasm_bindgen::from_value::<Option<EditorSessionInfo>>(
                invoke("get_editor_session", JsValue::UNDEFINED).await,
            ) {
                session.set(Some(active));
            }
        });
    });
    rsx! {
        button {class:"editor-creator-trigger",title:"Cleanup and brand presets",onclick:move |_|{if !pro_ui().access().ai_editing{request_pro("Creator automation requires Pro.");return;}error.set(String::new());notice.set(String::new());
            if cleanup_track().is_empty(){if let Some(track)=session.read().as_ref().and_then(|s|s.project.tracks.iter().find(|t|t.kind==TrackKind::Microphone).or_else(||s.project.tracks.iter().find(|t|matches!(t.kind,TrackKind::Audio|TrackKind::GeneratedVoice))).map(|t|t.id.clone())){cleanup_track.set(track);}}
            open.set(true);refresh.call(());},
            if compact {Sparkles {size:18,stroke_width:2} span {"Creator"}}else{"Creator tools" span {class:"editor-pro-badge","Pro"}}
        }
        AppDialog {id:"creator-tools-dialog",title:"Creator tools",close_disabled:applying(),on_close:close,
            div {class:"app-dialog-body creator-tools-body",
                nav {class:"app-segmented-switch",aria_label:"Creator tools",
                    for (value,label) in [("cleanup","Cleanup"),("presets","Presets")] {button {class:if page()==value{"active"}else{""},aria_pressed:page()==value,onclick:move |_|{page.set(value.into());error.set(String::new());notice.set(String::new());},"{label}"}}
                }
                if page()=="cleanup" {
                    section {class:"creator-cleanup-intro",aria_label:"About audio cleanup",
                        h3 {"Clean up spoken audio"}
                        p {"Find quiet gaps in your voice track and repeated phrases when a transcript is available."}
                        p {class:"creator-cleanup-safety","Runs on your device. Suggestions may include intentional pauses or transcript errors. Nothing is removed automatically."}
                    }
                    label {"Voice track",SettingsSelect {aria_label:"Voice track",selected:cleanup_track,disabled:scanning(),on_change:move |_|{candidates.set(Vec::new());selected.set(Vec::new());},
                        options:session.read().as_ref().map(|s|s.project.tracks.iter().filter(|t|matches!(t.kind,TrackKind::Microphone|TrackKind::Audio|TrackKind::GeneratedVoice)).map(|t|(t.id.clone(),t.name.clone())).collect::<Vec<_>>()).unwrap_or_default()
                    }}
                    button {class:"app-primary-action",disabled:scanning()||cleanup_track().is_empty(),onclick:move |_|{let Some(revision)=session.read().as_ref().and_then(|s|s.edit_revision.clone())else{return;};scanning.set(true);error.set(String::new());selected.set(Vec::new());owner.set(Some(revision.clone()));
                        spawn(async move{let result=caption_call::<Vec<kelios_project::CleanupCandidate>>("get_editor_cleanup",serde_json::json!({"expectedRevision":revision,"trackId":cleanup_track()})).await;if scanning.try_read().is_err(){return;}match result{Ok(c)=>{if c.is_empty(){notice.set("No matching quiet gaps or repeated phrases found.".into());}candidates.set(c);},Err(e)=>error.set(e)}scanning.set(false);});
                    },if scanning(){"Finding suggestions…"}else{"Find suggestions"}}
                    if !candidates().is_empty() {div {class:"creator-candidate-list",
                        for candidate in candidates() {
                            {
                                let id=candidate.id.clone();let mark=id.clone();let ticks=candidate.start_ticks;
                                rsx!{article {class:"creator-candidate",label {class:"creator-consent",
                                    input {r#type:"checkbox",checked:selected().contains(&id),onchange:move|e|{if e.checked(){if !selected().contains(&mark){selected.write().push(mark.clone());}}else{selected.write().retain(|s|s!=&mark);}}},
                                    span {strong {"{candidate.start_ticks as f64/1_000_000.0:.1}s – {candidate.end_ticks as f64/1_000_000.0:.1}s"}p {"{candidate.text}"}small {"{candidate.reason}"}}
                                }button {onclick:move |_|{playing.set(false);let seconds=ticks as f64/1_000_000.0;playhead_seconds.set(seconds);if let Some(media)=editor_preview_media(){let _=media.pause();}seek_editor_media_to_timeline(seconds,false);open.set(false);},"Preview in editor"}}}
                            }
                        }
                    }}
                    if !selected().is_empty(){p {class:"editor-panel-hint","Remove only the selected ranges across linked tracks. Undo restores the complete edit; original media is never deleted."}
                        button {class:"app-primary-action",disabled:applying(),onclick:move |_|{let Some(revision)=owner()else{return;};applying.set(true);error.set(String::new());
                            spawn(async move{match caption_call::<EditorEditResult>("apply_editor_cleanup",serde_json::json!({"selected":selected(),"expectedRevision":revision})).await{Ok(result)=>{publish.call(result);candidates.set(Vec::new());selected.set(Vec::new());notice.set("Cleanup applied. Undo is available.".into());},Err(e)=>error.set(e)}applying.set(false);});
                        },if applying(){"Applying…"}else{"Remove reviewed ranges"}}
                    }
                } else {
                    p {class:"editor-panel-hint","Reuse your canvas, caption, cursor and camera styling across projects. Presets save settings, not media."}
                    label {"Preset name",input {value:"{name}",maxlength:"80",placeholder:"My channel",oninput:move|e|name.set(e.value())}}
                    label {"Preferred export quality",SettingsSelect {aria_label:"Preferred export quality",selected:quality,disabled:saving(),options:vec![("standard".into(),"Standard".into()),("high".into(),"High".into()),("original".into(),"Source".into())]}}
                    button {class:"app-primary-action",disabled:saving()||name().trim().is_empty(),onclick:move |_|{let Some(revision)=session.read().as_ref().and_then(|s|s.edit_revision.clone())else{return;};saving.set(true);error.set(String::new());
                        spawn(async move{match caption_call::<String>("save_brand_preset",serde_json::json!({"name":name(),"quality":quality(),"expectedRevision":revision})).await{Ok(_)=>{name.set(String::new());notice.set("Preset saved.".into());refresh.call(());},Err(e)=>error.set(e)}saving.set(false);});
                    },if saving(){"Saving…"}else{"Save preset"}}
                    for preset in presets() {
                        {let show=preset.clone();let delete=preset.clone();rsx!{article {class:"creator-preset-row",strong {"{preset.preset.name}"}button {onclick:move |_|{preview.set(Some(show.clone()));deleting.set(None);},"Preview"}button {onclick:move |_|{deleting.set(Some(delete.clone()));preview.set(None);},"Delete"}}}}
                    }
                    if let Some(preset)=preview() {
                        div {class:"creator-preset-preview",h3 {"{preset.preset.name}"}
                            div {class:"creator-color-swatch",style:format!("background:#{:06x}",preset.preset.canvas.background_rgb)}
                            p {"{preset.preset.canvas.aspect:?} · {preset.preset.caption_style:?} captions · {preset.preset.cursor_size_percent}% cursor · {preset.preset.camera_mask:?} camera"}
                            p {class:"editor-panel-hint","Applying changes styling only. Media, cuts, captions and history are preserved; Undo is available."}
                            button {disabled:applying(),onclick:move |_|{let Some(revision)=session.read().as_ref().and_then(|s|s.edit_revision.clone())else{return;};let id=preset.id.clone();applying.set(true);error.set(String::new());
                                spawn(async move{match caption_call::<EditorEditResult>("apply_brand_preset",serde_json::json!({"id":id,"expectedRevision":revision})).await{Ok(result)=>{publish.call(result);preview.set(None);notice.set("Preset applied.".into());},Err(e)=>error.set(e)}applying.set(false);});
                            },if applying(){"Applying…"}else{"Apply preset"}}
                        }
                    }
                    if let Some(preset)=deleting() {
                        div {class:"creator-preset-preview",p {"Delete “{preset.preset.name}”? Existing projects will not change."}
                            button {disabled:removing(),onclick:move |_|deleting.set(None),"Cancel"}
                            button {disabled:removing(),onclick:move |_|{let id=preset.id.clone();removing.set(true);spawn(async move{
                                let args=serde_wasm_bindgen::to_value(&serde_json::json!({"id":id})).unwrap();
                                match serde_wasm_bindgen::from_value::<CaptionDeleteResponse>(invoke("delete_brand_preset",args).await){Ok(reply) if reply.ok=>{deleting.set(None);refresh.call(());},Ok(reply)=>error.set(reply.error.unwrap_or_else(||"Could not delete preset.".into())),Err(_)=>error.set("Could not delete preset.".into())}removing.set(false);
                            });},if removing(){"Deleting…"}else{"Delete preset"}}
                        }
                    }
                }
                if !notice().is_empty(){p {role:"status","{notice}"}}
                if !error().is_empty(){p {role:"alert",class:"editor-caption-form-error","{error}"}}
            }
            footer {button {class:"secondary compact",disabled:applying(),onclick:move |_|close.call(()),if scanning(){"Cancel analysis"}else{"Close"}}}
        }
    }
}
#[derive(Deserialize)]
struct CaptionDeleteResponse {
    ok: bool,
    error: Option<String>,
}
