use super::*;
use super::editor_timeline_support::{TimelineTimeMap,timeline_cut_classes};
#[path = "captions/drag_commit.rs"]
mod drag_commit;
fn caption_selection_id(segment: &str) -> String {
    format!("caption-segment:{segment}")
}
#[derive(Clone)]
struct CaptionDrag {
    id: String,
    pointer: i32,
    x: f64,
    width: f64,
    mode: u8,
    active: bool,
    start: u64,
    end: u64,
    next_start: u64,
    next_end: u64,
    lower: u64,
    upper: u64,
    revision: Option<EditorRevisionInfo>,
    snap: Option<u64>,
    valid: bool,
    committing: bool,
    owner: String,
    native: Option<String>,
    project: std::rc::Rc<ProjectManifest>,
}
fn caption_time(value: u64, ticks: f64) -> String {
    fmt_timeline_time(value as f64 / ticks, true)
}
fn caption_duration_label(value: u64, ticks: f64) -> String {
    let seconds=format!("{:.2}",value as f64 / ticks.max(1.0));
    format!("{}s",seconds.trim_end_matches('0').trim_end_matches('.'))
}
pub(super) fn parse_caption_time(value: &str, ticks: f64) -> Option<u64> {
    let parts = value.trim().split(':').collect::<Vec<_>>();
    if parts.is_empty() || parts.len() > 3 {
        return None;
    }
    let mut seconds = 0.0;
    for (i, part) in parts.iter().enumerate() {
        let number = part.parse::<f64>().ok()?;
        if !number.is_finite()
            || number < 0.0
            || (i > 0 && number >= 60.0)
            || (i + 1 < parts.len() && number.fract() != 0.0)
        {
            return None;
        }
        seconds = seconds * 60.0 + number;
    }
    let result = seconds * ticks;
    (result.is_finite() && result < u64::MAX as f64).then(|| result.round() as u64)
}

#[component]
pub(super) fn CaptionTimeline(
    project: ProjectManifest,
    selected_clip: String,
    on_select: EventHandler<String>,
    session: Signal<Option<EditorSessionInfo>>,
    busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
    mut playing: Signal<bool>,
    mut playhead_seconds: Signal<f64>,
    magnetic_snapping: Signal<bool>,
    trim_edge:Option<u64>,
) -> Element {
    let mut dragging = use_signal(|| None::<CaptionDrag>);
    let mut suppress_click = use_signal(|| false);
    let saving = use_signal(|| false);
    let project_snapshot = std::rc::Rc::new(project.clone());
    use_effect(move || {
        let current = session.read();
        let stale = dragging.peek().as_ref().is_some_and(|drag| {
            !drag.owns_session(current.as_ref())
                || (!drag.committing && !drag.matches_project(current.as_ref()))
        });
        if stale {
            dragging.set(None);
        }
    });
    use_drop(move || {
        if *saving.peek() {
            let mut busy = busy;
            busy.set(false);
        }
    });
    let duration = project.duration_ticks.max(1) as f64;
    let time_map=std::rc::Rc::new(TimelineTimeMap::new(&project));
    let ticks = f64::from(project.timebase.ticks_per_second.max(1));
    rsx! {
        for transcript in project.transcripts.iter().filter(|t| !t.segments.is_empty()) {
            div {class:"timeline-track-row",key:"caption-track-{transcript.id}",
                div {class:"timeline-track-label",title:"Captions",aria_label:"Captions",Captions {size:18,stroke_width:2}}
                div {class:"timeline-lane",id:"caption-lane-{transcript.id}",onclick:move |event|{event.stop_propagation();if !timeline_selection::consume_click(){on_select.call(String::new());}},
                    span {class:"timeline-playhead-segment",aria_hidden:"true"}
                    if let Some(edge)=trim_edge {
                        span {class:"timeline-trim-guide",style:format!("left:{:.8}%;",time_map.percent(edge).clamp(0.0,100.0)),aria_hidden:"true"}
                    }
                    if let Some(target)=timeline_selection::snap_target() {
                        span {class:"timeline-snap-guide",style:format!("left:{:.8}%;",time_map.percent(target)),aria_hidden:"true"}
                    }
                    if let Some(snap)=dragging().filter(|d|transcript.segments.iter().any(|s|s.id==d.id)).and_then(|d|d.snap) {
                        span {class:"timeline-snap-guide",style:format!("left:{:.8}%;",time_map.percent(snap)),aria_hidden:"true"}
                    }
                    for (caption_index,segment) in transcript.segments.iter().enumerate() {
                        {
                            let id=caption_selection_id(&segment.id);
                            let segment_id=segment.id.clone();
                            let start=segment.start_ticks;
                            let end=segment.end_ticks;
                            let cut_classes=timeline_cut_classes(
                                transcript.segments.iter().any(|other|other.id!=segment.id&&other.end_ticks==start),
                                transcript.segments.iter().any(|other|other.id!=segment.id&&other.start_ticks==end));
                            let lane_id=format!("caption-lane-{}",transcript.id);
                            let lower=transcript.segments.iter().filter(|s|s.end_ticks<=start && s.id!=segment.id).map(|s|s.end_ticks).max().unwrap_or(0);
                            let upper=transcript.segments.iter().filter(|s|s.start_ticks>=end && s.id!=segment.id).map(|s|s.start_ticks).min().unwrap_or(project.duration_ticks);
                            let arm_id=id.clone();
                            let drag_id=segment.id.clone();
                            let drag_project=project_snapshot.clone();
                            let arm=move |event:PointerEvent,mode:u8| {
                                if dragging.peek().as_ref().is_some_and(|drag|drag.committing) {return;}
                                let transform=match mode {0=>kelios_project::SelectionTransform::Move,1=>kelios_project::SelectionTransform::TrimStart,_=>kelios_project::SelectionTransform::TrimEnd};
                                if timeline_selection::arm(&arm_id,&arm_id,&event,transform) {return;}
                                if busy() || event.data().trigger_button()!=Some(dioxus::html::input_data::MouseButton::Primary) {return;}
                                let Some(document)=web_sys::window().and_then(|w|w.document()) else {return;};
                                let Some(lane)=document.get_element_by_id(&lane_id) else {return;};
                                let Some(button)=document.get_element_by_id(&arm_id).and_then(|e|e.dyn_into::<web_sys::HtmlElement>().ok()) else {return;};
                                let width=lane.get_bounding_client_rect().width();if width<=0.0 {return;}
                                let Some(current)=session.peek().clone() else {return;};
                                if current.project!=*drag_project {return;}
                                event.prevent_default();event.stop_propagation();
                                suppress_click.set(false);
                                let _=button.set_pointer_capture(event.data().pointer_id());
                                on_select.call(arm_id.clone());
                                dragging.set(Some(CaptionDrag{id:drag_id.clone(),pointer:event.data().pointer_id(),x:event.data().client_coordinates().x,width,
                                    mode,active:false,start,end,next_start:start,next_end:end,lower,upper,
                                    revision:current.edit_revision.clone(),snap:None,valid:true,committing:false,
                                    owner:current.output_path.clone(),native:current.native_session_id(),project:drag_project.clone()}));
                            };
                            let mut arm_move=arm.clone();let mut arm_start=arm.clone();let mut arm_end=arm;
                            let pointer_id=segment.id.clone();let release_id=id.clone();
                            let cancel_id=segment.id.clone();
                            let lost_id=segment.id.clone();
                            let targets=std::rc::Rc::new(project.tracks.iter().flat_map(|t|&t.clips)
                                .flat_map(|c|[c.timeline_start_ticks,c.timeline_start_ticks+c.duration_ticks])
                                .chain(project.transcripts.iter().flat_map(|t|&t.segments).filter(|s|s.id!=segment.id).flat_map(|s|[s.start_ticks,s.end_ticks]))
                                .chain([0,project.duration_ticks]).collect::<Vec<_>>());
                            let occupied=std::rc::Rc::new(transcript.segments.iter().filter(|s|s.id!=segment.id).map(|s|(s.start_ticks,s.end_ticks)).collect::<Vec<_>>());
                            let preview=dragging.read().as_ref().filter(|d|d.id==segment.id && d.active).map(|d|(d.next_start,d.next_end)).unwrap_or((start,end));
                            let preview=timeline_selection::preview(&id).map(|(start,len)|(start,start+len)).unwrap_or(preview);
                            let duration_label=caption_duration_label(time_map.span(preview.0,preview.1.saturating_sub(preview.0)).1,ticks);
                            let selected=selected_clip==id || timeline_selection::selected(&id);
                            let drag_map=time_map.clone();
                            let choose=move |edit:bool,position:Option<(f64,f64)>| {
                                if busy() {return;}
                                let id=caption_selection_id(&segment_id);
                                on_select.call(id.clone());
                                if let Some((x,y))=position {
                                    element_editor::request_element_menu(id,x,y);
                                } else {
                                    if edit {element_editor::request_element_settings(id);}
                                }
                            };
                            let choose_click=choose.clone();
                            let choose_edit=choose.clone();
                            let choose_keyboard=choose.clone();
                            let choose_menu=choose;
                            rsx! {
                                button {
                                    id:"{id}",key:"{segment.id}",
                                    "data-timeline-ordinal":caption_index+1,
                                    class:format!("{}{cut_classes}",if dragging.read().as_ref().is_some_and(|d|d.id==segment.id && d.active && !d.valid) {"timeline-clip timeline-caption-clip invalid"}else if selected {"timeline-clip timeline-caption-clip selected"}else if !project.captions_enabled {"timeline-clip timeline-caption-clip muted"}else{"timeline-clip timeline-caption-clip"}),
                                    style:{let (start,len)=time_map.span(preview.0,preview.1-preview.0);format!("left:{:.8}%;width:{:.8}%;",start as f64*100.0/time_map.display_duration() as f64,len as f64*100.0/time_map.display_duration() as f64)},
                                    min_width: if time_map.span(preview.0,preview.1-preview.0).1==0 {"2px"}else{"0"},
                                    title:format!("Caption {} · {} · {:.2}–{:.2}s · Double-click to edit",caption_index+1,segment.text(),start as f64/ticks,end as f64/ticks),
                                    aria_label:format!("Caption: {} · Duration {}",segment.text(),duration_label),aria_pressed:selected,disabled:busy(),
                                    onclick:move |event| {
                                        if event.modifiers().ctrl() {timeline_selection::consume_click();event.stop_propagation();return;}
                                        if timeline_selection::consume_click() {event.stop_propagation();return;}
                                        if suppress_click() {suppress_click.set(false);event.stop_propagation();return;}
                                        event.stop_propagation(); choose_click(false,None);
                                        playing.set(false); let seconds=start as f64/ticks; playhead_seconds.set(seconds);
                                        if let Some(media)=editor_preview_media() {let _=media.pause();}
                                        seek_editor_media_to_timeline(seconds,false);
                                    },
                                    onpointerdown:move |event|arm_move(event,0),
                                    onpointermove:move |event| {
                                        if timeline_selection::move_pointer(&event) {return;}
                                        let Some(mut drag)=dragging() else {return;};
                                        if drag.committing || drag.id!=pointer_id || drag.pointer!=event.data().pointer_id() {return;}
                                        if !drag.matches_project(session.peek().as_ref()) {dragging.set(None);return;}
                                        let delta=event.data().client_coordinates().x-drag.x;
                                        if !drag.active && delta.abs()<4.0 {return;}
                                        drag.active=true;event.prevent_default();event.stop_propagation();
                                        let shift=drag_map.drag_delta(if drag.mode==2 {drag.end}else{drag.start},delta,drag.width);
                                        let minimum=(ticks/10.0).round().max(1.0) as u64;
                                        let (raw,bounds,offset)=match drag.mode {
                                            0=>(drag.start as f64+shift,0..=(duration as u64).saturating_sub(drag.end-drag.start),Some(drag.end-drag.start)),
                                            1=>(drag.start as f64+shift,drag.lower..=drag.end.saturating_sub(minimum).max(drag.lower),None),
                                            _=>(drag.end as f64+shift,drag.start.saturating_add(minimum).min(drag.upper)..=drag.upper,None),
                                        };
                                        let value=raw.clamp(*bounds.start() as f64,*bounds.end() as f64).round() as u64;
                                        let mut snapped=None;
                                        if magnetic_snapping() && !event.modifiers().alt() {
                                            let mut edges=targets.as_ref().clone();edges.push((playhead_seconds()*ticks).round() as u64);
                                            snapped=editor_timeline_support::magnetic_snap_position_with_distance(raw,bounds,offset,&edges,8.0/drag.width*drag_map.display_duration() as f64,|value|{
                                                if drag.mode!=0 {return true;}
                                                let end=value+(drag.end-drag.start);
                                                occupied.iter().all(|(a,b)|value>=*b || end<=*a)
                                            },|a,b|drag_map.distance(a,b));
                                        }
                                        let (value,snap)=snapped.map_or((value,None),|(v,s)|(v,Some(s)));drag.snap=snap;
                                        match drag.mode {0=>{drag.next_start=value;drag.next_end=value+(drag.end-drag.start);},1=>drag.next_start=value,_=>drag.next_end=value}
                                        drag.valid=occupied.iter().all(|(a,b)|drag.next_start>=*b || drag.next_end<=*a);
                                        dragging.set(Some(drag));
                                    },
                                    onpointerup:move |event| {
                                        if timeline_selection::finish(&event,true) {return;}
                                        let Some(drag)=dragging() else {return;};
                                        if drag.committing || drag.id!=release_id.strip_prefix("caption-segment:").unwrap_or_default() || drag.pointer!=event.data().pointer_id() {return;}
                                        // Install pending-save state before releasing pointer capture:
                                        // lostpointercapture must not erase the dropped position.
                                        let save=drag.active && drag.valid && drag.matches_project(session.peek().as_ref())
                                            && (drag.start,drag.end)!=(drag.next_start,drag.next_end);
                                        if save {
                                            drag_commit::submit(dragging,saving,session,busy,error,can_undo,can_redo);
                                        } else {
                                            dragging.set(None);
                                        }
                                        if let Some(button)=web_sys::window().and_then(|w|w.document()).and_then(|d|d.get_element_by_id(&release_id)).and_then(|e|e.dyn_into::<web_sys::HtmlElement>().ok()) {let _=button.release_pointer_capture(drag.pointer);}
                                        if !drag.active {return;}
                                        event.stop_propagation();suppress_click.set(true);
                                        if !drag.valid {let mut error=error;error.set("Drop the caption in an empty space.".into());return;}
                                    },
                                    onpointercancel:move |event|{if timeline_selection::finish(&event,false) {return;} if dragging.read().as_ref().is_some_and(|d|!d.committing && d.id==cancel_id && d.pointer==event.data().pointer_id()) {dragging.set(None);}},
                                    onlostpointercapture:move |event|{if timeline_selection::finish(&event,false) {return;} if dragging.read().as_ref().is_some_and(|d|!d.committing && d.id==lost_id && d.pointer==event.data().pointer_id()) {dragging.set(None);}},
                                    ondoubleclick:move |event| {event.stop_propagation();choose_edit(true,None);},
                                    oncontextmenu:move |event| {event.prevent_default();event.stop_propagation();
                                        let point=event.data().client_coordinates();choose_menu(false,Some((point.x,point.y)));
                                    },
                                    onkeydown:move |event| {
                                        if event.key()==Key::Enter {event.prevent_default();event.stop_propagation();choose_keyboard(true,None);}
                                    },
                                    span {class:"timeline-caption-duration",aria_hidden:"true","{duration_label}"}
                                    span {class:"timeline-caption-label","{segment.text()}"}
                                    if selected {
                                        span {class:"timeline-clip-resize-handle start",title:"Adjust caption start",onpointerdown:move |event|arm_start(event,1)}
                                        span {class:"timeline-clip-resize-handle end",title:"Adjust caption end",onpointerdown:move |event|arm_end(event,2)}
                                    }
                                }
                            }
                        }
                    }
                }
                div {class:"timeline-add-spacer",aria_hidden:"true"}
            }
        }
    }
}

/// Only the caption fields live here; menu, selection, inspector chrome and
/// open/close behavior are owned by the shared clip settings flow.
#[component]
pub(super) fn CaptionStyleControls(session:Signal<Option<EditorSessionInfo>>,busy:Signal<bool>,error:Signal<String>,can_undo:Signal<bool>,can_redo:Signal<bool>) -> Element {
    let settings=session.read().as_ref().map_or(Default::default(),|active|active.project.caption_highlight);
    let counts=session.read().as_ref().map(|active|{
        let segments=active.project.transcripts.first().map(|track|track.segments.as_slice()).unwrap_or_default();
        (segments.iter().filter(|segment|active.project.caption_sync_state(segment)==kelios_project::CaptionSyncState::Aligned).count(),segments.len(),
            segments.iter().any(|segment|active.project.caption_sync_state(segment)==kelios_project::CaptionSyncState::Outdated))
    }).unwrap_or_default();
    let launch=try_consume_context::<automatic_captions::CaptionSyncLaunch>();
    let disabled=busy()||editor_commands::editor_edits_pending();
    rsx! {
        span {class:"editor-caption-style-label","Caption style"}
        div {class:"segmented app-choice-switch editor-caption-style-picker",role:"group",aria_label:"Caption style",
            for (style,label) in [(kelios_project::CaptionStyle::Box,"Box"),(kelios_project::CaptionStyle::Outline,"Outline"),(kelios_project::CaptionStyle::Minimal,"Minimal")] {
                button {class:if session.read().as_ref().is_some_and(|active|active.project.caption_style==style){"seg active"}else{"seg"},
                    aria_pressed:session.read().as_ref().is_some_and(|active|active.project.caption_style==style),disabled:busy(),
                    onclick:move |_|submit_editor_edit(EditOperation::SetCaptionStyle {style},session,busy,error,can_undo,can_redo),"{label}"}
            }
        }
        div {class:"caption-word-controls",
            div {class:"context-help-heading",label {class:"caption-word-toggle",input {r#type:"checkbox",checked:settings.enabled,disabled,
                onchange:move |event|submit_editor_edit(EditOperation::SetCaptionHighlight{enabled:event.checked(),color_rgb:settings.color_rgb},session,busy,error,can_undo,can_redo)}
                "Word highlight"
            }
                InfoHint {label:"Word highlight",text:"Highlights the current spoken word using synced audio timing. Silence leaves all words unhighlighted. Sync currently supports English only. Text corrections or replaced audio require syncing again."}
            }
            if settings.enabled {
                label {class:"caption-word-color","Highlight color",input {r#type:"color",value:format!("#{:06x}",settings.color_rgb),disabled,
                    onchange:move |event|{if let Ok(color_rgb)=u32::from_str_radix(event.value().trim_start_matches('#'),16){submit_editor_edit(EditOperation::SetCaptionHighlight{enabled:settings.enabled,color_rgb},session,busy,error,can_undo,can_redo);}}}}
                p {class:"voiceover-note",if counts.2 {"Word timing outdated · Sync again"}else if counts.0==0 {"Word timing not synced"}else{ "{counts.0} / {counts.1} captions synced"}}
                button {class:"secondary compact",disabled:disabled||launch.is_none()||counts.1==0,
                    onclick:move |_|{if let Some(mut launch)=launch{launch.open.set(true);}},"Sync words to audio…"}
            }
        }
    }
}

#[component]
pub(super) fn CaptionControls(
    transcript_id: String,
    segment: kelios_project::TranscriptSegment,
    ticks: f64,
    session: Signal<Option<EditorSessionInfo>>,
    busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
) -> Element {
    let initial_text = segment.text();
    let initial_start = caption_time(segment.start_ticks, ticks);
    let initial_end = caption_time(segment.end_ticks, ticks);
    let mut draft = use_signal(move || initial_text);
    let mut start_text = use_signal(move || initial_start);
    let mut end_text = use_signal(move || initial_end);
    rsx! {
                    div {class:"app-dialog-body editor-tools-body element-settings-body",role:"region",aria_label:"Caption settings controls",tabindex:"0",
                        label {"Text",textarea {class:"app-text-field caption-text-field",aria_label:"Caption text",rows:"4",maxlength:"100000",value:"{draft}",disabled:busy(),oninput:move |event|draft.set(event.value())}}
                        div {class:"editor-manual-caption-timing",
                            label {"Start",input {class:"app-text-field",aria_label:"Caption start",value:"{start_text}",disabled:busy(),oninput:move |event|start_text.set(event.value())}}
                            label {"End",input {class:"app-text-field",aria_label:"Caption end",value:"{end_text}",disabled:busy(),oninput:move |event|end_text.set(event.value())}}
                        }
                        CaptionStyleControls {session,busy,error,can_undo,can_redo}
                        p {class:"editor-panel-hint","Style applies to all captions in the video."}
                        if !error().is_empty() {p {role:"alert",class:"editor-caption-form-error","{error}"}}
                        button {class:"app-primary-action",disabled:busy()||draft().trim().is_empty()||parse_caption_time(&start_text(),ticks).zip(parse_caption_time(&end_text(),ticks)).is_none_or(|(a,b)|a>=b)
                            || (draft().split_whitespace().collect::<Vec<_>>().join(" ")==segment.text() && start_text()==caption_time(segment.start_ticks,ticks) && end_text()==caption_time(segment.end_ticks,ticks)),
                            onclick:move |_|{if let Some((start_ticks,end_ticks))=parse_caption_time(&start_text(),ticks).zip(parse_caption_time(&end_text(),ticks)) {
                                let start_ticks=if start_text()==caption_time(segment.start_ticks,ticks) {segment.start_ticks}else{start_ticks};
                                let end_ticks=if end_text()==caption_time(segment.end_ticks,ticks) {segment.end_ticks}else{end_ticks};
                                if let Some(active)=session.read().as_ref() {
                                    if end_ticks>active.project.duration_ticks {let mut error=error;error.set("Choose a time within the video.".into());return;}
                                    if active.project.transcripts.iter().find(|t|t.id==transcript_id).is_some_and(|t|t.segments.iter().any(|s|s.id!=segment.id && start_ticks<s.end_ticks && end_ticks>s.start_ticks)) {
                                        let mut error=error;error.set("This overlaps another caption. Choose an empty space.".into());return;
                                    }
                                }
                                submit_editor_edit(EditOperation::UpdateCaption{
                                    transcript_id:transcript_id.clone(),segment_id:segment.id.clone(),text:draft(),start_ticks,end_ticks,
                                },session,busy,error,can_undo,can_redo);
                            }},"Save"}
                    }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn caption_durations_are_readable_and_keep_fractional_seconds() {
        for (ticks,label) in [(0,"0s"),(12_000_000,"12s"),(13_000_000,"13s"),(12_340_000,"12.34s"),(100_000,"0.1s")] {
            assert_eq!(caption_duration_label(ticks,1_000_000.0),label);
        }
    }
    #[test]
    fn caption_times_accept_simple_seconds_and_timecodes() {
        assert_eq!(parse_caption_time("5.76", 1_000_000.0), Some(5_760_000));
        assert_eq!(
            parse_caption_time("00:05.760", 1_000_000.0),
            Some(5_760_000)
        );
        assert_eq!(
            parse_caption_time("01:02:03.500", 1_000_000.0),
            Some(3_723_500_000)
        );
        for value in ["NaN", "inf", "-1", "00:60", "1.5:00", "00::01"] {
            assert_eq!(parse_caption_time(value, 1_000_000.0), None);
        }
    }
}
