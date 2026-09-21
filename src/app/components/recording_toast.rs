use super::*;

#[component]
pub(super) fn RecordingToast(
    info: RecordingDone,
    done: Signal<Option<RecordingDone>>,
    saved_path: Signal<String>,
    workspace: Signal<String>,
    error: Signal<String>,
) -> Element {
    let mut done = done;
    let dismiss_path = info.output_path.clone();

    use_future(move || {
        let dismiss_path = dismiss_path.clone();
        async move {
            sleep_ms(6_000).await;
            if done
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
    let edit_recording = move |_| {
        to_owned![done, error, workspace];
        async move {
            match serde_wasm_bindgen::from_value::<Ack>(
                invoke(
                    "set_main_workspace",
                    serde_wasm_bindgen::to_value(&WorkspaceArgs {
                        editor: true,
                        reduced_motion: prefers_reduced_motion(),
                    })
                    .unwrap(),
                )
                .await,
            ) {
                Ok(response) if response.ok => {
                    done.set(None);
                    error.set(String::new());
                    workspace.set(String::from("editor-direct"));
                }
                Ok(response) => error.set(
                    response
                        .error
                        .unwrap_or_else(|| String::from("could not open editor")),
                ),
                Err(_) => error.set(String::from("unexpected editor response")),
            }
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
            div { class: "toast-actions",
                button { class: "toast-btn toast-btn-primary", onclick: edit_recording, "Edit" }
                button { class: "toast-btn", onclick: open_file, "Open" }
                button { class: "toast-btn", onclick: reveal_file, "Location" }
            }
        }
    }
}
