use super::*;

#[derive(Deserialize, Default)]
pub(super) struct ProjectPickerPoll {
    pub(super) completed: bool,
    pub(super) selected_path: Option<String>,
}

pub(super) fn open_project_picker(
    mut pending: Signal<bool>,
    mut error: Signal<String>,
    mut workspace: Signal<String>,
) {
    if pending() {
        return;
    }
    pending.set(true);
    spawn(async move {
        match serde_wasm_bindgen::from_value::<Ack>(
            invoke("open_project_picker_window", JsValue::UNDEFINED).await,
        ) {
            Ok(response) if response.ok => {}
            Ok(response) => {
                error.set(
                    response
                        .error
                        .unwrap_or_else(|| String::from("Could not open project library.")),
                );
                pending.set(false);
                return;
            }
            Err(_) => {
                error.set(String::from("Could not open project library."));
                pending.set(false);
                return;
            }
        }
        loop {
            sleep_ms(100).await;
            let raw = invoke("take_project_picker_result", JsValue::UNDEFINED).await;
            let Ok(result) = serde_wasm_bindgen::from_value::<ProjectPickerPoll>(raw) else {
                continue;
            };
            if !result.completed {
                continue;
            }
            if result.selected_path.is_some() {
                let args = serde_wasm_bindgen::to_value(&WorkspaceArgs { editor: true }).unwrap();
                let raw = invoke("set_main_workspace", args).await;
                match serde_wasm_bindgen::from_value::<Ack>(raw) {
                    Ok(response) if response.ok => {
                        error.set(String::new());
                        workspace.set(String::from("editor-direct"));
                    }
                    Ok(response) => error.set(
                        response
                            .error
                            .unwrap_or_else(|| String::from("Could not open the editor.")),
                    ),
                    Err(_) => error.set(String::from("Unexpected editor response.")),
                }
            }
            pending.set(false);
            break;
        }
    });
}

#[component]
pub(super) fn ProjectPicker() -> Element {
    let recordings = use_signal(Vec::<EditorRecordingEntry>::new);
    let loading = use_signal(|| true);
    let busy = use_signal(|| false);
    let error = use_signal(String::new);
    let mut pending_delete = use_signal(|| None::<PendingRecordingDeletion>);

    use_future(move || async move {
        refresh_projects(recordings, loading, error).await;
        next_animation_frame().await;
        let request_id = serde_wasm_bindgen::from_value::<u64>(
            invoke("get_project_picker_request_id", JsValue::UNDEFINED).await,
        )
        .unwrap_or_default();
        let args = serde_wasm_bindgen::to_value(&ProjectPickerShowArgs { request_id }).unwrap();
        let _ = invoke("show_project_picker_window", args).await;
    });

    rsx! {
        Stylesheets {}
        main {
            class: "project-picker-window",
            tabindex: "0",
            autofocus: true,
            onkeydown: move |event| {
                if event.key() == Key::Escape {
                    if pending_delete.read().is_some() {
                        pending_delete.set(None);
                    } else {
                        finish_project_picker(None, error, busy);
                    }
                }
            },
            header { class: "project-picker-header", "data-tauri-drag-region": true,
                div { class: "project-picker-title", "data-tauri-drag-region": true,
                    KeliosLogo {}
                    div {
                        h1 { "Projects" }
                    }
                }
                button {
                    aria_label: "Close project library",
                    title: "Close",
                    disabled: busy(),
                    onclick: move |_| finish_project_picker(None, error, busy),
                    X { size: 18, stroke_width: 2 }
                }
            }
            section { class: "project-picker-content",
                if loading() {
                    div { class: "project-picker-empty", "Loading projects…" }
                } else if recordings.read().is_empty() {
                    div { class: "project-picker-empty",
                        Clapperboard { size: 30, stroke_width: 2 }
                        h2 { "No recordings yet" }
                        p { "Record something in Kelios and it will appear here automatically." }
                    }
                } else {
                    div { class: "project-picker-grid",
                        for recording in recordings.read().iter() {
                            article { class: "project-picker-card", key: "{recording.path}",
                                button {
                                    class: "project-picker-open",
                                    disabled: busy(),
                                    aria_label: format!("Open {}", recording.name),
                                    onclick: {
                                        let path = recording.path.clone();
                                        move |_| open_project(path.clone(), error, busy)
                                    },
                                    span { class: "project-picker-thumbnail",
                                        if let Some(path) = recording.thumbnail_path.as_ref() {
                                            img { src: convert_file_src(path), alt: "", loading: "lazy" }
                                        } else {
                                            Clapperboard { size: 28, stroke_width: 2 }
                                        }
                                    }
                                    span { class: "project-picker-copy",
                                        b { "{recording.name}" }
                                        small {
                                            {format!(
                                                "{} · {} track{}{}",
                                                fmt_file_size(recording.size_bytes),
                                                recording.track_count,
                                                if recording.track_count == 1 { "" } else { "s" },
                                                recording.duration_s
                                                    .map(|duration| format!(" · {}", fmt_media_duration(duration)))
                                                    .unwrap_or_default()
                                            )}
                                        }
                                    }
                                }
                                button {
                                    class: "project-picker-delete",
                                    title: format!("Delete {}", recording.name),
                                    aria_label: format!("Delete {}", recording.name),
                                    disabled: busy(),
                                    onclick: {
                                        let pending = PendingRecordingDeletion {
                                            path: recording.path.clone(),
                                            name: recording.name.clone(),
                                        };
                                        move |_| pending_delete.set(Some(pending.clone()))
                                    },
                                    Trash { size: 17, stroke_width: 2 }
                                }
                            }
                        }
                    }
                }
            }
            if !error.read().is_empty() {
                p { class: "project-picker-error", role: "alert", "{error}" }
            }
            if let Some(pending) = pending_delete.read().as_ref() {
                div { class: "project-picker-modal-layer",
                    button {
                        class: "project-picker-modal-backdrop",
                        aria_label: "Cancel deletion",
                        disabled: busy(),
                        onclick: move |_| pending_delete.set(None)
                    }
                    section { class: "project-picker-modal", role: "alertdialog", aria_modal: "true",
                        h2 { "Delete project?" }
                        p { "This permanently deletes “{pending.name}” and its project media." }
                        div { class: "project-picker-modal-actions",
                            button { class: "secondary", disabled: busy(), onclick: move |_| pending_delete.set(None), "Cancel" }
                            button {
                                class: "danger",
                                disabled: busy(),
                                onclick: {
                                    let path = pending.path.clone();
                                    move |_| delete_project(path.clone(), recordings, pending_delete, loading, error, busy)
                                },
                                "Delete"
                            }
                        }
                    }
                }
            }
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProjectPickerShowArgs {
    request_id: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProjectPickerCompleteArgs {
    selected_path: Option<String>,
}

async fn refresh_projects(
    mut recordings: Signal<Vec<EditorRecordingEntry>>,
    mut loading: Signal<bool>,
    mut error: Signal<String>,
) {
    loading.set(true);
    match serde_wasm_bindgen::from_value::<EditorRecordingListResp>(
        invoke("list_editor_recordings", JsValue::UNDEFINED).await,
    ) {
        Ok(EditorRecordingListResp {
            ok: true,
            data: Some(entries),
            ..
        }) => {
            recordings.set(entries);
            error.set(String::new());
        }
        Ok(response) => error.set(
            response
                .error
                .unwrap_or_else(|| String::from("Could not load projects.")),
        ),
        Err(_) => error.set(String::from("Unexpected project library response.")),
    }
    loading.set(false);
}

fn open_project(path: String, mut error: Signal<String>, mut busy: Signal<bool>) {
    if busy() {
        return;
    }
    busy.set(true);
    error.set(String::new());
    spawn(async move {
        match load_editor_recording(path.clone()).await {
            Ok(_) => complete_project_picker_request(Some(path), error, busy).await,
            Err(message) => {
                error.set(message);
                busy.set(false);
            }
        }
    });
}

fn delete_project(
    path: String,
    recordings: Signal<Vec<EditorRecordingEntry>>,
    mut pending_delete: Signal<Option<PendingRecordingDeletion>>,
    loading: Signal<bool>,
    mut error: Signal<String>,
    mut busy: Signal<bool>,
) {
    if busy() {
        return;
    }
    busy.set(true);
    error.set(String::new());
    spawn(async move {
        match delete_editor_recording_path(path).await {
            Ok(()) => {
                pending_delete.set(None);
                refresh_projects(recordings, loading, error).await;
            }
            Err(message) => error.set(message),
        }
        busy.set(false);
    });
}

fn finish_project_picker(
    selected_path: Option<String>,
    error: Signal<String>,
    mut busy: Signal<bool>,
) {
    if busy() {
        return;
    }
    busy.set(true);
    spawn(complete_project_picker_request(selected_path, error, busy));
}

async fn complete_project_picker_request(
    selected_path: Option<String>,
    mut error: Signal<String>,
    mut busy: Signal<bool>,
) {
    let args = serde_wasm_bindgen::to_value(&ProjectPickerCompleteArgs { selected_path }).unwrap();
    match serde_wasm_bindgen::from_value::<Ack>(invoke("complete_project_picker", args).await) {
        Ok(response) if response.ok => {}
        Ok(response) => {
            error.set(
                response
                    .error
                    .unwrap_or_else(|| String::from("Could not close project library.")),
            );
            busy.set(false);
        }
        Err(_) => {
            error.set(String::from("Could not close project library."));
            busy.set(false);
        }
    }
}
