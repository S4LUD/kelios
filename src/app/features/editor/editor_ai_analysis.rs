use super::setup::call;
use super::*;

#[component]
pub(super) fn AnalysisDialog(
    mut open: Signal<bool>,
    session: Signal<Option<EditorSessionInfo>>,
    selected_clip: Signal<String>,
    provider_profile: Signal<String>,
    active: Signal<bool>,
    mut attachment: Signal<Option<serde_json::Value>>,
    disabled: bool,
) -> Element {
    let mut clip_id = use_signal(String::new);
    let mut modality = use_signal(|| "frames".to_owned());
    let mut start = use_signal(|| "0".to_owned());
    let mut end = use_signal(|| "10".to_owned());
    let mut busy = use_signal(|| false);
    let mut request = use_signal(String::new);
    let mut analysis_epoch = use_signal(|| 0u64);
    let mut evidence = use_signal(|| None::<serde_json::Value>);
    let mut error = use_signal(String::new);
    let mut transcription_model = use_signal(String::new);
    let mut transcript_id = use_signal(String::new);
    let mut owner = use_signal(|| None::<EditorRevisionInfo>);
    let mut owner_profile = use_signal(String::new);
    let mut owner_active = use_signal(|| None::<bool>);
    let disposed = use_hook(|| std::rc::Rc::new(std::cell::Cell::new(false)));
    let disposal = disposed.clone();
    use_effect(move || {
        let show = open();
        let _ = document::eval(&format!(
            "requestAnimationFrame(() => {{ const d=document.getElementById('ai-analysis-dialog'); if(d) {{ if({show}&&!d.open)d.showModal(); else if(!{show}&&d.open)d.close(); }} }});"
        ));
    });
    use_drop(move || {
        disposal.set(true);
        let id = request.peek().clone();
        if !id.is_empty() {
            wasm_bindgen_futures::spawn_local(async move {
                let _ = call::<serde_json::Value>(
                    "cancel_editor_local_analysis",
                    serde_json::json!({"requestId":id}),
                )
                .await;
            });
        }
    });
    use_effect(move || {
        let current = session
            .read()
            .as_ref()
            .and_then(|s| s.edit_revision.clone());
        let profile = provider_profile.read().clone();
        let is_active = active();
        // Track only external owner/activity inputs. Never subscribe this
        // effect to the epoch it updates, or idle/collapsed chat loops forever.
        if *owner.peek() != current || *owner_profile.peek() != profile
            || *owner_active.peek() != Some(is_active) {
            owner_profile.set(profile);
            owner_active.set(Some(is_active));
            let next_epoch = analysis_epoch.peek().saturating_add(1);
            analysis_epoch.set(next_epoch);
            owner.set(current);
            attachment.set(None);
            evidence.set(None);
            let id = request.peek().clone();
            request.set(String::new());
            busy.set(false);
            if !is_active {
                open.set(false);
            }
            if !id.is_empty() {
                spawn(async move {
                    let _ = call::<serde_json::Value>(
                        "cancel_editor_local_analysis",
                        serde_json::json!({"requestId":id}),
                    )
                    .await;
                });
            }
        }
    });
    let choose = use_callback(move |id: String| {
        clip_id.set(id.clone());
        evidence.set(None);
        error.set(String::new());
        if let Some(s) = session.peek().as_ref() {
            if let Some(c) = s
                .project
                .tracks
                .iter()
                .flat_map(|t| &t.clips)
                .find(|c| c.id == id)
            {
                let tb = f64::from(s.project.timebase.ticks_per_second);
                start.set(format!("{:.3}", c.timeline_start_ticks as f64 / tb));
                let span = (c.duration_ticks as f64 / tb)
                    .min(120.0 * c.duration_ticks as f64 / c.source_duration_ticks().max(1) as f64);
                end.set(format!("{:.3}", c.timeline_start_ticks as f64 / tb + span));
            }
        }
    });
    use_effect(move || {
        if open() && clip_id.peek().is_empty() {
            let selected = selected_clip.peek().clone();
            let id = session.peek().as_ref().and_then(|s| {
                s.project
                    .tracks
                    .iter()
                    .flat_map(|t| &t.clips)
                    .find(|c| c.id == selected)
                    .or_else(|| s.project.tracks.iter().flat_map(|t| &t.clips).next())
                    .map(|c| c.id.clone())
            });
            if let Some(id) = id {
                choose.call(id);
            }
        }
    });
    let analyze = use_callback(move |()| {
        if busy() || disabled {
            return;
        }
        let Some(s) = session.peek().clone() else {
            return;
        };
        let Some(revision) = s.edit_revision else {
            return;
        };
        let (Ok(a), Ok(b)) = (start.peek().parse::<f64>(), end.peek().parse::<f64>()) else {
            error.set("Enter valid start and end seconds.".into());
            return;
        };
        if !a.is_finite() || !b.is_finite() || a < 0.0 || a >= b {
            error.set("Choose a nonempty range.".into());
            return;
        }
        let tb = f64::from(s.project.timebase.ticks_per_second);
        let args = serde_json::json!({"expectedRevision":revision,"approveLocalAnalysis":true,"approveCloudAudio":modality.peek().as_str()=="transcribe",
            "range":{"clip":clip_id.peek().clone(),"start":((a*tb).round() as u64).to_string(),"end":((b*tb).round() as u64).to_string(),"modality":modality.peek().clone(),
                "transcription_model":transcription_model.peek().clone(),"transcript_id":transcript_id.peek().clone()}});
        let disposed = disposed.clone();
        let epoch = analysis_epoch() + 1;
        analysis_epoch.set(epoch);
        busy.set(true);
        error.set(String::new());
        evidence.set(None);
        attachment.set(None);
        let previous = request.peek().clone();
        spawn(async move {
            if !previous.is_empty() {
                let _ = call::<serde_json::Value>(
                    "cancel_editor_local_analysis",
                    serde_json::json!({"requestId":previous}),
                )
                .await;
            }
            let id = match call::<String>("begin_editor_local_analysis", args).await {
                Ok(id) => id,
                Err(e) => {
                    if !disposed.get() {
                        error.set(e);
                        busy.set(false);
                    }
                    return;
                }
            };
            if disposed.get()
                || *owner.peek() != Some(revision.clone())
                || analysis_epoch() != epoch
            {
                let _ = call::<serde_json::Value>(
                    "cancel_editor_local_analysis",
                    serde_json::json!({"requestId":id}),
                )
                .await;
                return;
            }
            request.set(id.clone());
            let result = call::<serde_json::Value>(
                "run_editor_local_analysis",
                serde_json::json!({"requestId":id}),
            )
            .await;
            if disposed.get() || *owner.peek() != Some(revision) || analysis_epoch() != epoch {
                return;
            }
            busy.set(false);
            match result {
                Ok(value) => evidence.set(Some(value)),
                Err(e) => error.set(e),
            }
        });
    });
    let cancel = use_callback(move |()| {
        analysis_epoch.set(analysis_epoch() + 1);
        busy.set(false);
        let id = request.peek().clone();
        if !id.is_empty() {
            spawn(async move {
                let _ = call::<serde_json::Value>(
                    "cancel_editor_local_analysis",
                    serde_json::json!({"requestId":id}),
                )
                .await;
            });
        }
        attachment.set(None);
        evidence.set(None);
        open.set(false);
    });
    let options = session
        .read()
        .as_ref()
        .map(|s| {
            s.project
                .tracks
                .iter()
                .flat_map(|t| {
                    t.clips
                        .iter()
                        .map(move |c| (c.id.clone(), format!("{} · {}", t.name, c.id)))
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let ready = evidence.read().clone();
    rsx! {
            dialog {id:"ai-analysis-dialog",class:"ai-model-dialog editor-ai-analysis-dialog",aria_label:"Analyze a range",
                oncancel:move|event|{event.prevent_default();cancel.call(());},
                section {class:"editor-ai-model-dialog editor-ai-analysis-dialog",
                    div {class:"editor-ai-model-dialog-heading",h3{"Analyze a range"}button{class:"editor-panel-collapse",aria_label:"Close analysis",onclick:move |_|cancel.call(()),X{size:18}}}
                    SettingsSelect{aria_label:"Clip".to_owned(),selected:clip_id,options,disabled:busy(),on_change:choose}
                    SettingsSelect{aria_label:"Evidence type".to_owned(),selected:modality,options:vec![("audio".into(),"Audio levels".into()),("frames".into(),"Sampled frames".into()),("transcript".into(),"Imported transcript".into()),("transcribe".into(),"Transcribe audio".into())],disabled:busy(),on_change:move|value|{
                        if value=="audio"||value=="transcribe" {
                            let clip=session.peek().as_ref().and_then(|s|s.project.tracks.iter().flat_map(|t|&t.clips).find(|c|s.project.assets.iter().any(|a|a.id==c.asset_id&&a.kind==kelios_project::AssetKind::Audio)).map(|c|c.id.clone()));
                            if let Some(id)=clip{choose.call(id);}
                        }
                        if value=="transcript" {if let Some(t)=session.peek().as_ref().and_then(|s|s.project.transcripts.first()){transcript_id.set(t.id.clone());}}
                        modality.set(value);evidence.set(None);
                    }}
                    if modality()=="transcribe" {
                        input{aria_label:"Transcription model",placeholder:"Transcription model ID",value:"{transcription_model}",disabled:busy(),oninput:move|e|transcription_model.set(e.value())}
                        small{"Sends only this audio range to your selected provider. Requires an OpenAI-compatible timestamped transcription model; charges apply."}
                    }
                    if modality()=="transcript" {
                        SettingsSelect{aria_label:"Imported transcript".to_owned(),selected:transcript_id,options:session.read().as_ref().map(|s|s.project.transcripts.iter().map(|t|(t.id.clone(),t.id.clone())).collect::<Vec<_>>()).unwrap_or_default(),disabled:busy(),on_change:move|value|transcript_id.set(value)}
                    }
                    div{class:"editor-ai-analysis-range",
                        label{"Start (seconds)", input{r#type:"number",min:"0",step:"0.001",value:"{start}",disabled:busy(),oninput:move|e|{start.set(e.value());evidence.set(None);}}}
                        label{"End (seconds)", input{r#type:"number",min:"0",step:"0.001",value:"{end}",disabled:busy(),oninput:move|e|{end.set(e.value());evidence.set(None);}}}
                    }
                    if modality()!="transcribe" {small{"Analysis stays local. Attaching sends the reviewed evidence to your selected model; charges and provider policies apply."}}
                    if let Some(value)=ready {
                        if let Some(frames)=value["evidence"]["frames"].as_array(){
                            div{class:"editor-ai-analysis-frames",for frame in frames {if let Some(url)=frame["data_url"].as_str(){img{src:"{url}",alt:"Sampled source frame"}}}}
                            small{"Source frames only—not the composed preview. Use an image-capable model."}
                        }else if value["evidence"]["kind"]=="local_amplitude_measurement" {
                            p{"Audio levels measured. Low amplitude is not proof of silence or a mistake."}
                        }else {
                            div{class:"editor-ai-analysis-transcript",for word in value["evidence"]["words"].as_array().cloned().unwrap_or_default(){span{"{word[\"text\"].as_str().unwrap_or_default()} "}}}
                            small{"Word timing may be estimated or provider-inferred. Review before editing."}
                        }
                        button{class:"editor-ai-primary",onclick:move |_|{
                            attachment.set(Some(serde_json::json!({"evidence_id":value["evidence_id"],"send_frames":value["evidence"]["kind"]=="local_sampled_frames"})));
                            open.set(false);
                        },"Attach to next message"}
                    }
                    if !error.read().is_empty(){p{class:"editor-ai-error","{error}"}}
                    div{class:"editor-ai-model-dialog-actions",
                        button{class:"editor-ai-secondary",onclick:move |_|cancel.call(()),if busy(){"Stop"}else{"Cancel"}}
                        button{class:"editor-ai-primary",disabled:busy()||disabled,onclick:move |_|analyze.call(()),if busy(){"Analyzing…"}else if modality()=="transcribe"{"Send audio for transcription"}else{"Analyze locally"}}
                    }
                }
            }
    }
}
