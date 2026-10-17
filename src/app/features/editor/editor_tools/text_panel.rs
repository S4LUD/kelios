use super::*;

#[component]
pub(super) fn EditorTextPanel(
    session: Signal<Option<EditorSessionInfo>>,
    busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
    playhead_seconds: Signal<f64>,
    mut selected_clip: Signal<String>,
) -> Element {
    let fonts = use_signal(Vec::<String>::new);
    let mut font_family = use_signal(|| String::from("Arial"));
    use_future(move || async move {
        let mut fonts = fonts;
        let mut error = error;
        match automatic_captions::caption_call::<Vec<String>>(
            "list_editor_fonts",
            serde_json::json!({}),
        )
        .await
        {
            Ok(list) => {
                if !list.contains(&font_family()) {
                    if let Some(first) = list.first() {
                        font_family.set(first.clone());
                    }
                }
                fonts.set(list);
            }
            Err(message) => error.set(message),
        }
    });
    let mut new_text = use_signal(String::new);
    let create_busy = use_signal(|| false);
    let mut before_create = use_signal(|| None::<std::collections::HashSet<String>>);
    use_effect(move || {
        let creating = create_busy();
        let current = session.read();
        let before = before_create.read().clone();
        if creating {
            return;
        }
        if let Some(before) = before {
            if let Some(clip) = current.as_ref().and_then(|s| {
                s.project
                    .tracks
                    .iter()
                    .filter(|t| t.kind == TrackKind::Stickers)
                    .flat_map(|t| &t.clips)
                    .find(|c| {
                        !before.contains(&c.id)
                            && s.project
                                .element_designs
                                .get(&c.asset_id)
                                .is_some_and(|d| d.kind == "text")
                    })
            }) {
                selected_clip.set(clip.id.clone());
            }
            before_create.set(None);
        }
    });
    let text_busy = use_context::<element_editor::ElementActionContext>().text_busy;
    let playhead_ticks = move || {
        (playhead_seconds().max(0.0)
            * f64::from(
                session
                    .read()
                    .as_ref()
                    .map_or(kelios_project::TIMELINE_TICKS_PER_SECOND, |s| {
                        s.project.timebase.ticks_per_second
                    }),
            ))
        .round() as u64
    };
    let selected = session.read().as_ref().and_then(|active| {
        let clip = active
            .project
            .tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Stickers)
            .flat_map(|t| &t.clips)
            .find(|c| c.id == selected_clip())?
            .clone();
        let design = active.project.element_designs.get(&clip.asset_id).cloned();
        let legacy = active
            .project
            .assets
            .iter()
            .find(|a| a.id == clip.asset_id && a.generated)
            .and_then(|a| a.display_name.as_deref())
            .and_then(|n| n.strip_prefix("Text: "))
            .map(str::to_owned);
        if design.as_ref().is_some_and(|d| d.kind == "text")
            || (design.is_none() && legacy.is_some())
        {
            Some((clip, design, legacy))
        } else {
            None
        }
    });
    rsx! { div {class:"editor-text-panel",
        if let Some((clip,design,selected_text))=selected {
            ElementControls {key:"text-panel-{clip.id}",sidebar:true,clip,design,selected_text,fonts,session,busy,text_busy,error,can_undo,can_redo}
        } else {
            p {class:"editor-panel-hint","Select a text clip to style it, or add new text below."}
            div { class: "editor-text-create-heading",
                strong { "Add text" }
                p { class: "editor-panel-hint", "Add a title or label, then drag it in the preview." }
            }
            div { class: "editor-text-element-create",
                input {
                    r#type: "text",
                    maxlength: "80",
                    aria_label: "Text overlay",
                    placeholder: "e.g. Welcome to my video",
                    value: "{new_text}",
                    oninput: move |event| new_text.set(event.value()),
                }
                label { "Font",
                    SettingsSelect { aria_label:"Text font", selected:font_family, disabled:fonts.read().is_empty() || create_busy(),
                        options:fonts.read().iter().map(|font|(font.clone(),font.clone())).collect::<Vec<_>>()
                    }
                }
                button {
                    class: "app-primary-action",
                    disabled: create_busy() || fonts.read().is_empty() || new_text().trim().is_empty(),
                    onclick: move |_| {before_create.set(Some(session.read().as_ref().map(|s|s.project.tracks.iter().flat_map(|t|t.clips.iter().map(|c|c.id.clone())).collect()).unwrap_or_default()));submit_editor_element_create(
                        String::from("text"), playhead_ticks(), Some(new_text()), None, Some(font_family()), None, None,
                        session, create_busy, error, can_undo, can_redo,
                    );},
                    Plus { size: 16, stroke_width: 2 }
                    "Add text"
                }
            }

        }
    }}
}
