use super::*;
use lucide_dioxus::{Copy, Pencil, Trash};

#[derive(Clone, Copy)]
pub(super) struct ElementActionContext {
    pub menu: Signal<Option<(String, f64, f64)>>,
    pub settings_open: Signal<bool>,
    pub text_busy: Signal<bool>,
}

pub(super) fn request_element_menu(clip_id: String, x: f64, y: f64) {
    if let Some(mut actions) = try_consume_context::<ElementActionContext>() {
        if (actions.text_busy)() {return;}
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
    let mut fonts = use_signal(Vec::<String>::new);
    let mut fonts_loading = use_signal(|| false);
    use_effect(move || {
        let selected = selected_clip();
        let exists = session.read().as_ref().is_some_and(|active| active.project.tracks.iter()
            .filter(|track| matches!(track.kind,TrackKind::Stickers|TrackKind::Audio)).flat_map(|track| &track.clips)
            .any(|clip| clip.id == selected));
        if !exists { open.set(false); }
        if !exists || open() || actions.menu.peek().as_ref().is_some_and(|(id,..)| id != &selected) { actions.menu.set(None); }
    });
    use_effect(move || {
        let current_selection=selected_clip();
        if !open() || !fonts.peek().is_empty() || *fonts_loading.peek() { return; }
        if !session.peek().as_ref().is_some_and(|active|active.project.tracks.iter().filter(|track|track.kind==TrackKind::Stickers).flat_map(|track|&track.clips).any(|clip|clip.id==current_selection)) {return;}
        fonts_loading.set(true);
        spawn(async move {
            match automatic_captions::caption_call::<Vec<String>>("list_editor_fonts", serde_json::json!({})).await {
                Ok(list) => fonts.set(list),
                Err(message) => { let mut error = error; error.set(message); }
            }
            fonts_loading.set(false);
        });
    });
    let selected = session.read().as_ref().and_then(|active| {
        let track=active.project.tracks.iter().filter(|track|matches!(track.kind,TrackKind::Stickers|TrackKind::Audio))
            .find(|track|track.clips.iter().any(|clip|clip.id==selected_clip()))?;
        let clip=track.clips.iter().find(|clip|clip.id==selected_clip())?.clone();
        let design = active.project.element_designs.get(&clip.asset_id).cloned();
        let text = active.project.assets.iter().find(|asset| asset.id == clip.asset_id && asset.generated)
            .and_then(|asset| asset.display_name.as_deref()).and_then(|name| name.strip_prefix("Text: ")).map(str::to_owned);
        Some((clip, design, text, track.kind==TrackKind::Audio))
    });
    let duplicate = use_callback(move |()| {
        let audio=session.peek().as_ref().is_some_and(|active|active.project.tracks.iter().any(|track|track.kind==TrackKind::Audio && track.clips.iter().any(|clip|clip.id==*selected_clip.peek())));
        let operation=if audio {EditOperation::DuplicateAudio{clip_id:selected_clip()}}else{EditOperation::DuplicateElement{clip_id:selected_clip()}};
        submit_editor_edit(operation,session,busy,error,can_undo,can_redo);
    });
    let delete = use_callback(move |()| submit_editor_edit(EditOperation::DeleteClip { clip_id: selected_clip() }, session, busy, error, can_undo, can_redo));
    let Some((clip, design, selected_text, audio)) = selected else { return rsx! {}; };
    let can_trim=audio && session.read().as_ref().is_some_and(|active|active.project.audio_duration_trimmed_to_video(&clip.id).is_ok_and(|duration|duration<clip.duration_ticks));
    let title = if audio {"Audio"}else{match design.as_ref().map(|design| design.kind.as_str()) {
        Some("text") => "Text", Some("rectangle") => "Rectangle", Some("circle") => "Circle",
        Some("arrow") => "Arrow", Some("star") => "Star", Some("callout") => "Callout",
        _ if selected_text.is_some() => "Text", _ => "Image",
    }};
    let close = move |()| {
        open.set(false);
        spawn(async move {
            next_animation_frame().await;
            if let Some(button) = web_sys::window().and_then(|w|w.document())
                .and_then(|d|d.get_element_by_id(&editor_timeline_support::timeline_clip_element_id(&selected_clip())))
                .and_then(|e|e.dyn_into::<web_sys::HtmlElement>().ok()) { let _ = button.focus(); }
        });
    };
    rsx! {
        if !open() {
            if let Some((id,x,y)) = (actions.menu)().filter(|(id,..)| id == &clip.id) {
                ElementContextMenu { key:"{id}", x,y,busy,audio,can_trim,
                    on_trim:move |_|{actions.menu.set(None);submit_editor_edit(EditOperation::TrimAudioToVideoEnd{clip_id:selected_clip()},session,busy,error,can_undo,can_redo);},
                    on_close:move |_|actions.menu.set(None),
                    on_edit:move |_|{actions.menu.set(None);open.set(true);},
                    on_duplicate:move |_|{actions.menu.set(None);duplicate.call(());},
                    on_delete:move |_|{actions.menu.set(None);delete.call(());},
                }
            }
        } else {
            AppDialog {
                id: "editor-element-settings-dialog", title: format!("{title} settings"),
                floating: true, close_disabled: text_busy(), on_close: close,
                div { class: "app-dialog-body editor-tools-body element-settings-body",
                    id:"editor-element-settings-body", role:"region", aria_label:if audio {"Audio settings controls"}else{"Element settings controls"}, tabindex:"0",
                    onmounted: move |_| {
                        spawn(async move {
                            next_animation_frame().await;
                            if let Some(dialog) = web_sys::window().and_then(|w|w.document())
                                .and_then(|d|d.get_element_by_id("editor-element-settings-body"))
                                .and_then(|e|e.dyn_into::<web_sys::HtmlElement>().ok()) { let _=dialog.focus(); }
                        });
                    },
                    p { class: "editor-panel-hint", if audio {"Drag the title bar to move this window. Changes apply to playback and export."}else{"Drag the title bar to move this window. Changes appear in the preview."} }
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
}

#[component]
fn ElementContextMenu(
    x: f64, y: f64, busy: Signal<bool>, on_close: EventHandler<()>,
    on_edit: EventHandler<()>, on_duplicate: EventHandler<()>, on_delete: EventHandler<()>,
    audio:bool, can_trim:bool, on_trim:EventHandler<()>,
) -> Element {
    rsx! {
        button { class:"element-context-dismiss", aria_label:"Dismiss clip menu", tabindex:"-1",
            onclick:move |_|on_close.call(()),
            oncontextmenu:move |event|{event.prevent_default();on_close.call(());},
        }
        div { id:"editor-element-context-menu", class:"dropdown-menu element-context-menu", role:"menu", aria_label:if audio {"Audio clip actions"}else{"Element actions"},
            style:format!("left:clamp(8px,{x}px,calc(100vw - 198px));top:clamp(8px,{y}px,calc(100dvh - {}px));",if audio {180}else{140}),
            onmounted:move |_| {
                spawn(async move { next_animation_frame().await; focus_element_menu_item(0); });
            },
            onclick:move |event|event.stop_propagation(),
            oncontextmenu:move |event|{event.prevent_default();event.stop_propagation();},
            onkeydown:move |event| {
                event.stop_propagation();
                match event.key() {
                    Key::Escape => {event.prevent_default();on_close.call(());},
                    Key::Tab => on_close.call(()),
                    Key::ArrowDown | Key::ArrowUp | Key::Home | Key::End => {
                        event.prevent_default();
                        let active = web_sys::window().and_then(|w|w.document()).and_then(|d|d.active_element())
                            .and_then(|e|e.get_attribute("data-menu-index")).and_then(|v|v.parse::<i32>().ok()).unwrap_or(0);
                        let count=if audio && can_trim {4}else{3};
                        let next = match event.key() {Key::Home=>0,Key::End=>count-1,Key::ArrowUp=>(active+count-1)%count,_=>(active+1)%count};
                        focus_element_menu_item(next);
                    },
                    _=>{}
                }
            },
            button { class:"dropdown-option", role:"menuitem", "data-menu-index":"0", disabled:busy(), onclick:move |_|on_edit.call(()), Pencil {size:15} if audio {"Edit audio"}else{"Edit element"} }
            button { class:"dropdown-option", role:"menuitem", "data-menu-index":"1", disabled:busy(), onclick:move |_|on_duplicate.call(()), Copy {size:15} "Duplicate" }
            button { class:"dropdown-option", role:"menuitem", "data-menu-index":"2", disabled:busy(), onclick:move |_|on_delete.call(()), Trash {size:15} "Delete" }
            if audio && can_trim {
                button {class:"dropdown-option",role:"menuitem","data-menu-index":"3",disabled:busy(),onclick:move |_|on_trim.call(()), Scissors {size:15} "Trim to video end"}
            }
        }
    }
}

fn focus_element_menu_item(index: i32) {
    if let Some(button) = web_sys::window().and_then(|w|w.document())
        .and_then(|d|d.query_selector(&format!("#editor-element-context-menu [data-menu-index='{index}']")).ok().flatten())
        .and_then(|e|e.dyn_into::<web_sys::HtmlElement>().ok()) { let _=button.focus(); }
}

