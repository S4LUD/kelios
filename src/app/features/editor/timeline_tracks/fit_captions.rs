use super::*;

#[derive(Clone)]
struct CaptionChoice {
    transcript: String,
    id: String,
    label: String,
    start: u64,
    end: u64,
}

#[component]
pub(super) fn FitCaptionDialog(
    clip: String,
    session: Signal<Option<EditorSessionInfo>>,
    busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
    on_close: EventHandler<()>,
) -> Element {
    use_effect(move || {
        let _ = document::eval(
            "requestAnimationFrame(()=>{const d=document.getElementById('fit-media-to-captions');if(d&&!d.open)d.showModal();});",
        );
    });
    let owner = use_hook(move || {
        session.peek().as_ref().map(|s| {
            (
                s.output_path.clone(),
                s.native_session_id(),
                s.edit_revision.clone(),
            )
        })
    });
    let choices = session
        .read()
        .as_ref()
        .map(|s| {
            let ticks = f64::from(s.project.timebase.ticks_per_second.max(1));
            s.project
                .transcripts
                .iter()
                .enumerate()
                .flat_map(|(track, t)| {
                    t.segments
                        .iter()
                        .enumerate()
                        .map(move |(index, segment)| CaptionChoice {
                            transcript: t.id.clone(),
                            id: segment.id.clone(),
                            start: segment.start_ticks,
                            end: segment.end_ticks,
                            label: format!(
                                "Caption {}{} · {:.2}–{:.2}s · {}",
                                index + 1,
                                if s.project.transcripts.len() > 1 {
                                    format!(" (track {})", track + 1)
                                } else {
                                    String::new()
                                },
                                segment.start_ticks as f64 / ticks,
                                segment.end_ticks as f64 / ticks,
                                segment.text().chars().take(50).collect::<String>()
                            ),
                        })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let default_index = session
        .peek()
        .as_ref()
        .and_then(|s| {
            s.project
                .tracks
                .iter()
                .flat_map(|t| &t.clips)
                .find(|c| c.id == clip)
                .map(|c| c.timeline_start_ticks)
        })
        .and_then(|start| {
            choices
                .iter()
                .position(|s| s.start <= start && start < s.end)
        })
        .unwrap_or(0)
        .to_string();
    let initial = default_index.clone();
    let first = use_signal(move || initial);
    let last = use_signal(move || default_index);
    let mut adjust = use_signal(|| true);
    let chosen = first()
        .parse::<usize>()
        .ok()
        .and_then(|i| choices.get(i))
        .zip(last().parse::<usize>().ok().and_then(|i| choices.get(i)));
    let operation = chosen
        .filter(|(a, b)| a.transcript == b.transcript)
        .map(|(a, b)| EditOperation::FitMediaToCaptions {
            clip_id: clip.clone(),
            transcript_id: a.transcript.clone(),
            first_segment_id: a.id.clone(),
            last_segment_id: Some(b.id.clone()),
            adjust_neighbors: adjust(),
        });
    let preview = session
        .read()
        .as_ref()
        .filter(|s| {
            owner.as_ref().is_some_and(|o| {
                s.output_path == o.0 && s.native_session_id() == o.1 && s.edit_revision == o.2
            })
        })
        .map(|s| {
            let mut candidate = s.project.clone();
            let op = operation
                .clone()
                .ok_or_else(|| "Choose captions from the same track.".to_owned())?;
            candidate.apply_edit(op).map_err(|e| e.to_string())?;
            let neighbors = s
                .project
                .tracks
                .iter()
                .flat_map(|t| &t.clips)
                .filter(|c| c.id != clip)
                .filter(|c| {
                    candidate
                        .tracks
                        .iter()
                        .flat_map(|t| &t.clips)
                        .find(|other| other.id == c.id)
                        .is_some_and(|other| other.timeline_start_ticks!=c.timeline_start_ticks||other.duration_ticks!=c.duration_ticks)
                })
                .count();
            Ok::<_, String>(neighbors)
        })
        .unwrap_or_else(|| Err("The opened project changed. Close and reopen this action.".into()));
    let options = choices
        .iter()
        .enumerate()
        .map(|(i, c)| (i.to_string(), c.label.clone()))
        .collect::<Vec<_>>();
    let can_apply = preview.is_ok() && !busy() && !editor_commands::editor_edits_pending();
    rsx! {AppDialog{id:"fit-media-to-captions",title:"Fit media to captions",close_disabled:busy(),on_close:move |_|on_close.call(()),
        div{class:"app-dialog-body",
            label{span{"First caption"}SettingsSelect{aria_label:"First caption".to_owned(),selected:first,options:options.clone(),disabled:busy()}}
            label{span{"Last caption"}SettingsSelect{aria_label:"Last caption".to_owned(),selected:last,options,disabled:busy()}}
            label{class:"creator-consent",input{r#type:"checkbox",checked:adjust(),disabled:busy(),onchange:move|event|adjust.set(event.checked())}span{"Adjust neighboring edges"}}
            match &preview {
                Err(reason)=>rsx!{p{class:"editor-ai-error-reason",role:"alert","{reason}"}},
                Ok(count)=>rsx!{if *count>0{p{class:"voiceover-note",if *count==1{"1 neighboring clip edge will be trimmed."}else{"{count} neighboring clip edges will be trimmed."}" Later media, audio and captions stay in place."}}}
            }
        }
        footer{
            button{class:"secondary compact",disabled:busy(),onclick:move |_|on_close.call(()),"Cancel"}
            button{class:"app-primary-action",disabled:!can_apply,onclick:move |_|{
                if let Some(op)=operation.clone(){submit_editor_edit(op,session,busy,error,can_undo,can_redo);on_close.call(());}
            },"Fit media"}
        }
    }}
}
