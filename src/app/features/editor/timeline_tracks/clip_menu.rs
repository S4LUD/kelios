use super::*;
use lucide_dioxus::{ChevronRight, Copy, Gauge, Trash, SlidersHorizontal, Palette};

#[derive(Clone, PartialEq)]
pub(super) struct ClipSpeedMenu {
    pub(super) audio: bool,
    pub(super) show_speed: bool,
    pub(super) can_speed: bool,
    pub(super) clip_id: String,
    pub(super) owner_path: String,
    pub(super) owner_session: Option<String>,
    pub(super) x: f64,
    pub(super) y: f64,
}

pub(super) fn render_clip_menu(
    project: &ProjectManifest,
    signals: ClipInteractionSignals,
    visible:Option<ClipSpeedMenu>,
    closing:bool,
) -> Element {
    let ClipInteractionSignals {
        session,
        busy,
        error,
        can_undo,
        can_redo,
        mut clip_speed_menu,
        mut fit_captions,
        ..
    } = signals;
    let enhance=try_consume_context::<editor_video_adjustments::ClipEnhanceActions>();
    let selection_count=visible.as_ref().map_or(0,|menu|timeline_selection::menu_selection_ids(&menu.clip_id).len());
    let multiple=selection_count>1;
    rsx! {
    if let Some(menu) = visible.as_ref().filter(|menu| session.read().as_ref().is_some_and(|owner|
        owner.output_path == menu.owner_path && owner.native_session_id() == menu.owner_session)) {
        if let Some(current_speed) = project.tracks.iter().flat_map(|track| &track.clips).find(|clip| clip.id == menu.clip_id).map(|clip| clip.speed_milli) {
            Fragment {key:"{menu.clip_id}:{menu.x}:{menu.y}:{menu.show_speed}",
            if menu.show_speed && !closing && !multiple {
                button {class:"clip-speed-menu-dismiss",r#type:"button",tabindex:"-1",aria_label:"Close clip speed",
                    onclick:move |event|{event.stop_propagation();clip_speed_menu.set(None);}
                }
            }
            div {id:"editor-video-clip-menu",class:if multiple {"dropdown-menu element-context-menu clip-speed-menu"}else if menu.audio || menu.show_speed {"clip-speed-menu"}else{"dropdown-menu element-context-menu clip-speed-menu"}, role:if menu.show_speed && !multiple {"group"}else{"menu"}, aria_label: if multiple {"Selection actions"}else if menu.audio {"Audio clip actions"}else if menu.show_speed {"Clip speed"}else{"Video clip actions"}, tabindex: "-1", autofocus: true,
                onmounted:{let(x,y)=(menu.x,menu.y);move |_|place_context_menu("editor-video-clip-menu",x,y)},
                "data-bubble-closing":closing.to_string(),
                inert:closing.then_some(""),
                style: format!("left: {:.1}px; top: {:.1}px;visibility:hidden;", menu.x, menu.y),
                onpointerdown: move |event| event.stop_propagation(),
                onclick: move |event| event.stop_propagation(),
                onkeydown: move |event| {
                    event.stop_propagation();
                    if event.key()==Key::Escape { event.prevent_default();
                        if let Some(mut menu)=clip_speed_menu().filter(|menu|menu.show_speed) {menu.show_speed=false;clip_speed_menu.set(Some(menu));}else{clip_speed_menu.set(None);}
                    }
                    if event.key()==Key::ArrowRight && web_sys::window().and_then(|w|w.document()).and_then(|d|d.active_element()).is_some_and(|node|node.get_attribute("aria-haspopup").as_deref()==Some("true")) {
                        event.prevent_default();if let Some(mut menu)=clip_speed_menu(){menu.show_speed=true;clip_speed_menu.set(Some(menu));}
                    }
                    if matches!(event.key(),Key::ArrowDown|Key::ArrowUp|Key::Home|Key::End) && !clip_speed_menu().is_some_and(|menu|menu.show_speed) {
                        event.prevent_default();
                        if let Some(doc)=web_sys::window().and_then(|w|w.document()) {
                            if let Ok(items)=doc.query_selector_all("#editor-video-clip-menu [role='menuitem']:not(:disabled)") {
                                let count=items.length();
                                if count>0 {
                                    let active=doc.active_element();
                                    let index=(0..count).find(|i|items.item(*i).is_some_and(|node|active.as_ref().is_some_and(|el|node.is_same_node(Some(el))))).unwrap_or(0);
                                    let next=match event.key(){Key::Home=>0,Key::End=>count-1,Key::ArrowUp=>(index+count-1)%count,_=>(index+1)%count};
                                    if let Some(node)=items.item(next).and_then(|node|node.dyn_into::<web_sys::HtmlElement>().ok()) {let _=node.focus();}
                                }
                            }
                        }
                    }
                },
                div {class:"editor-context-heading",span {if multiple {"{selection_count} clips selected"}else if menu.show_speed {"Clip speed"}else{"Clip actions"}}
                    button {r#type:"button",class:"editor-context-close",aria_label:"Close clip settings",disabled:closing,
                        onclick:move |_|clip_speed_menu.set(None),X {size:14}}
                }
                if multiple {
                    timeline_selection::SelectionActions {target:menu.clip_id.clone(),on_close:move |_|clip_speed_menu.set(None)}
                } else if menu.audio {
                    timeline_selection::LinkControls {menu:true}
                    story_guide_timeline::GuideToggle {clip_id:menu.clip_id.clone(),on_close:move |_|clip_speed_menu.set(None)}
                    if narration_creator::can_export_voice(project,&menu.clip_id) {
                        button {class:"dropdown-option",role:"menuitem",disabled:busy()||editor_commands::editor_edits_pending(),
                            onclick:{let id=menu.clip_id.clone();let owner=(menu.owner_path.clone(),menu.owner_session.clone());move |_|{
                                clip_speed_menu.set(None);
                                if session.peek().as_ref().is_some_and(|s|s.output_path==owner.0 && s.native_session_id()==owner.1){narration_creator::export_voice_clip(id.clone(),session,error);}
                            }},
                            lucide_dioxus::Download {size:15} "Export audio…"}
                    }
                    button { disabled:busy() || !project.audio_duration_trimmed_to_video(&menu.clip_id).is_ok_and(|duration|project.tracks.iter().flat_map(|track|&track.clips).any(|clip|clip.id==menu.clip_id && duration<clip.duration_ticks)),
                        onclick:{let id=menu.clip_id.clone(); move |_| {
                            clip_speed_menu.set(None);
                            submit_editor_edit(EditOperation::TrimAudioToVideoEnd{clip_id:id.clone()},session,busy,error,can_undo,can_redo);
                        }},
                        "Trim to video end"
                    }
                } else if menu.show_speed {
                editor_timeline::TrackSpeedPicker {
                        value: Some(current_speed), disabled: busy(), scope_label: "Clip speed".to_owned(),
                        on_select: {
                            let clip_id = menu.clip_id.clone();
                            let owner_path = menu.owner_path.clone();
                            let owner_session = menu.owner_session.clone();
                            move |speed| {
                                clip_speed_menu.set(None);
                                if busy() || current_speed == speed { return; }
                                if !session.peek().as_ref().is_some_and(|owner| owner.output_path == owner_path && owner.native_session_id() == owner_session) { return; }
                                submit_editor_edit(EditOperation::SetClipSpeed { clip_id: clip_id.clone(), speed_milli: speed }, session, busy, error, can_undo, can_redo);
                            }
                        }
                }
                } else {
                    timeline_selection::LinkControls {menu:true}
                    button {class:"dropdown-option",role:"menuitem",disabled:busy()||editor_commands::editor_edits_pending(),
                        onclick:{let id=menu.clip_id.clone();let owner=(menu.owner_path.clone(),menu.owner_session.clone());move |_| {
                            clip_speed_menu.set(None);
                            if !session.peek().as_ref().is_some_and(|s|s.output_path==owner.0 && s.native_session_id()==owner.1) {return;}
                            submit_editor_edit(EditOperation::DuplicateVideo {clip_id:id.clone()},session,busy,error,can_undo,can_redo);
                        }},Copy {size:15}"Duplicate"
                    }
                    button {class:"dropdown-option",role:"menuitem",aria_haspopup:"dialog",disabled:busy()||enhance.is_none()||editor_video_adjustments::enhance_scope(project,Some(&menu.clip_id)).is_none(),
                        onclick:{let id=menu.clip_id.clone();let owner=(menu.owner_path.clone(),menu.owner_session.clone());move |_| {
                            clip_speed_menu.set(None);
                            if !session.peek().as_ref().is_some_and(|s|s.output_path==owner.0 && s.native_session_id()==owner.1) {return;}
                            if let Some(actions)=enhance {actions.open_filters.call(id.clone());}
                        }},Palette {size:15}"Filters"
                    }
                    button {class:"dropdown-option",role:"menuitem",aria_haspopup:"dialog",disabled:busy()||enhance.is_none()||editor_video_adjustments::enhance_scope(project,Some(&menu.clip_id)).is_none(),
                        onclick:{let id=menu.clip_id.clone();let owner=(menu.owner_path.clone(),menu.owner_session.clone());move |_| {
                            clip_speed_menu.set(None);
                            if !session.peek().as_ref().is_some_and(|s|s.output_path==owner.0 && s.native_session_id()==owner.1) {return;}
                            if let Some(actions)=enhance {actions.open.call(id.clone());}
                        }},SlidersHorizontal {size:15}"Enhance"
                    }
                    if project.tracks.iter().flat_map(|t|&t.clips).find(|c|c.id==menu.clip_id).is_some_and(|c|project.assets.iter().any(|a|a.id==c.asset_id&&a.kind==AssetKind::Image))&&!project.transcripts.iter().all(|t|t.segments.is_empty()) {
                        button{class:"dropdown-option",role:"menuitem",disabled:busy()||editor_commands::editor_edits_pending(),
                            onclick:{let id=menu.clip_id.clone();move |_|{clip_speed_menu.set(None);fit_captions.set(Some(id.clone()));}},
                            lucide_dioxus::Captions{size:15}"Fit to captions…"}
                    }
                    if menu.can_speed {
                        button {class:"dropdown-option",role:"menuitem",aria_haspopup:"true",disabled:busy(),
                            onclick:move |_| {if let Some(mut menu)=clip_speed_menu(){menu.show_speed=true;clip_speed_menu.set(Some(menu));}},
                            Gauge {size:15}"Speed" ChevronRight {size:15}
                        }
                    }
                    button {class:"dropdown-option",role:"menuitem",disabled:busy()||editor_commands::editor_edits_pending(),
                        onclick:{let id=menu.clip_id.clone();let owner=(menu.owner_path.clone(),menu.owner_session.clone());move |_| {
                            clip_speed_menu.set(None);
                            if !session.peek().as_ref().is_some_and(|s|s.output_path==owner.0 && s.native_session_id()==owner.1) {return;}
                            submit_editor_edit(EditOperation::DeleteClip {clip_id:id.clone()},session,busy,error,can_undo,can_redo);
                        }},Trash {size:15}"Delete"
                    }
                }
            }
            }
        }
    }
    }
}
