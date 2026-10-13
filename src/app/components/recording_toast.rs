use super::*;

#[component]
pub(super) fn RecordingToast(
    info: RecordingDone,
    done: Signal<Option<RecordingDone>>,
    saved_path: Signal<String>,
    workspace: Signal<String>,
    transition: Signal<WorkspaceTransition>,
    initial_editor_session: Signal<Option<EditorSessionInfo>>,
    error: Signal<String>,
) -> Element {
    let mut done = done;
    let mut opening_editor = use_signal(|| false);
    let dismiss_path = info.output_path.clone();
    let has_processing_warning = info.audio_processing_warning.is_some();

    use_future(move || {
        let dismiss_path = dismiss_path.clone();
        async move {
            sleep_ms(6_000).await;
            if !opening_editor()
                && !has_processing_warning
                && transition() == WorkspaceTransition::Idle
                && done
                    .read()
                    .as_ref()
                    .is_some_and(|current| current.output_path == dismiss_path)
            {
                done.set(None);
            }
        }
    });

    let open_file = move |_| {
        to_owned![saved_path, error];
        async move {
            let args = serde_wasm_bindgen::to_value(&PathArgs {
                path: saved_path.read().clone(),
            })
            .unwrap();
            let raw = invoke("open_recording", args).await;
            match serde_wasm_bindgen::from_value::<Ack>(raw) {
                Ok(ack) if ack.ok => {}
                Ok(ack) => error.set(
                    ack.error
                        .unwrap_or_else(|| String::from("could not open file")),
                ),
                Err(_) => error.set(String::from("unexpected response from engine")),
            }
        }
    };
    let reveal_file = move |_| {
        to_owned![saved_path, error];
        async move {
            let args = serde_wasm_bindgen::to_value(&PathArgs {
                path: saved_path.read().clone(),
            })
            .unwrap();
            let raw = invoke("reveal_recording", args).await;
            match serde_wasm_bindgen::from_value::<Ack>(raw) {
                Ok(ack) if ack.ok => {}
                Ok(ack) => error.set(
                    ack.error
                        .unwrap_or_else(|| String::from("could not open folder")),
                ),
                Err(_) => error.set(String::from("unexpected response from engine")),
            }
        }
    };
    let edit_path = info.output_path.clone();
    let edit_recording = move |_| {
        to_owned![done, error, workspace, initial_editor_session];
        let output_path = edit_path.clone();
        async move {
            if opening_editor() || transition() != WorkspaceTransition::Idle {
                return;
            }
            opening_editor.set(true);
            let ready_session = match serde_wasm_bindgen::from_value::<Option<EditorSessionInfo>>(
                invoke("get_editor_session", JsValue::UNDEFINED).await,
            ) {
                Ok(Some(active)) if active.output_path == output_path => Ok(active),
                _ => load_editor_recording(output_path).await,
            };
            let ready_session = match ready_session {
                Ok(active) => active,
                Err(message) => {
                    error.set(message);
                    opening_editor.set(false);
                    return;
                }
            };
            initial_editor_session.set(Some(ready_session));
            // Loading belongs to the toast; navigation belongs to App. The
            // toast can disappear without cancelling the transition cleanup.
            opening_editor.set(false);
            workspace_switcher::transition_main_workspace_after(
                true,
                "editor-direct",
                workspace,
                error,
                transition,
                move || done.set(None),
            );
        }
    };

    rsx! {
        div {
            class: "toast",
            role: "status",
            button {
                class: "toast-close",
                title: "Dismiss",
                aria_label: "Dismiss recording saved notification",
                onclick: move |_| done.set(None),
                X { class: "toast-close-icon", size: 15, stroke_width: 3 }
            }
            b { if info.separate_media { "Recording project saved" } else { "Recording saved" } }
            div {
                class: "toast-file",
                title: "{info.output_path}",
                span {
                    class: "toast-file-name",
                    {info.output_path.rsplit(['/', '\\']).next().unwrap_or(&info.output_path)}
                }
            }
            div { class: "toast-meta",
                "{info.duration_s:.1}s · {info.fps} FPS · {info.format.to_uppercase()}"
                {if info.separate_media { format!(" · {} tracks", info.track_count) } else { String::new() }}
                {if info.audio && !info.separate_media { " · Audio" } else { "" }}
            }
            if let Some(warning) = &info.audio_processing_warning {
                p { class: "mic-test-error", role: "alert", "{warning}" }
            }
            div { class: "toast-actions",
                button { class: "toast-btn toast-btn-primary", disabled: opening_editor() || transition() != WorkspaceTransition::Idle, onclick: edit_recording,
                    if opening_editor() || transition() != WorkspaceTransition::Idle { "Opening editor…" } else { "Edit" }
                }
                button { class: "toast-btn", onclick: open_file, "Open" }
                button { class: "toast-btn", onclick: reveal_file, "Location" }
            }
        }
    }
}
