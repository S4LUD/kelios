use super::*;
use lucide_dioxus::{Copy, Pencil, Trash};
#[path="element_inspector_target.rs"]
mod inspector_target;

#[derive(Clone,PartialEq)]
pub(super) struct ElementVisualDraft {pub clip_id:String,pub visual:VisualAdjustment,pub committing:bool}
#[derive(Clone,Copy)]
pub(super) struct ElementVisualPreview {pub draft:Signal<Option<ElementVisualDraft>>}
pub(super) fn preview_visual(clip_id:&str,visual:VisualAdjustment) -> VisualAdjustment {
    try_consume_context::<ElementVisualPreview>().and_then(|state|state.draft.read().as_ref().filter(|d|d.clip_id==clip_id).map(|d|d.visual)).unwrap_or(visual)
}
pub(super) fn set_visual_preview(clip_id:&str,visual:VisualAdjustment,committing:bool) {
    if let Some(mut state)=try_consume_context::<ElementVisualPreview>() {
        let next=Some(ElementVisualDraft{clip_id:clip_id.into(),visual,committing});
        if *state.draft.peek()!=next {state.draft.set(next);}
    }
}
pub(super) fn clear_visual_preview(clip_id:&str) {
    if let Some(mut state)=try_consume_context::<ElementVisualPreview>() {
        if state.draft.peek().as_ref().is_some_and(|d|d.clip_id==clip_id){state.draft.set(None);}
    }
}

#[derive(Clone, Copy)]
pub(super) struct ElementActionContext {
    pub menu: Signal<Option<(String, f64, f64)>>,
    pub settings_open: Signal<bool>,
    pub settings_clip: Signal<String>,
    pub text_busy: Signal<bool>,
}

pub(super) fn request_element_settings(clip_id:String) {
    if let Some(mut actions)=try_consume_context::<ElementActionContext>() {
        if (actions.text_busy)() {return;}
        actions.settings_clip.set(clip_id);
        actions.menu.set(None);
        actions.settings_open.set(true);
    }
}

pub(super) fn request_element_menu(clip_id: String, x: f64, y: f64) {
    if let Some(mut actions) = try_consume_context::<ElementActionContext>() {
        if (actions.text_busy)() {
            return;
        }
        actions.settings_open.set(false);
        actions.menu.set(Some((clip_id, x, y)));
    }
}

#[component]
pub(super) fn SelectedElementEditor(
    session: Signal<Option<EditorSessionInfo>>,
    selected_clip: Signal<String>,
    open: Signal<bool>,
    busy: Signal<bool>,
    text_busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
) -> Element {
    let mut actions = consume_context::<ElementActionContext>();
    let selected_clip=inspector_target::use_target(session,selected_clip,actions);
    let mut fonts = use_signal(Vec::<String>::new);
    let mut fonts_loading = use_signal(|| false);
    use_effect(move || {
        let selected = selected_clip();
        let exists = session.read().as_ref().is_some_and(|active| {
            active
                .project
                .tracks
                .iter()
                .filter(|track| matches!(track.kind, TrackKind::Stickers | TrackKind::Audio))
                .flat_map(|track| &track.clips)
                .any(|clip| clip.id == selected)
                || active
                    .project
                    .transcripts
                    .iter()
                    .flat_map(|t| &t.segments)
                    .any(|segment| format!("caption-segment:{}", segment.id) == selected)
        });
        if !exists {
            open.set(false);
        }
        if !exists
            || open()
            || actions
                .menu
                .peek()
                .as_ref()
                .is_some_and(|(id, ..)| id != &selected)
        {
            actions.menu.set(None);
        }
    });
    use_effect(move || {
        let current_selection = selected_clip();
        if !open() || !fonts.peek().is_empty() || *fonts_loading.peek() {
            return;
        }
        if !session.peek().as_ref().is_some_and(|active| {
            active
                .project
                .tracks
                .iter()
                .filter(|track| track.kind == TrackKind::Stickers)
                .flat_map(|track| &track.clips)
                .any(|clip| clip.id == current_selection)
        }) {
            return;
        }
        fonts_loading.set(true);
        spawn(async move {
            match automatic_captions::caption_call::<Vec<String>>(
                "list_editor_fonts",
                serde_json::json!({}),
            )
            .await
            {
                Ok(list) => fonts.set(list),
                Err(message) => {
                    let mut error = error;
                    error.set(message);
                }
            }
            fonts_loading.set(false);
        });
    });
    let selected = session.read().as_ref().and_then(|active| {
        let track = active
            .project
            .tracks
            .iter()
            .filter(|track| matches!(track.kind, TrackKind::Stickers | TrackKind::Audio))
            .find(|track| track.clips.iter().any(|clip| clip.id == selected_clip()))?;
        let clip = track
            .clips
            .iter()
            .find(|clip| clip.id == selected_clip())?
            .clone();
        let design = active.project.element_designs.get(&clip.asset_id).cloned();
        let text = active
            .project
            .assets
            .iter()
            .find(|asset| asset.id == clip.asset_id && asset.generated)
            .and_then(|asset| asset.display_name.as_deref())
            .and_then(|name| name.strip_prefix("Text: "))
            .map(str::to_owned);
        Some((clip, design, text, track.kind == TrackKind::Audio))
    });
    let duplicate = use_callback(move |()| {
        let audio = session.peek().as_ref().is_some_and(|active| {
            active.project.tracks.iter().any(|track| {
                track.kind == TrackKind::Audio
                    && track
                        .clips
                        .iter()
                        .any(|clip| clip.id == *selected_clip.peek())
            })
        });
        let operation = if audio {
            EditOperation::DuplicateAudio {
                clip_id: selected_clip(),
            }
        } else {
            EditOperation::DuplicateElement {
                clip_id: selected_clip(),
            }
        };
        submit_editor_edit(operation, session, busy, error, can_undo, can_redo);
    });
    let delete = use_callback(move |()| {
        submit_editor_edit(
            EditOperation::DeleteClip {
                clip_id: selected_clip(),
            },
            session,
            busy,
            error,
            can_undo,
            can_redo,
        )
    });
    let caption = session.read().as_ref().and_then(|active| {
        active.project.transcripts.iter().find_map(|transcript| {
            transcript
                .segments
                .iter()
                .find(|segment| format!("caption-segment:{}", segment.id) == selected_clip())
                .map(|segment| {
                    (
                        transcript.id.clone(),
                        segment.clone(),
                        f64::from(active.project.timebase.ticks_per_second.max(1)),
                    )
                })
        })
    });
    if let Some((transcript_id, segment, ticks)) = caption {
        let id = format!("caption-segment:{}", segment.id);
        let segment_id = segment.id.clone();
        return rsx! {
            ClipSettings {key:"{id}",selected_id:id,title:"Caption settings",open,busy,
                close_disabled:busy(),caption:true,audio:false,can_trim:false,
                on_delete:move |_|submit_editor_edit(EditOperation::RemoveCaption{segment_id:segment_id.clone()},session,busy,error,can_undo,can_redo),
                on_trim:move |_|{},
                caption_timeline::CaptionControls {
                    transcript_id,segment,ticks,session,busy,error,can_undo,can_redo,
                }
            }
        };
    }
    let Some((clip, design, selected_text, audio)) = selected else {
        return rsx! {};
    };
    let can_trim = audio
        && session.read().as_ref().is_some_and(|active| {
            active
                .project
                .audio_duration_trimmed_to_video(&clip.id)
                .is_ok_and(|duration| duration < clip.duration_ticks)
        });
    let can_export=audio && session.read().as_ref().is_some_and(|active|narration_creator::can_export_voice(&active.project,&clip.id));
    let export_clip_id=clip.id.clone();
    let title = if audio {
        "Audio"
    } else {
        match design.as_ref().map(|design| design.kind.as_str()) {
            Some("text") => "Text",
            Some("blur") => "Blur region",
            Some("rectangle") => "Rectangle",
            Some("circle") => "Circle",
            Some("arrow") => "Arrow",
            Some("star") => "Star",
            Some("callout") => "Callout",
            _ if selected_text.is_some() => "Text",
            _ => "Image",
        }
    };
    rsx! {
        ClipSettings {key:"{clip.id}",selected_id:clip.id.clone(),title:format!("{title} settings"),open,busy,
            close_disabled:text_busy(),audio,caption:false,can_trim,can_export,
            on_export:move |_|narration_creator::export_voice_clip(export_clip_id.clone(),session,error),
            can_duplicate:true,on_duplicate:move |_|duplicate.call(()),on_delete:move |_|delete.call(()),
            on_trim:move |_|submit_editor_edit(EditOperation::TrimAudioToVideoEnd{clip_id:selected_clip()},session,busy,error,can_undo,can_redo),
                div { class: "app-dialog-body editor-tools-body element-settings-body",
                    id:"editor-element-settings-body", role:"region", aria_label:if audio {"Audio settings controls"}else{"Element settings controls"}, tabindex:"0",
                    InfoHeading {label:if audio {"Audio controls"}else{"Element controls"},text:if audio {"Drag the title bar to move this window. Changes apply to playback and export."}else{"Drag the title bar to move this window. Changes appear in the preview."}}
                    if audio {
                        editor_tools_panel::AudioClipControls {key:"{clip.id}",clip,session,busy,error,can_undo,can_redo}
                    } else {
                    editor_tools_panel::ElementControls {
                        key: "{clip.id}", clip, design, selected_text, fonts,
                        session, busy, text_busy, error, can_undo, can_redo,
                    }
                    }
                }
        }
    }
}

/// One inspector lifecycle and menu for elements, audio and captions. It lives
/// beside the preview, outside the timeline's deselection/gesture surface.
/// Keep callbacks present and express availability with booleans. Optional
/// callback replacement can outlive its Dioxus props owner during menu exit.
#[component]
fn ClipSettings(
    selected_id: String,
    title: String,
    mut open: Signal<bool>,
    busy: Signal<bool>,
    close_disabled: bool,
    audio: bool,
    caption: bool,
    can_trim: bool,
    #[props(default)] can_export:bool,
    #[props(default)] on_export:EventHandler<()>,
    #[props(default)] can_duplicate:bool,
    #[props(default)] on_duplicate:EventHandler<()>,
    on_delete: EventHandler<()>,
    on_trim: EventHandler<()>,
    children: Element,
) -> Element {
    let mut actions = consume_context::<ElementActionContext>();
    use_effect(move || {
        if !open() {
            return;
        }
        spawn(async move {
            next_animation_frame().await;
            if let Some(body) = web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| {
                    d.query_selector("#editor-element-settings-dialog .app-dialog-body")
                        .ok()
                        .flatten()
                })
                .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
            {
                let _ = body.focus();
            }
        });
    });
    let focus_id = if caption {
        selected_id.clone()
    } else {
        editor_timeline_support::timeline_clip_element_id(&selected_id)
    };
    let close = move |()| {
        open.set(false);
        let focus_id = focus_id.clone();
        spawn(async move {
            next_animation_frame().await;
            if let Some(button) = web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| d.get_element_by_id(&focus_id))
                .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
            {
                let _ = button.focus();
            }
        });
    };
    let voice_segment=selected_id.clone();
    let (visible_menu,menu_closing)=bubble_presence::use_bubble_presence(actions.menu);
    rsx! {
            if let Some((id,x,y))=visible_menu.filter(|(id,..)|id==&selected_id) {
                ElementContextMenu {key:"{id}",target:id.clone(),x,y,busy,audio,caption,can_trim,can_export,closing:menu_closing,
                    on_export:move |_|{actions.menu.set(None);on_export.call(());},
                    on_close:move |_|actions.menu.set(None),
                    on_edit:{let id=id.clone();move |_|request_element_settings(id.clone())},
                    can_duplicate,on_duplicate:move |_|on_duplicate.call(()),
                    on_delete:move |_|{actions.menu.set(None);on_delete.call(());},
                    on_trim:move |_|{actions.menu.set(None);on_trim.call(());},
                    can_create_voice:caption,on_create_voice:move |_|{actions.menu.set(None);narration_creator::request_voiceover(Some(voice_segment.clone()));},
                }
            }
        if open() {
            AppDialog {
                id:"editor-element-settings-dialog",title,floating:true,close_disabled,on_close:close,
                {children}
            }
        }
    }
}

#[component]
fn ElementContextMenu(
    #[props(default)] target:String,
    x: f64,
    y: f64,
    busy: Signal<bool>,
    on_close: EventHandler<()>,
    on_edit: EventHandler<()>,
    #[props(default)] can_duplicate:bool,
    #[props(default)] on_duplicate:EventHandler<()>,
    on_delete: EventHandler<()>,
    audio: bool,
    caption: bool,
    can_trim: bool,
    #[props(default)] can_export:bool,
    #[props(default)] on_export:EventHandler<()>,
    #[props(default)] closing:bool,
    on_trim: EventHandler<()>,
    #[props(default)] can_create_voice:bool,
    #[props(default)] on_create_voice:EventHandler<()>,
) -> Element {
    let selection_count=timeline_selection::menu_selection_ids(&target).len();
    let multiple=selection_count>1;
    let guide_action=audio && !multiple && timeline_selection::has_sentence_guides(&target);
    use_effect(use_reactive!(|(x,y,selection_count,caption,audio,can_trim,can_export,guide_action,closing)| {
        let _=(selection_count,caption,audio,can_trim,can_export,guide_action);
        if closing{return;}
        spawn(async move {
            next_animation_frame().await;
            super::editor_timeline_support::place_context_menu("editor-element-context-menu",x,y);
            focus_element_menu_item(0);
        });
    }));
    rsx! {
        div { id:"editor-element-context-menu", class:"dropdown-menu element-context-menu", role:"menu", aria_label:if multiple {"Selection actions"}else if caption {"Caption actions"}else if audio {"Audio clip actions"}else{"Element actions"},
            "data-bubble-closing":closing.to_string(),
            inert:closing.then_some(""),
            style:format!("left:{x}px;top:{y}px;visibility:hidden;"),
            onclick:move |event|event.stop_propagation(),
            onpointerdown:move |event|event.stop_propagation(),
            oncontextmenu:move |event|{event.prevent_default();event.stop_propagation();},
            onkeydown:move |event| {
                event.stop_propagation();
                match event.key() {
                    Key::Escape => {event.prevent_default();on_close.call(());},
                    Key::ArrowDown | Key::ArrowUp | Key::Home | Key::End => {
                        event.prevent_default();
                        let (active,count)=element_menu_navigation();
                        if count==0 {return;}
                        let next = match event.key() {Key::Home=>0,Key::End=>count-1,Key::ArrowUp=>(active+count-1)%count,_=>(active+1)%count};
                        focus_element_menu_item(next);
                    },
                    _=>{}
                }
            },
            div {class:"editor-context-heading",span {if multiple {"{selection_count} clips selected"}else{"Clip actions"}}
                button {r#type:"button",class:"editor-context-close",aria_label:"Close clip actions",disabled:closing,
                    onclick:move |_|on_close.call(()),X {size:14}}
            }
            if multiple {
                // Keep this component's callback independent of the child's
                // prop memoization when selection collapse replaces the menu.
                timeline_selection::SelectionActions {target:target.clone(),on_close:move |_|on_close.call(())}
            } else {
            timeline_selection::LinkControls {menu:true}
            if guide_action {story_guide_timeline::GuideToggle {clip_id:target.clone(),on_close:move |_|on_close.call(())}}
            button { class:"dropdown-option", role:"menuitem", "data-menu-index":"0", disabled:busy(), onclick:move |event|{event.stop_propagation();on_edit.call(());}, Pencil {size:15} if caption {"Edit caption"}else if audio {"Edit audio"}else{"Edit element"} }
            if can_duplicate {
                button { class:"dropdown-option", role:"menuitem", "data-menu-index":"1", disabled:busy(), onclick:move |_|on_duplicate.call(()), Copy {size:15} "Duplicate" }
            }
            if caption {
                if can_create_voice {
                    button {class:"dropdown-option",role:"menuitem","data-menu-index":"1",disabled:busy(),onclick:move |_|on_create_voice.call(()),Volume2 {size:15}"Create voiceover"}
                }
            }
            button { class:"dropdown-option", role:"menuitem", "data-menu-index":if can_duplicate || (caption && can_create_voice) {"2"}else{"1"}, disabled:busy(), onclick:move |_|on_delete.call(()), Trash {size:15} "Delete" }
            if audio && can_trim {
                button {class:"dropdown-option",role:"menuitem","data-menu-index":"3",disabled:busy(),onclick:move |_|on_trim.call(()), Scissors {size:15} "Trim to video end"}
            }
            if can_export {
                button {class:"dropdown-option",role:"menuitem","data-menu-index":if can_trim {"4"}else{"3"},
                    disabled:busy()||editor_commands::editor_edits_pending(),
                    title:"Save this clip as WAV with its trims, speed, volume, fades and mute applied",
                    onclick:move |_|on_export.call(()),
                    lucide_dioxus::Download {size:15} "Export audio…"}
            }
            }
        }
    }
}

fn focus_element_menu_item(index: i32) {
    if let Some(button) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| {
            d.query_selector_all("#editor-element-context-menu [role='menuitem']:not(:disabled)")
                .ok()?.item(index.max(0) as u32)
        })
        .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = button.focus();
    }
}

fn element_menu_navigation()->(i32,i32) {
    let Some(document)=web_sys::window().and_then(|window|window.document()) else {return (0,0);};
    let Ok(items)=document.query_selector_all("#editor-element-context-menu [role='menuitem']:not(:disabled)") else {return (0,0);};
    let active=document.active_element();
    let index=(0..items.length()).find(|index|items.item(*index).is_some_and(|node|
        active.as_ref().is_some_and(|element|node.is_same_node(Some(element))))).unwrap_or(0);
    (index as i32,items.length() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dioxus::dioxus_core::{Mutation, VirtualDom};

    #[derive(Default)]
    struct LiveState(std::cell::RefCell<Option<Signal<Option<ElementVisualDraft>>>>);
    fn live_fixture()->Element {
        let fixture=consume_context::<std::rc::Rc<LiveState>>();
        let draft=use_signal(||None::<ElementVisualDraft>);
        use_context_provider(move ||ElementVisualPreview{draft});
        *fixture.0.borrow_mut()=Some(draft);
        let visual=preview_visual("text",VisualAdjustment::default());
        rsx! {p {"{visual.position_x_milli}:{visual.position_y_milli}"}}
    }
    #[test]
    fn shared_live_preview_is_clip_scoped_and_survives_old_server_values() {
        let state=std::rc::Rc::new(LiveState::default());
        let mut dom=VirtualDom::new(live_fixture);dom.provide_root_context(state.clone());dom.rebuild_in_place();
        let signal=state.0.borrow().unwrap();
        let mut next=VisualAdjustment::default();next.position_x_milli=300;next.position_y_milli=-250;
        dom.runtime().in_scope(signal.origin_scope(),|| {
            set_visual_preview("text",next,false);
            assert_eq!(preview_visual("text",VisualAdjustment::default()),next);
            assert_eq!(preview_visual("other",VisualAdjustment::default()),VisualAdjustment::default());
            set_visual_preview("text",next,true);
            assert_eq!(preview_visual("text",VisualAdjustment::default()),next);
            clear_visual_preview("other");assert!(signal.read().is_some());
        });
        dom.process_events();let mut mutations=dioxus::dioxus_core::Mutations::default();dom.render_immediate(&mut mutations);
        assert!(format!("{:?}",mutations.edits).contains("300:-250"));
        dom.runtime().in_scope(signal.origin_scope(),||{clear_visual_preview("text");assert_eq!(preview_visual("text",VisualAdjustment::default()),VisualAdjustment::default());});
    }

    fn caption_menu() -> Element {
        let busy = use_signal(|| false);
        rsx! {ElementContextMenu {x:0.0,y:0.0,busy,caption:true,audio:false,can_trim:false,
        on_close:move |_|{},on_edit:move |_|{},
        on_delete:move |_|{},on_trim:move |_|{},can_create_voice:true,on_create_voice:move |_|{},}}
    }
    fn element_menu() -> Element {
        let busy = use_signal(|| false);
        rsx! {ElementContextMenu {x:0.0,y:0.0,busy,caption:false,audio:false,can_trim:false,
        on_close:move |_|{},on_edit:move |_|{},can_duplicate:true,on_duplicate:move |_|{},
        on_delete:move |_|{},on_trim:move |_|{},}}
    }
    fn audio_menu() -> Element {
        let busy = use_signal(|| false);
        rsx! {ElementContextMenu {x:0.0,y:0.0,busy,caption:false,audio:true,can_trim:true,
        on_close:move |_|{},on_edit:move |_|{},can_duplicate:true,on_duplicate:move |_|{},
        on_delete:move |_|{},on_trim:move |_|{},}}
    }
    fn voice_menu()->Element {
        let busy=use_signal(||false);
        rsx!{ElementContextMenu{x:0.0,y:0.0,busy,caption:false,audio:true,can_trim:true,can_export:true,
            on_close:move |_|{},on_edit:move |_|{},can_duplicate:true,on_duplicate:move |_|{},
            on_delete:move |_|{},on_trim:move |_|{},on_export:move |_|{},}}
    }

    #[test]
    fn shared_clip_menu_exposes_only_supported_actions() {
        // Dismiss + Edit + Delete; captions add voiceover, elements Duplicate,
        // and audio adds both Duplicate and Trim.
        for (fixture, expected) in [
            (caption_menu as fn() -> Element, 4),
            (element_menu, 4),
            (audio_menu, 5),
            (voice_menu,6),
        ] {
            let mut dom = VirtualDom::new(fixture);
            let mutations = dom.rebuild_to_vec();
            let clicks = mutations
                .edits
                .iter()
                .filter(|edit| {
                    matches!(edit,
                Mutation::NewEventListener {name,..} if name=="click")
                })
                .count();
            // The menu surface itself also intercepts clicks.
            assert_eq!(clicks, expected + 1);
        }
    }
}
