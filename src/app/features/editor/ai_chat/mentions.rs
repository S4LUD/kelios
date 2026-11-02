use super::*;
use wasm_bindgen::JsCast;

#[derive(Clone, Debug, PartialEq)]
struct Query {
    start: usize,
    end: usize,
    text: String,
}
#[derive(Clone)]
struct Candidate {
    mention: TimelineMention,
    detail: String,
}

pub(super) fn exists(project: &ProjectManifest, id: &str) -> bool {
    project
        .tracks
        .iter()
        .any(|track| track.clips.iter().any(|clip| clip.id == id))
        || id.strip_prefix("caption-segment:").is_some_and(|id| {
            project
                .transcripts
                .iter()
                .any(|t| t.segments.iter().any(|s| s.id == id))
        })
}
fn query_at(text: &str, caret: u32) -> Option<Query> {
    let mut units = 0u32;
    let end = text
        .char_indices()
        .find_map(|(index, ch)| {
            if units >= caret {
                Some(index)
            } else {
                units += ch.len_utf16() as u32;
                None
            }
        })
        .unwrap_or(text.len());
    let start = text[..end].rfind('@')?;
    if start > 0 && !text[..start].chars().last()?.is_whitespace() {
        return None;
    }
    let search = &text[start + 1..end];
    if search.contains(['\n', '\r', '@']) || search.chars().count() > 80 {
        return None;
    }
    Some(Query {
        start,
        end,
        text: search.to_owned(),
    })
}
fn input() -> Option<web_sys::HtmlTextAreaElement> {
    web_sys::window()?
        .document()?
        .get_element_by_id("ai-edit-instruction")?
        .dyn_into()
        .ok()
}
fn current_query(text: &str) -> Option<Query> {
    let input = input()?;
    let caret = input.selection_start().ok()??;
    if input.selection_end().ok()?? != caret {
        return None;
    }
    query_at(text, caret)
}
fn candidates(project: &ProjectManifest, query: &str) -> Vec<Candidate> {
    let mut result = Vec::new();
    let terms = query
        .to_lowercase()
        .split_whitespace()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let seconds = |ticks: u64| ticks as f64 / f64::from(project.timebase.ticks_per_second.max(1));
    for (track_index, track) in project.tracks.iter().enumerate() {
        let mut clips = track.clips.iter().collect::<Vec<_>>();
        clips.sort_by_key(|clip| (clip.timeline_start_ticks, clip.id.as_str()));
        for (index, clip) in clips.into_iter().enumerate() {
            let name = project
                .assets
                .iter()
                .find(|asset| asset.id == clip.asset_id)
                .and_then(|a| a.display_name.as_deref());
            let label = name
                .and_then(|name| name.rsplit(['\\', '/']).next())
                .filter(|s| !s.trim().is_empty())
                .map(|s| {
                    s.chars()
                        .filter(|c| !c.is_control())
                        .take(100)
                        .collect::<String>()
                })
                .unwrap_or_else(|| format!("{} clip {}", track.name, index + 1));
            let label = label
                .chars()
                .filter(|c| !c.is_control())
                .take(100)
                .collect::<String>();
            let detail = format!(
                "{} · Track {} · Clip {} · {:.2}–{:.2}s",
                track.name,
                track_index + 1,
                index + 1,
                seconds(clip.timeline_start_ticks),
                seconds(
                    clip.timeline_start_ticks
                        .saturating_add(clip.duration_ticks)
                )
            );
            let search = format!("{label} {detail} {}", track.kind.stable_name()).to_lowercase();
            if terms.iter().all(|term| search.contains(term)) {
                result.push(Candidate {
                    mention: TimelineMention {
                        id: clip.id.clone(),
                        label,
                    },
                    detail,
                });
            }
        }
    }
    let mut ordinal = 0;
    for transcript in &project.transcripts {
        for segment in &transcript.segments {
            ordinal += 1;
            let label = format!("Caption {ordinal}");
            let text = segment.text();
            let detail = format!(
                "{:.2}–{:.2}s · {}",
                seconds(segment.start_ticks),
                seconds(segment.end_ticks),
                text.chars().take(100).collect::<String>()
            );
            let search = format!("{label} {text}").to_lowercase();
            if terms.iter().all(|term| search.contains(term)) {
                result.push(Candidate {
                    mention: TimelineMention {
                        id: format!("caption-segment:{}", segment.id),
                        label,
                    },
                    detail,
                });
            }
        }
    }
    result
}

#[component]
pub(super) fn MentionChips(items: Vec<TimelineMention>) -> Element {
    rsx! {if !items.is_empty(){div{class:"editor-ai-mention-chips",aria_label:"Attached timeline items",
        for item in items {span{key:"{item.id}",class:"editor-ai-mention-chip",title:item.label.clone(),span{aria_hidden:"true","@"}span{"{item.label}"}}}
    }}}
}

#[component]
pub(super) fn MentionInput(
    mut instruction: Signal<String>,
    mut items: Signal<Vec<TimelineMention>>,
    session: Signal<Option<EditorSessionInfo>>,
    disabled: bool,
    send: EventHandler<()>,
) -> Element {
    let mut query = use_signal(|| None::<Query>);
    let mut selected = use_signal(|| 0usize);
    let mut notice = use_signal(String::new);
    let update = use_callback(move |text: String| {
        let next = current_query(&text);
        if next != *query.peek() {
            selected.set(0);
            query.set(next);
        }
    });
    let matches = session
        .read()
        .as_ref()
        .map(|s| {
            query()
                .map(|q| candidates(&s.project, &q.text))
                .unwrap_or_default()
        })
        .unwrap_or_default();
    let visible = matches.iter().take(50).cloned().collect::<Vec<_>>();
    let active = selected().min(visible.len().saturating_sub(1));
    use_effect(move || {
        let index = selected();
        if query().is_none() {
            return;
        }
        let _ = document::eval(&format!(
            "requestAnimationFrame(()=>{{const m=document.getElementById('ai-timeline-mentions'),r=document.getElementById('ai-mention-option-{index}');if(m&&r){{const a=r.offsetTop,b=a+r.offsetHeight;if(a<m.scrollTop)m.scrollTop=a;else if(b>m.scrollTop+m.clientHeight)m.scrollTop=b-m.clientHeight;}}}});"
        ));
    });
    let choose = use_callback(move |item: TimelineMention| {
        let Some(range) = query.peek().clone() else {
            return;
        };
        let mut text = instruction.peek().clone();
        if range.end > text.len()
            || !text.is_char_boundary(range.start)
            || !text.is_char_boundary(range.end)
            || text.get(range.start..range.end) != Some(format!("@{}", range.text).as_str())
        {
            query.set(None);
            return;
        }
        if items.peek().len() >= 16 && !items.peek().iter().any(|i| i.id == item.id) {
            notice.set("Attach up to 16 timeline items per message.".into());
            return;
        }
        let replacement = format!("@{} ", item.label);
        text.replace_range(range.start..range.end, &replacement);
        if text.chars().count() > 8192 {
            notice.set("The message is too long to add this item.".into());
            return;
        }
        if !items.peek().iter().any(|i| i.id == item.id) {
            items.write().push(item);
        }
        let caret = text[..range.start + replacement.len()]
            .encode_utf16()
            .count();
        instruction.set(text.clone());
        query.set(None);
        notice.set(String::new());
        let encoded = serde_json::to_string(&text).unwrap_or_default();
        let _ = document::eval(&format!(
            "requestAnimationFrame(()=>{{const e=document.getElementById('ai-edit-instruction');if(e&&e.value==={encoded}){{e.focus();e.setSelectionRange({caret},{caret});}}}});"
        ));
    });
    let keyboard_items = visible.clone();
    let count = matches.len();
    rsx! {div{class:"editor-ai-mention-input",
        if !items.read().is_empty(){div{class:"editor-ai-mention-chips",aria_label:"Attached timeline items",
            for item in items() {
                {let id=item.id.clone();let label=item.label.clone();let stale=session.read().as_ref().is_none_or(|s|!exists(&s.project,&id));
                rsx!{span{key:"{id}",class:if stale{"editor-ai-mention-chip stale"}else{"editor-ai-mention-chip"},title:if stale{"Item removed from timeline".to_owned()}else{label.clone()},
                    span{aria_hidden:"true","@"}span{"{label}"}
                    button{r#type:"button",aria_label:"Remove {label} attachment",disabled,onclick:move |_|{
                        items.write().retain(|item|item.id!=id);let next=instruction.peek().replacen(&format!("@{label}"),"",1);instruction.set(next);notice.set(String::new());
                    },X{size:12}}
                }}}
            }
        }}
        if query().is_some()&&!disabled {
            div{id:"ai-timeline-mentions",class:"editor-ai-mention-menu",role:"listbox",aria_label:"Timeline items",
                if visible.is_empty(){p{class:"editor-ai-mention-empty","No matching timeline items"}}
                for (index,candidate) in visible.into_iter().enumerate(){
                    button{id:"ai-mention-option-{index}",key:"{candidate.mention.id}",r#type:"button",role:"option",aria_selected:index==active,
                        class:if index==active{"editor-ai-mention-option selected"}else{"editor-ai-mention-option"},
                        onpointerdown:move|event|event.prevent_default(),onclick:move |_|choose.call(candidate.mention.clone()),
                        span{class:"editor-ai-mention-symbol",aria_hidden:"true","@"}
                        span{class:"editor-ai-mention-option-copy",strong{"{candidate.mention.label}"}small{"{candidate.detail}"}}
                    }
                }
                if count>50{p{class:"editor-ai-mention-empty","Showing 50 of {count} matches. Type to narrow the list."}}
            }
        }
        textarea{id:"ai-edit-instruction",aria_label:"Message the assistant",aria_autocomplete:"list",aria_controls:"ai-timeline-mentions",aria_expanded:query().is_some()&&!disabled,
            aria_activedescendant:if query().is_some()&&!matches.is_empty(){Some(format!("ai-mention-option-{active}"))}else{None},
            rows:"1",maxlength:"8192",placeholder:"Describe an edit, or @ a timeline item…",value:"{instruction}",disabled,
            oninput:move|event|{let text=event.value();instruction.set(text.clone());items.write().retain(|item|text.contains(&format!("@{}",item.label)));notice.set(String::new());update.call(text);},
            onclick:move |_|update.call(instruction.peek().clone()),onblur:move |_|query.set(None),
            onkeyup:move|event|{if matches!(event.key(),Key::ArrowLeft|Key::ArrowRight|Key::Home|Key::End){update.call(instruction.peek().clone());}},
            onkeydown:move|event|{
                if event.is_composing(){return;}
                if event.key()==Key::Enter&&event.modifiers().shift(){query.set(None);return;}
                if query.peek().is_some(){match event.key(){
                    Key::Escape=>{event.prevent_default();event.stop_propagation();query.set(None);return;},
                    Key::ArrowDown|Key::ArrowUp=>{event.prevent_default();if !keyboard_items.is_empty(){selected.set(if event.key()==Key::ArrowDown{(active+1)%keyboard_items.len()}else{(active+keyboard_items.len()-1)%keyboard_items.len()});}return;},
                    Key::Enter|Key::Tab=>{if let Some(item)=keyboard_items.get(active){event.prevent_default();choose.call(item.mention.clone());}else if event.key()==Key::Enter{event.prevent_default();}else{query.set(None);}return;},_=>{}
                }}
                if event.key()==Key::Enter&&!event.modifiers().shift(){event.prevent_default();send.call(());}
            }
        }
        if !notice().is_empty(){p{class:"editor-ai-history-notice",role:"status","{notice}"}}
    }}
}
