use super::*;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NotesStateArgs {
    after_revision: Option<u64>,
}

#[derive(Clone, Copy)]
enum NotesAction {
    Update,
    Show,
    Hide,
    Close,
}

#[component]
pub(super) fn InvisibleNotesUtility(workspace: Signal<String>) -> Element {
    let mut workspace = workspace;
    let mut visible = use_signal(|| false);
    use_future(move || async move {
        let mut after_revision = None;
        loop {
            let args = serde_wasm_bindgen::to_value(&NotesStateArgs { after_revision }).unwrap();
            if let Ok(Some(snapshot)) = serde_wasm_bindgen::from_value::<Option<NotesSnapshot>>(
                invoke("get_notes_state", args).await,
            ) {
                after_revision = Some(snapshot.revision);
                visible.set(snapshot.visible);
            }
            sleep_ms(250).await;
        }
    });
    rsx! {
        button {
            class: if visible() { "notes-utility-trigger active" } else { "notes-utility-trigger" },
            title: "Invisible notes",
            aria_label: "Open invisible notes",
            onclick: move |_| workspace.set(String::from("notes")),
            StickyNote { size: 22, stroke_width: 2 }
        }
    }
}

#[component]
pub(super) fn InvisibleNotesScreen(workspace: Signal<String>) -> Element {
    let mut document = use_signal(NotesDocument::default);
    let mut saved = use_signal(NotesDocument::default);
    let mut visible = use_signal(|| false);
    let mut loaded = use_signal(|| false);
    let busy = use_signal(|| false);
    let mut leaving = use_signal(|| false);
    let mut error = use_signal(String::new);

    use_effect(move || {
        if !busy() && !error().is_empty() {
            leaving.set(false);
        }
    });

    // One debounced save at a time; polling never replaces an in-progress draft.
    use_future(move || async move {
        let mut after_revision = None;
        let mut candidate = NotesDocument::default();
        let mut changed_at = js_sys::Date::now();
        loop {
            let args = serde_wasm_bindgen::to_value(&NotesStateArgs { after_revision }).unwrap();
            match serde_wasm_bindgen::from_value::<Option<NotesSnapshot>>(
                invoke("get_notes_state", args).await,
            ) {
                Ok(Some(snapshot)) => {
                    after_revision = Some(snapshot.revision);
                    visible.set(snapshot.visible);
                    if !loaded() {
                        document.set(snapshot.document.clone());
                        saved.set(snapshot.document);
                        candidate = document();
                        loaded.set(true);
                    }
                }
                Ok(None) => {}
                Err(_) => error.set(String::from("Could not load your notes.")),
            }
            if loaded() {
                let draft = document();
                if candidate != draft {
                    candidate = draft;
                    changed_at = js_sys::Date::now();
                } else if document() != saved()
                    && !busy()
                    && error().is_empty()
                    && js_sys::Date::now() - changed_at >= 450.0
                {
                    submit_notes_action(
                        NotesAction::Update,
                        document,
                        saved,
                        visible,
                        workspace,
                        busy,
                        error,
                    );
                    changed_at = js_sys::Date::now();
                }
            }
            sleep_ms(150).await;
        }
    });

    let current = document();
    let word_count = current.text.split_whitespace().count();
    rsx! {
        main { class: "settings-page teleprompter-settings-page notes-settings-page",
            header { class: "settings-screen-header teleprompter-settings-header",
                div { class: "settings-back-area",
                    button {
                        class: "app-back-button", aria_label: "Back to recorder", title: "Back to recorder",
                        disabled: busy(),
                        onclick: move |_| {
                            leaving.set(true);
                            submit_notes_action(NotesAction::Close, document, saved, visible, workspace, busy, error);
                        },
                        ArrowLeft { size: 18, stroke_width: 2 }
                    }
                    div { h1 { "Invisible notes" } p { "Keep your talking points beside you while recording." } }
                }
                div { class: "settings-save-area teleprompter-header-actions",
                    button {
                        class: "app-primary-action",
                        disabled: !loaded() || busy() || (!visible() && current.text.trim().is_empty()),
                        onclick: move |_| submit_notes_action(if visible() { NotesAction::Hide } else { NotesAction::Show }, document, saved, visible, workspace, busy, error),
                        if visible() { "Hide" } else { "Show notes" }
                    }
                }
            }
            div { class: "settings-page-content teleprompter-settings-content",
                section { class: "settings-panel teleprompter-script-card",
                    label { r#for: "invisible-notes-text", "Notes" }
                    textarea {
                        id: "invisible-notes-text",
                        maxlength: "20000",
                        placeholder: "Write your reminders or talking points…",
                        value: "{current.text}",
                        disabled: !loaded() || leaving(),
                        oninput: move |event| { error.set(String::new()); document.write().text = event.value(); },
                    }
                    div { class: "teleprompter-script-meta",
                        span { "{word_count} words" }
                        span { "Capture excluded" }
                    }
                }
                section { class: "settings-panel teleprompter-options-card",
                    label { class: "format-row teleprompter-option-row teleprompter-range-row",
                        div { class: "setting-copy",
                            strong { class: "format-label", "Text size" }
                            small { class: "setting-note", "{current.font_size}px" }
                        }
                        SettingsSlider {
                            class: "teleprompter-slider", aria_label: "Notes text size",
                            value: f64::from(current.font_size), min: 14.0, max: 40.0, step: 1.0, disabled: !loaded() || leaving(),
                            oninput: move |value: f64| { error.set(String::new()); document.write().font_size = value.round() as u32; },
                            oncommit: move |_value: f64| {},
                        }
                    }
                    label { class: "format-row teleprompter-option-row teleprompter-range-row",
                        div { class: "setting-copy",
                            strong { class: "format-label", "Background" }
                            small { class: "setting-note", "{current.opacity}%" }
                        }
                        SettingsSlider {
                            class: "teleprompter-slider", aria_label: "Notes background opacity",
                            value: f64::from(current.opacity), min: 35.0, max: 100.0, step: 1.0, disabled: !loaded() || leaving(),
                            oninput: move |value: f64| { error.set(String::new()); document.write().opacity = value.round() as u32; },
                            oncommit: move |_value: f64| {},
                        }
                    }
                }
                if !error().is_empty() { p { class: "teleprompter-error", role: "alert", "{error}" } }
            }
        }
    }
}

fn submit_notes_action(
    action: NotesAction,
    document: Signal<NotesDocument>,
    mut saved: Signal<NotesDocument>,
    mut visible: Signal<bool>,
    mut workspace: Signal<String>,
    mut busy: Signal<bool>,
    mut error: Signal<String>,
) {
    if busy() {
        return;
    }
    busy.set(true);
    error.set(String::new());
    let draft = document();
    spawn(async move {
        let result = async {
            if draft != saved() {
                let args = serde_wasm_bindgen::to_value(&NotesSaveArgs {
                    document: draft.clone(),
                })
                .unwrap();
                let response = serde_wasm_bindgen::from_value::<NotesSaveResp>(
                    invoke("save_notes", args).await,
                )
                .map_err(|_| String::from("Could not save your notes."))?;
                if !response.ok {
                    return Err(response
                        .error
                        .unwrap_or_else(|| String::from("Could not save your notes.")));
                }
                let snapshot = response
                    .data
                    .ok_or_else(|| String::from("Notes save response was incomplete."))?;
                saved.set(snapshot.document);
                visible.set(snapshot.visible);
            }
            if matches!(action, NotesAction::Show) {
                ack_command("show_notes", JsValue::UNDEFINED).await?;
                visible.set(true);
            } else if matches!(action, NotesAction::Hide)
                || (draft.text.trim().is_empty() && visible())
            {
                ack_command("hide_notes", JsValue::UNDEFINED).await?;
                visible.set(false);
            }
            if matches!(action, NotesAction::Close) {
                workspace.set(String::from("recorder"));
            }
            Ok::<_, String>(())
        }
        .await;
        if let Err(message) = result {
            error.set(message);
        }
        busy.set(false);
    });
}

#[component]
pub(super) fn InvisibleNotesOverlay() -> Element {
    let mut state = use_signal(NotesSnapshot::default);
    let mut error = use_signal(String::new);
    use_future(move || async move {
        let mut after_revision = None;
        loop {
            let args = serde_wasm_bindgen::to_value(&NotesStateArgs { after_revision }).unwrap();
            if let Ok(Some(snapshot)) = serde_wasm_bindgen::from_value::<Option<NotesSnapshot>>(
                invoke("get_notes_state", args).await,
            ) {
                after_revision = Some(snapshot.revision);
                state.set(snapshot);
            }
            sleep_ms(120).await;
        }
    });
    let current = state();
    let opacity = f64::from(current.document.opacity) / 100.0;
    rsx! {
        Stylesheets {}
        main { class: "recording-utility-overlay invisible-notes-overlay", style: "--utility-opacity: {opacity}; --notes-font-size: {current.document.font_size}px;",
            onpointerenter: move |_| async move { set_cursor_suppressed(true).await; },
            onpointerleave: move |_| async move { set_cursor_suppressed(false).await; },
            header {
                div { class: "recording-utility-drag-handle notes-drag-handle", "data-tauri-drag-region": "deep", title: "Drag to move notes",
                    StickyNote { size: 15, stroke_width: 2 }
                    span { "Notes" }
                }
                button { class: "notes-overlay-close", "data-tauri-drag-region": "false", title: "Hide notes", aria_label: "Hide notes",
                    onclick: move |_| { spawn(async move {
                        if let Err(message) = ack_command("hide_notes", JsValue::UNDEFINED).await { error.set(message); }
                    }); },
                    X { size: 16, stroke_width: 2 }
                }
            }
            article { "{current.document.text}" }
            if !error().is_empty() { p { class: "notes-overlay-error", role: "alert", "{error}" } }
            span { class: "notes-resize-hint", aria_hidden: "true" }
        }
    }
}
