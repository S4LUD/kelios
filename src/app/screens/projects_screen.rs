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
    let initialized = use_signal(|| false);
    let busy = use_signal(|| false);
    let creating = use_signal(|| false);
    let mut pending_delete = use_signal(|| None::<PendingRecordingDeletion>);
    let mut selecting = use_signal(|| false);
    let mut selected = use_signal(std::collections::BTreeSet::<String>::new);
    use_future(move || refresh_projects(recordings, loading, initialized, error));

    rsx! {
        main { class: "project-picker-window projects-workspace", onkeydown: move |event| {
            if event.key() == Key::Escape && !busy() {
                if pending_delete.peek().is_some() { pending_delete.set(None); }
                else if selecting() { selecting.set(false); selected.set(Default::default()); }
            }
        },
            header { class: if selecting(){"projects-workspace-header has-selection"}else{"projects-workspace-header"},
                div { class: "projects-workspace-titlebar",
                if recording {
                    button { r#type: "button", class: "app-back-button", title: "Back to developer controls", aria_label: "Back to developer controls",
                        onclick: move |_| workspace.set("dev-controls".into()),
                        ArrowLeft { size: 18, stroke_width: 2 }
                    }
                }
                h1 { "Projects" }
                div {class:"projects-workspace-actions",
                    if !selecting() {
                        button {r#type:"button",class:"project-create",
                            disabled:recording_active || busy() || transition()!=WorkspaceTransition::Idle,
                            onclick:move |_|new_project(workspace,error,busy,creating,transition,initial_editor_session),
                            if creating() {"Creating…"}else{Plus {size:15,stroke_width:2} "New project"}
                        }
                    }
                    if !recordings.read().is_empty() || selecting() {
                        button {
                            r#type: "button", class: "project-selection-toggle",
                            disabled: recording_active || busy() || loading(),
                            aria_label: if selecting() {"Finish selecting projects"} else {"Select projects"},
                            aria_pressed: selecting(),
                            onclick: move |_| {
                                selected.set(Default::default());
                                selecting.set(!selecting());
                            },
                            if selecting() { "Done" } else { Check {size:15,stroke_width:2} "Select" }
                        }
                    }
                    batch_export::BatchExport {paths:selected.read().iter().cloned().collect::<Vec<_>>(),disabled:recording_active}
                }
                button {
                    class: "projects-refresh", "data-refreshing": loading().to_string(),
                    aria_label: "Refresh projects", title: "Refresh projects",
                    disabled: busy() || loading(),
                    onclick: move |_| {
                        spawn(refresh_projects(recordings, loading, initialized, error));
                    },
                    RefreshCw { size: 18, stroke_width: 2 }
                }
                }
                ProjectSelectionControls { recordings, selected, selecting, busy, loading, error, disabled: recording_active, toolbar_only: true }
            }
            section { class: "project-picker-content", aria_busy: loading(),
                if recordings.read().is_empty() {
                    // The header refresh icon is the only loading indicator.
                    // Do not flash the empty-library message before the first response.
                    if initialized() {
                        div { class: "project-picker-empty",
                            Clapperboard { size: 30, stroke_width: 2 }
                            h2 { "No projects yet" }
                            p { "Create a project or record your screen to get started." }
                        }
                    }
                } else {
                    div { class: "project-picker-grid",
                        for recording in recordings.read().iter() {
                            article { class: if selected.read().contains(&recording.path) { "project-picker-card selected" } else { "project-picker-card" }, key: "{recording.path}",
                                ProjectSelectionCheckbox { selected, path: recording.path.clone(), name: recording.name.clone(), disabled: busy() || recording_active, visible: selecting() }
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
                                    span { class: "project-picker-copy",
                                        b { title:"{recording.name}","{recording.name}" }
                                        if let Some(message) = recording.load_error.as_ref() {
                                            small { class: "project-picker-error", "{message}" }
                                        } else {
                                            small { {project_summary(recording)} }
                                        }
                                    }
                                    }
                                }
                                if !selecting() { button {
                                    class: "project-picker-delete", disabled: busy() || recording_active || loading(),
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
                                    move |_| delete_project(path.clone(), recordings, pending_delete, loading, initialized, error, busy)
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
    mut initialized: Signal<bool>,
    mut error: Signal<String>,
) {
    if *initialized.peek() && *loading.peek() { return; }
    let refreshing = *initialized.peek();
    let started = js_sys::Date::now();
    loading.set(true);
    match serde_wasm_bindgen::from_value::<EditorRecordingListResp>(
        invoke("list_editor_recordings", JsValue::UNDEFINED).await,
    ) {
        Ok(EditorRecordingListResp {
            ok: true,
            data: Some(entries),
            ..
        }) => {
            // Leave the keyed cards and their decoded thumbnails mounted.
            // An unchanged response must not replace the visible library.
            if *recordings.peek() != entries { recordings.set(entries); }
            // Initial listing also runs after an open failure returns here.
            // Its success must not erase the error explaining that failure.
            if refreshing { error.set(String::new()); }
        }
        Ok(response) => error.set(
            response
                .error
                .unwrap_or_else(|| String::from("Could not load projects.")),
        ),
        Err(_) => error.set(String::from("Unexpected project library response.")),
    }
    if refreshing {
        // Data is published immediately above. Only the button's busy feedback
        // gets a minimum lifetime, avoiding a one-frame flash on fast responses.
        sleep_ms(project_refresh_feedback_delay(js_sys::Date::now()-started)).await;
    }
    initialized.set(true);
    loading.set(false);
}

fn project_refresh_feedback_delay(elapsed_ms: f64) -> i32 {
    (300.0-elapsed_ms).clamp(0.0,300.0).round() as i32
}

fn open_project(
    path: String,
    workspace: Signal<String>,
    error: Signal<String>,
    busy: Signal<bool>,
    transition: Signal<WorkspaceTransition>,
    initial_editor_session: Signal<Option<EditorSessionInfo>>,
) {
    if busy() || transition()!=WorkspaceTransition::Idle {
        return;
    }
    workspace_switcher::open_project_in_editor(path, workspace, error, transition, initial_editor_session);
}

fn new_project(
    workspace:Signal<String>,mut error:Signal<String>,mut busy:Signal<bool>,
    mut creating:Signal<bool>,transition:Signal<WorkspaceTransition>,
    initial_editor_session:Signal<Option<EditorSessionInfo>>,
) {
    if busy() || transition()!=WorkspaceTransition::Idle {return;}
    busy.set(true);creating.set(true);error.set(String::new());
    spawn(async move {
        let result=editor_commands::create_blank_project().await;
        busy.set(false);creating.set(false);
        match result {
            Ok(path)=>open_project(path,workspace,error,busy,transition,initial_editor_session),
            Err(message)=>error.set(message),
        }
    });
}

fn delete_project(
    path: String,
    recordings: Signal<Vec<EditorRecordingEntry>>,
    mut pending_delete: Signal<Option<PendingRecordingDeletion>>,
    loading: Signal<bool>,
    initialized: Signal<bool>,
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
                refresh_projects(recordings, loading, initialized, error).await;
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

#[cfg(test)]
mod refresh_tests {
    use super::*;
    #[test]
    fn fast_refresh_feedback_has_a_bounded_minimum_without_delaying_slow_responses() {
        assert_eq!(project_refresh_feedback_delay(0.0),300);
        assert_eq!(project_refresh_feedback_delay(50.0),250);
        assert_eq!(project_refresh_feedback_delay(300.0),0);
        assert_eq!(project_refresh_feedback_delay(2000.0),0);
        assert_eq!(project_refresh_feedback_delay(-1000.0),300);
    }
}
