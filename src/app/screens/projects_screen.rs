use super::*;
use super::project_selection::*;

#[component]
pub(super) fn ProjectsScreen(
    workspace: Signal<String>,
    mut error: Signal<String>,
    transition: Signal<WorkspaceTransition>,
    initial_editor_session: Signal<Option<EditorSessionInfo>>,
    recording: bool,
) -> Element {
    let mut workspace = workspace;
    let recording_active = recording;
    let recordings = use_signal(Vec::<EditorRecordingEntry>::new);
    let loading = use_signal(|| true);
    let busy = use_signal(|| false);
    let mut pending_delete = use_signal(|| None::<PendingRecordingDeletion>);
    let mut selecting = use_signal(|| false);
    let mut selected = use_signal(std::collections::BTreeSet::<String>::new);
    use_future(move || refresh_projects(recordings, loading, error));

    rsx! {
        main { class: "project-picker-window projects-workspace", onkeydown: move |event| {
            if event.key() == Key::Escape && !busy() {
                if pending_delete.peek().is_some() { pending_delete.set(None); }
                else if selecting() { selecting.set(false); selected.set(Default::default()); }
            }
        },
            header { class: if selecting(){"projects-workspace-header has-selection"}else{"projects-workspace-header"},
                if recording {
                    button { r#type: "button", class: "app-back-button", title: "Back to developer controls", aria_label: "Back to developer controls",
                        onclick: move |_| workspace.set("dev-controls".into()),
                        ArrowLeft { size: 18, stroke_width: 2 }
                    }
                }
                h1 { "Projects" }
                div {class:"projects-workspace-actions",
                    ProjectSelectionControls { recordings, selected, selecting, busy, loading, error, disabled: recording_active }
                    batch_export::BatchExport {paths:selected.read().iter().cloned().collect::<Vec<_>>(),disabled:recording_active}
                }
                button {
                    aria_label: "Refresh projects", title: "Refresh projects",
                    disabled: busy() || loading(),
                    onclick: move |_| {
                        spawn(refresh_projects(recordings, loading, error));
                    },
                    RefreshCw { size: 18, stroke_width: 2 }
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
                            article { class: if selected.read().contains(&recording.path) { "project-picker-card selected" } else { "project-picker-card" }, key: "{recording.path}",
                                if selecting() {
                                    ProjectSelectionCheckbox { selected, path: recording.path.clone(), name: recording.name.clone(), disabled: busy() || recording_active }
                                }
                                button {
                                    class: "project-picker-open", disabled: busy() || recording_active,
                                    aria_label: format!("{} {}", if selecting() { "Select" } else { "Open" }, recording.name),
                                    onclick: {
                                        let path = recording.path.clone();
                                        move |_| {
                                            if selecting() { toggle_project_selection(selected, path.clone()); }
                                            else { open_project(path.clone(), workspace, error, busy, transition, initial_editor_session); }
                                        }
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
                                        if let Some(message) = recording.load_error.as_ref() {
                                            small { class: "project-picker-error", "{message}" }
                                        } else {
                                            small { {project_summary(recording)} }
                                        }
                                    }
                                }
                                if !selecting() { button {
                                    class: "project-picker-delete", disabled: busy() || recording_active,
                                    title: format!("Delete {}", recording.name),
                                    aria_label: format!("Delete {}", recording.name),
                                    onclick: {
                                        let pending = PendingRecordingDeletion {
                                            path: recording.path.clone(), name: recording.name.clone()
                                        };
                                        move |_| pending_delete.set(Some(pending.clone()))
                                    },
                                    Trash { size: 17, stroke_width: 2 }
                                } }
                            }
                        }
                    }
                }
            }
            if !error.read().is_empty() {
                ErrorToast { message: error(), on_close: move |_| error.set(String::new()) }
            }
            if let Some(pending) = pending_delete.read().as_ref() {
                div { class: "project-picker-modal-layer",
                    button { class: "project-picker-modal-backdrop", aria_label: "Cancel deletion", disabled: busy(), onclick: move |_| pending_delete.set(None) }
                    section { class: "project-picker-modal", role: "alertdialog", aria_modal: "true",
                        h2 { "Delete project?" }
                        p { "This permanently deletes “{pending.name}” and its project media." }
                        div { class: "project-picker-modal-actions",
                            button { class: "secondary", disabled: busy(), onclick: move |_| pending_delete.set(None), "Cancel" }
                            button {
                                class: "danger", disabled: busy(),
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

fn open_project(
    path: String,
    workspace: Signal<String>,
    mut error: Signal<String>,
    mut busy: Signal<bool>,
    transition: Signal<WorkspaceTransition>,
    mut initial_editor_session: Signal<Option<EditorSessionInfo>>,
) {
    if busy() {
        return;
    }
    busy.set(true);
    error.set(String::new());
    spawn(async move {
        match load_editor_recording(path).await {
            Ok(next) => {
                initial_editor_session.set(Some(next));
                workspace_switcher::transition_main_workspace(true, "editor-direct", workspace, error, transition);
            }
            Err(message) => error.set(message),
        }
        busy.set(false);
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

fn project_summary(recording: &EditorRecordingEntry) -> String {
    format!(
        "{} · {} track{}{}",
        fmt_file_size(recording.size_bytes),
        recording.track_count,
        if recording.track_count == 1 { "" } else { "s" },
        recording
            .duration_s
            .map(|duration| format!(" · {}", fmt_media_duration(duration)))
            .unwrap_or_default()
    )
}
