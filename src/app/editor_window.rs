use super::*;

#[component]
pub(super) fn AlertModal(title: String, message: String, on_close: EventHandler<()>) -> Element {
    let close_from_backdrop = on_close.clone();
    rsx! {
        div { class: "app-alert-modal-layer",
            button {
                class: "app-alert-modal-backdrop",
                aria_label: "Close message",
                onclick: move |_| close_from_backdrop.call(())
            }
            section {
                class: "app-alert-modal",
                role: "alertdialog",
                aria_modal: "true",
                aria_labelledby: "app-alert-title",
                aria_describedby: "app-alert-description",
                h2 { id: "app-alert-title", "{title}" }
                p { id: "app-alert-description", "{message}" }
                div { class: "app-alert-modal-actions",
                    button {
                        autofocus: true,
                        onclick: move |_| on_close.call(()),
                        "Got it"
                    }
                }
            }
        }
    }
}

#[component]
pub(super) fn EditorWindow(
    on_recorder: EventHandler<()>,
    on_settings: EventHandler<()>,
    show_projects_initially: bool,
) -> Element {
    let mut session = use_signal(|| None::<EditorSessionInfo>);
    let mut error = use_signal(String::new);
    let mut selected_clip = use_signal(String::new);
    let mut recordings = use_signal(Vec::<EditorRecordingEntry>::new);
    let mut projects_loading = use_signal(|| true);
    let mut show_library = use_signal(|| show_projects_initially);
    let mut project_menu_open = use_signal(|| false);
    let edit_busy = use_signal(|| false);
    let preview_playing = use_signal(|| false);
    let preview_time = use_signal(|| 0.0f64);
    let mut project_name = use_signal(String::new);
    let rename_busy = use_signal(|| false);
    let mut can_undo = use_signal(|| false);
    let mut can_redo = use_signal(|| false);
    let mut deleting_recording = use_signal(String::new);
    let mut pending_recording_deletion = use_signal(|| None::<PendingRecordingDeletion>);
    let mut editor_notice = use_signal(|| None::<String>);

    use_future(move || async move {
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
                    .unwrap_or_else(|| String::from("Could not list Kelios recordings.")),
            ),
            Err(_) => error.set(String::from("Unexpected recording list response.")),
        }
        projects_loading.set(false);
    });

    use_future(move || async move {
        loop {
            let raw = invoke("get_editor_session", JsValue::UNDEFINED).await;
            match serde_wasm_bindgen::from_value::<Option<EditorSessionInfo>>(raw) {
                Ok(Some(next)) => {
                    let changed = session
                        .read()
                        .as_ref()
                        .map(|current| {
                            current.output_path != next.output_path
                                || current.project != next.project
                        })
                        .unwrap_or(true);
                    if changed {
                        if let Some(notice) = next.recovery_notice.clone() {
                            editor_notice.set(Some(notice));
                        }
                        project_name.set(next.project.project_id.clone());
                        let selected_exists = next.project.tracks.iter().any(|track| {
                            track
                                .clips
                                .iter()
                                .any(|clip| clip.id == *selected_clip.read())
                        });
                        if !selected_exists {
                            selected_clip.set(String::new());
                        }
                        session.set(Some(next));
                        refresh_editor_history_state(can_undo, can_redo).await;
                        error.set(String::new());
                    }
                }
                Ok(None) => {}
                Err(_) => error.set(String::from("Could not load the editor project.")),
            }
            sleep_ms(500).await;
        }
    });
    let back_from_rail = on_recorder.clone();
    let back_from_empty = on_recorder;
    let active_output_path = session
        .read()
        .as_ref()
        .map(|active| active.output_path.clone())
        .unwrap_or_default();
    let has_other_projects = recordings
        .read()
        .iter()
        .any(|recording| recording.path != active_output_path);

    rsx! {
        Stylesheets {}
        main { class: "editor-window",
            aside { class: "editor-rail",
                div { class: "editor-brand", img { src: asset!("/assets/kelios.svg"), alt: "Kelios" } }
                nav { class: "editor-rail-nav", aria_label: "Kelios workspace",
                    button {
                        class: "editor-rail-tab",
                        onclick: move |_| back_from_rail.call(()),
                        span { class: "editor-rail-icon", Video { size: 22, stroke_width: 2 } }
                        small { "Record" }
                    }
                    button { class: "editor-rail-tab active", aria_current: "page",
                        span { class: "editor-rail-icon", Clapperboard { size: 22, stroke_width: 2 } }
                        small { "Editor" }
                    }
                }
                div { class: "editor-rail-spacer" }
                nav { class: "editor-rail-nav editor-rail-nav-bottom", aria_label: "Settings and help",
                    button { class: "editor-rail-tab", onclick: move |_| on_settings.call(()),
                        span { class: "editor-rail-icon", Settings { size: 21, stroke_width: 2 } }
                        small { "Settings" }
                    }
                    div { class: "editor-rail-tab editor-rail-placeholder", aria_disabled: "true",
                        span { class: "editor-rail-icon", CircleQuestionMark { size: 21, stroke_width: 2 } }
                        small { "Help" }
                    }
                }
            }
            div { class: "editor-main",
                if !show_library() {
                    if session.read().is_some() {
                        header { class: "editor-window-header",
                            div { class: "editor-project-navigation",
                                button {
                                    class: "editor-project-back",
                                    aria_label: "Back to projects",
                                    title: "Back to projects",
                                    onclick: move |_| {
                                        project_menu_open.set(false);
                                        show_library.set(true);
                                    },
                                    ArrowLeft { size: 18, stroke_width: 2 }
                                }
                                form {
                                    class: "editor-project-name-form",
                                    onsubmit: move |event| {
                                        event.prevent_default();
                                        submit_editor_rename(
                                            project_name(), project_name, session, recordings,
                                            rename_busy, error, can_undo, can_redo,
                                        );
                                    },
                                    input {
                                        class: "editor-project-name-input",
                                        aria_label: "Project file or folder name",
                                        title: "Edit project file or folder name",
                                        value: "{project_name}",
                                        maxlength: "128",
                                        disabled: rename_busy(),
                                        oninput: move |event| project_name.set(event.value()),
                                        onblur: move |_| submit_editor_rename(
                                            project_name(), project_name, session, recordings,
                                            rename_busy, error, can_undo, can_redo,
                                        )
                                    }
                                    if !rename_busy() {
                                        Pencil {
                                            class: "editor-project-edit-icon",
                                            size: 14,
                                            stroke_width: 2
                                        }
                                    }
                                }
                                button {
                                    class: "editor-project-switcher",
                                    aria_label: "Choose another project",
                                    title: "Choose another project",
                                    aria_expanded: project_menu_open(),
                                    onclick: move |_| project_menu_open.toggle(),
                                    ChevronDown { size: 16, stroke_width: 2 }
                                }
                                if project_menu_open() {
                                    div {
                                        class: "editor-project-menu-dismiss",
                                        onclick: move |_| project_menu_open.set(false)
                                    }
                                    div { class: "editor-project-menu",
                                        if has_other_projects {
                                            for recording in recordings.read().iter() {
                                                if recording.path != active_output_path {
                                                    button {
                                                        class: "editor-project-menu-item",
                                                        key: "switch-{recording.path}",
                                                        disabled: projects_loading(),
                                                        onclick: {
                                                            let path = recording.path.clone();
                                                            move |_| {
                                                                let path = path.clone();
                                                                async move {
                                                                    projects_loading.set(true);
                                                                    match load_editor_recording(path).await {
                                                                        Ok(next) => {
                                                                            project_name.set(next.project.project_id.clone());
                                                                            session.set(Some(next));
                                                                            selected_clip.set(String::new());
                                                                            can_undo.set(false);
                                                                            can_redo.set(false);
                                                                            project_menu_open.set(false);
                                                                            error.set(String::new());
                                                                        }
                                                                        Err(message) => error.set(message),
                                                                    }
                                                                    projects_loading.set(false);
                                                                }
                                                            }
                                                        },
                                                        b { "{recording.name}" }
                                                        small {
                                                            {format!(
                                                                "{} track{}{}",
                                                                recording.track_count,
                                                                if recording.track_count == 1 { "" } else { "s" },
                                                                recording.duration_s
                                                                    .map(|duration| format!(" · {}", fmt_media_duration(duration)))
                                                                    .unwrap_or_default()
                                                            )}
                                                        }
                                                    }
                                                }
                                            }
                                        } else {
                                            div { class: "editor-project-menu-empty", "No other projects" }
                                        }
                                    }
                                }
                            }
                            EditorExportControl {
                                key: "{active_output_path}",
                                project_path: active_output_path.clone()
                            }
                        }
                    }
                }
                if show_library() || session.read().is_none() {
                    section { class: "editor-library",
                        if projects_loading() {
                            div { class: "editor-library-empty", "Loading projects…" }
                        } else if recordings.read().is_empty() {
                            div { class: "editor-library-empty",
                                h2 { "No recordings yet" }
                                p { "Record something in Kelios and it will appear here automatically." }
                                button {
                                    class: "editor-empty-action",
                                    onclick: move |_| back_from_empty.call(()),
                                    "Go to Recorder"
                                }
                            }
                        } else {
                            div { class: "editor-library-list",
                                for recording in recordings.read().iter() {
                                    article {
                                        class: "editor-library-project",
                                        key: "{recording.path}",
                                        button {
                                            class: "editor-library-project-open",
                                            disabled: projects_loading() || !deleting_recording.read().is_empty(),
                                            aria_label: format!("Open {}", recording.name),
                                            onclick: {
                                                let path = recording.path.clone();
                                                move |_| {
                                                    let path = path.clone();
                                                    async move {
                                                        projects_loading.set(true);
                                                        match load_editor_recording(path).await {
                                                            Ok(next) => {
                                                                project_name.set(next.project.project_id.clone());
                                                                session.set(Some(next));
                                                                selected_clip.set(String::new());
                                                                can_undo.set(false);
                                                                can_redo.set(false);
                                                                show_library.set(false);
                                                                error.set(String::new());
                                                            }
                                                            Err(message) => error.set(message),
                                                        }
                                                        projects_loading.set(false);
                                                    }
                                                }
                                            },
                                            span { class: "editor-project-thumbnail",
                                                if let Some(thumbnail_path) = recording.thumbnail_path.as_ref() {
                                                    img {
                                                        src: convert_file_src(thumbnail_path),
                                                        alt: "",
                                                        loading: "lazy"
                                                    }
                                                } else {
                                                    Clapperboard { size: 24, stroke_width: 1 }
                                                }
                                            }
                                            span { class: "editor-project-copy",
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
                                            class: "editor-project-delete",
                                            title: format!("Delete {}", recording.name),
                                            aria_label: format!("Delete {}", recording.name),
                                            disabled: projects_loading() || !deleting_recording.read().is_empty(),
                                            onclick: {
                                                let path = recording.path.clone();
                                                let name = recording.name.clone();
                                                move |_| {
                                                    error.set(String::new());
                                                    pending_recording_deletion.set(Some(
                                                        PendingRecordingDeletion {
                                                            path: path.clone(),
                                                            name: name.clone(),
                                                        },
                                                    ));
                                                }
                                            },
                                            Trash { size: 17, stroke_width: 2 }
                                        }
                                    }
                                }
                            }
                        }
                    }
                } else if let Some(active) = session.read().as_ref() {
                    div { class: "editor-workspace",
                        div { class: "editor-upper-workspace",
                            EditorPreview {
                                key: "{active.project.project_id}",
                                project: active.project.clone(),
                                selected_clip: selected_clip(),
                                asset_paths: active.asset_paths.clone(),
                                playing: preview_playing,
                                playhead_seconds: preview_time,
                            }
                        }
                        TimelineView {
                            project: active.project.clone(),
                            asset_paths: active.asset_paths.clone(),
                            selected_clip: selected_clip(),
                            playing: preview_playing,
                            playhead_seconds: preview_time,
                            session,
                            busy: edit_busy,
                            error,
                            can_undo,
                            can_redo,
                            selected_clip_signal: selected_clip,
                            on_notice: move |message| editor_notice.set(Some(message)),
                            on_select: move |clip_id| {
                                selected_clip.set(clip_id);
                            }
                        }
                    }
                }
                if let Some(candidate) = pending_recording_deletion() {
                    div { class: "editor-delete-modal-layer",
                        button {
                            class: "editor-delete-modal-backdrop",
                            aria_label: "Cancel deletion",
                            onclick: move |_| {
                                if deleting_recording.read().is_empty() {
                                    pending_recording_deletion.set(None);
                                    error.set(String::new());
                                }
                            }
                        }
                        section {
                            class: "editor-delete-modal",
                            role: "alertdialog",
                            aria_modal: "true",
                            aria_labelledby: "editor-delete-title",
                            aria_describedby: "editor-delete-description",
                            h2 { id: "editor-delete-title", "Delete recording?" }
                            p {
                                id: "editor-delete-description",
                                "“{candidate.name}” and its project files will be permanently deleted. This cannot be undone."
                            }
                            if !error.read().is_empty() {
                                p { class: "editor-delete-modal-error", "{error}" }
                            }
                            div { class: "editor-delete-modal-actions",
                                button {
                                    class: "secondary",
                                    autofocus: true,
                                    disabled: !deleting_recording.read().is_empty(),
                                    onclick: move |_| {
                                        pending_recording_deletion.set(None);
                                        error.set(String::new());
                                    },
                                    "Cancel"
                                }
                                button {
                                    class: "danger",
                                    disabled: !deleting_recording.read().is_empty(),
                                    onclick: {
                                        let path = candidate.path.clone();
                                        move |_| {
                                            let path = path.clone();
                                            async move {
                                                deleting_recording.set(path.clone());
                                                match delete_editor_recording_path(path.clone()).await {
                                                    Ok(()) => {
                                                        recordings.write().retain(|entry| entry.path != path);
                                                        if session.read().as_ref().is_some_and(
                                                            |active| active.output_path == path
                                                        ) {
                                                            session.set(None);
                                                            selected_clip.set(String::new());
                                                            project_name.set(String::new());
                                                            can_undo.set(false);
                                                            can_redo.set(false);
                                                        }
                                                        pending_recording_deletion.set(None);
                                                        error.set(String::new());
                                                    }
                                                    Err(message) => error.set(message),
                                                }
                                                deleting_recording.set(String::new());
                                            }
                                        }
                                    },
                                    if deleting_recording.read().is_empty() {
                                        "Delete"
                                    } else {
                                        "Deleting…"
                                    }
                                }
                            }
                        }
                    }
                }
                if let Some(message) = editor_notice() {
                    AlertModal {
                        title: String::from("Project recovered"),
                        message,
                        on_close: move |_| editor_notice.set(None)
                    }
                }
                if pending_recording_deletion.read().is_none() && !error.read().is_empty() {
                    p { class: "error editor-error", "{error}" }
                }
            }
        }
    }
}
