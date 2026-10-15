use super::*;

// `inert` is presence-based in HTML. Dioxus 0.7's renderer does not
// recognize it as a boolean attribute: `false` leaves inert="false" on
// the node, which still disables every descendant. Omit it when open.
fn editor_panel_inert(open: bool) -> Option<&'static str> {
    (!open).then_some("")
}

fn editor_project_name(session: Option<&EditorSessionInfo>) -> String {
    session.map(|active| active.project.project_id.clone()).unwrap_or_default()
}

fn editor_name_identity_changed(current: Option<&EditorSessionInfo>, next: &EditorSessionInfo) -> bool {
    current.is_none_or(|current| current.output_path != next.output_path
        || current.project.project_id != next.project.project_id
        || current.native_session_id() != next.native_session_id())
}

#[cfg(test)]
mod panel_tests {
    use super::*;
    use dioxus::dioxus_core::{AttributeValue, Mutation, Mutations, VirtualDom};
    use std::{cell::RefCell, rc::Rc};

    #[test]
    fn loaded_project_has_a_name_and_background_edits_keep_the_draft() {
        let current = EditorSessionInfo {
            edit_revision: None,
            output_path: String::from("recordings/demo/screen.mp4"),
            project: ProjectManifest::new("demo", 5.0, 30),
            asset_paths: Vec::new(), source_aspect_ratio: Some(16.0 / 9.0), recovery_notice: None,
        };
        assert_eq!(editor_project_name(Some(&current)), "demo");
        let mut edited = current.clone();
        edited.project.output_canvas.padding_percent = 10;
        assert!(!editor_name_identity_changed(Some(&current), &edited));
        edited.project.project_id = String::from("renamed");
        assert!(editor_name_identity_changed(Some(&current), &edited));
        assert!(editor_name_identity_changed(None, &current));
        let mut reopened = current.clone();
        reopened.edit_revision = Some(EditorRevisionInfo { session_id: "reopened".into(), revision: "0".into() });
        assert!(editor_name_identity_changed(Some(&current), &reopened));
    }

    #[derive(Default)]
    struct ToastFixtureState {
        dismiss: RefCell<Option<EventHandler<()>>>,
        error: RefCell<Option<Signal<String>>>,
    }

    fn toast_fixture() -> Element {
        let state = consume_context::<Rc<ToastFixtureState>>();
        let mut error = use_signal(|| String::from("Cannot rename project"));
        let dismiss = use_callback(move |()| error.set(String::new()));
        *state.dismiss.borrow_mut() = Some(dismiss);
        *state.error.borrow_mut() = Some(error);
        rsx! { if !error().is_empty() { ErrorToast { message: error(), on_close: dismiss } } }
    }

    #[test]
    fn error_toast_can_be_dismissed_without_a_project_mutation() {
        let state = Rc::new(ToastFixtureState::default());
        let mut dom = VirtualDom::new(toast_fixture);
        dom.provide_root_context(state.clone());
        dom.rebuild_in_place();
        let dismiss = state.dismiss.borrow().unwrap();
        let error = state.error.borrow().unwrap();
        dom.in_runtime(|| dismiss.call(()));
        dom.process_events();
        let mut mutations = Mutations::default();
        dom.render_immediate(&mut mutations);
        assert!(mutations.edits.iter().any(|edit| matches!(edit,
            Mutation::Remove { .. } | Mutation::ReplaceWith { .. })),
            "Dismissing must remove or replace the toast node: {:?}", mutations.edits);
        dom.runtime().in_scope(error.origin_scope(), || assert!(error().is_empty()));
    }

    fn panel_fixture() -> Element {
        let state = consume_context::<Rc<RefCell<Option<Signal<bool>>>>>();
        let open = use_signal(|| false);
        *state.borrow_mut() = Some(open);
        rsx! { div { inert: editor_panel_inert(open()), button { "Close panel" } } }
    }

    fn inert_value(mutations: &Mutations) -> &AttributeValue {
        mutations.edits.iter().find_map(|edit| match edit {
            Mutation::SetAttribute { name: "inert", value, .. } => Some(value),
            _ => None,
        }).unwrap_or_else(|| panic!("Panel must explicitly update inert: {:?}", mutations.edits))
    }

    #[test]
    fn opening_panel_removes_inert_instead_of_rendering_false() {
        let state = Rc::new(RefCell::new(None::<Signal<bool>>));
        let mut dom = VirtualDom::new(panel_fixture);
        dom.provide_root_context(state.clone());
        let initial = dom.rebuild_to_vec();
        let mut open = state.borrow().unwrap();
        assert!(matches!(inert_value(&initial), AttributeValue::Text(value) if value.is_empty()));
        // Exercise repeated open/close with actual renderer mutations, not
        // just the Rust helper's return value.
        for next in [true, false, true, false] {
            dom.runtime().in_scope(open.origin_scope(), || open.set(next));
            dom.process_events();
            let mut mutations = Mutations::default();
            dom.render_immediate(&mut mutations);
            if next {
                assert!(matches!(inert_value(&mutations), AttributeValue::None),
                    "Open panels must remove inert so all controls can be clicked");
            } else {
                assert!(matches!(inert_value(&mutations), AttributeValue::Text(value) if value.is_empty()),
                    "Closed panels must block keyboard focus and clicks");
            }
        }
    }
}

#[component]
pub(super) fn AlertModal(title: String, message: String, on_close: EventHandler<()>) -> Element {
    let close_from_backdrop = on_close;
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
    initial_session: Signal<Option<EditorSessionInfo>>,
    on_projects: EventHandler<()>,
) -> Element {
    let mut session = use_signal(move || initial_session.read().clone());
    let mut error = use_signal(String::new);
    let mut selected_clip = use_signal(String::new);
    let notice=use_signal(String::new);
    let reveal=use_signal(||None::<(String,Vec<String>)>);
    let mut narration_feedback=use_context_provider(move ||narration_creator::NarrationFeedback {notice,reveal});
    let voiceover_launch=use_signal(||None::<Option<String>>);
    use_context_provider(move ||narration_creator::NarrationLaunch {request:voiceover_launch});
    let mut feedback_owner=use_signal(String::new);
    use_effect(move || {
        let owner=session.read().as_ref().map(|active|format!("{}:{:?}",active.output_path,active.native_session_id())).unwrap_or_default();
        if *feedback_owner.peek()!=owner {
            feedback_owner.set(owner);
            narration_feedback.notice.set(String::new());
            narration_feedback.reveal.set(None);
        }
    });
    let mut element_settings_open = use_signal(|| false);
    let element_text_busy = use_signal(|| false);
    let element_menu = use_signal(|| None::<(String, f64, f64)>);
    use_context_provider(move || element_editor::ElementActionContext {
        menu:element_menu,
        settings_open:element_settings_open, text_busy:element_text_busy,
    });
    let mut recordings = use_signal(Vec::<EditorRecordingEntry>::new);
    let mut projects_loading = use_signal(|| true);
    let mut project_menu_open = use_signal(|| false);
    let edit_busy = use_signal(|| false);
    let preview_playing = use_signal(|| false);
    let preview_time = use_signal(|| 0.0f64);
    let mut project_name = use_signal(move || {
        editor_project_name(session.read().as_ref())
    });
    let rename_busy = use_signal(|| false);
    let mut can_undo = use_signal(|| false);
    let mut can_redo = use_signal(|| false);
    let mut editor_notice = use_signal(|| None::<String>);
    let mut tools_panel_open = use_signal(|| false);
    let active_tool = use_signal(String::new);
    let video_adjustment_draft = use_signal(|| None::<kelios_project::VideoAdjustments>);
    let mut ai_panel_open = use_signal(|| false);
    let mut ai_comparison=use_signal(||None::<EditorSessionInfo>);
    let ai_comparison_time=use_signal(||0.0);
    let ai_comparison_playing=use_signal(||false);
    let mut preview_session=use_signal(||None::<EditorSessionInfo>);
    use_effect(move || {
        let committed=session.read().clone();
        let mut comparison=ai_comparison.read().clone();
        if comparison.as_ref().is_some_and(|c|committed.as_ref().is_none_or(|s|s.edit_revision!=c.edit_revision)) || preview_playing() {
            if comparison.is_some() {ai_comparison.set(None);comparison=None;}
        }
        preview_session.set(comparison.or(committed));
    });
    editor_audio_playback::use_editor_audio_graph(error);
    editor_commands::use_editor_mutation_queue(session, error, can_undo, can_redo, preview_playing, preview_time);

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
            let Some(revision) = editor_commands::editor_idle_revision() else {
                sleep_ms(100).await;
                continue;
            };
            let raw = invoke("get_editor_session", JsValue::UNDEFINED).await;
            if editor_commands::editor_idle_revision() != Some(revision) {
                continue;
            }
            match serde_wasm_bindgen::from_value::<Option<EditorSessionInfo>>(raw) {
                Ok(Some(next)) => {
                    let changed = session
                        .read()
                        .as_ref()
                        .map(|current| {
                            current.output_path != next.output_path
                                || current.project != next.project
                                || current.edit_revision != next.edit_revision
                        })
                        .unwrap_or(true);
                    if changed {
                        if let Some(notice) = next.recovery_notice.clone() {
                            editor_notice.set(Some(notice));
                        }
                        // Background edits must not replace an in-progress
                        // name draft. Reset it only when the actual project
                        // identity changes (including an external rename).
                        let name_changed = editor_name_identity_changed(session.read().as_ref(), &next);
                        if name_changed {
                            let mut draft = video_adjustment_draft;
                            draft.set(None);
                            project_name.set(next.project.project_id.clone());
                        }
                        let selected_exists = next.project.tracks.iter().any(|track| {
                            track
                                .clips
                                .iter()
                                .any(|clip| clip.id == *selected_clip.read())
                        }) || next.project.transcripts.iter().flat_map(|t|&t.segments)
                            .any(|segment|format!("caption-segment:{}",segment.id)==*selected_clip.read());
                        if !selected_exists {
                            selected_clip.set(String::new());
                        }
                        session.set(Some(next));
                        refresh_editor_history_state(can_undo, can_redo).await;
                        error.set(String::new());
                    }
                }
                Ok(None) => {
                    if session.read().is_some() {
                        session.set(None);
                        selected_clip.set(String::new());
                        project_name.set(String::new());
                        can_undo.set(false);
                        can_redo.set(false);
                    }
                }
                Err(_) => error.set(String::from("Could not load the editor project.")),
            }
            sleep_ms(500).await;
        }
    });
    let open_projects_from_header = on_projects;
    let open_projects_from_empty = on_projects;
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
        main { class: "editor-window",
            div { class: "editor-main",
                if session.read().is_some() {
                        header { class: "editor-window-header",
                            div { class: "editor-project-navigation",
                                onkeydown:move |event|{if project_menu_open()&&event.key()==Key::Escape {event.stop_propagation();project_menu_open.set(false);}},
                                button {
                                    class: "app-back-button",
                                    aria_label: "Back to projects",
                                    title: "Back to projects",
                                    onclick: move |_| {
                                        project_menu_open.set(false);
                                        spawn(async move {
                                            editor_commands::flush_editor_edits().await;
                                            open_projects_from_header.call(());
                                        });
                                    },
                                    ArrowLeft { size: 18, stroke_width: 2 }
                                }
                                form {
                                    class: "editor-project-name-form",
                                    onsubmit: move |event| {
                                        event.prevent_default();
                                        submit_editor_rename(project_name(), EditorRenameSignals {
                                            project_name, session, recordings, busy: rename_busy,
                                            error, can_undo, can_redo,
                                        });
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
                                            project_name(), EditorRenameSignals {
                                                project_name, session, recordings, busy: rename_busy,
                                                error, can_undo, can_redo,
                                            },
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
                                div {class:"editor-project-dropdown",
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
                                    div { class: "editor-project-menu dropdown-menu",role:"menu",aria_label:"Projects",
                                        span {class:"dropdown-title","Projects"}
                                        if has_other_projects {
                                            for recording in recordings.read().iter() {
                                                if recording.path != active_output_path {
                                                    button {
                                                        class: "editor-project-menu-item dropdown-option",role:"menuitem",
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
                                                                            let mut draft = video_adjustment_draft;
                                                                            draft.set(None);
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
                            }
                            EditorExportControl {
                                key: "{active_output_path}",
                                project_path: active_output_path.clone()
                            }
                        }
                }
                if let Some(active) = session.read().as_ref() {
                    div { class: "editor-workspace",
                        div {
                            class: if !tools_panel_open() && !ai_panel_open() {
                                "editor-upper-workspace tools-collapsed ai-collapsed"
                            } else if !tools_panel_open() {
                                "editor-upper-workspace tools-collapsed"
                            } else if !ai_panel_open() {
                                "editor-upper-workspace ai-collapsed"
                            } else {
                                "editor-upper-workspace"
                            },
                            ontransitionend: move |_| position_editor_camera_overlay(),
                            div {
                                class: if tools_panel_open() { "editor-panel-slot editor-panel-slot-left" } else { "editor-panel-slot editor-panel-slot-left collapsed" },
                                inert: editor_panel_inert(tools_panel_open()),
                                aria_hidden: !tools_panel_open(),
                                EditorToolsPanel {
                                    active_tool,
                                    video_adjustment_draft,
                                    session,
                                    busy: edit_busy,
                                    error,
                                    can_undo,
                                    can_redo,
                                    selected_clip,
                                    playing: preview_playing,
                                    playhead_seconds: preview_time,
                                    on_collapse: move |_| tools_panel_open.set(false),
                                }
                            }
                            EditorPreview {
                                key: if ai_comparison.read().is_some() {"proposal-preview"}else{"committed-preview"},
                                video_adjustments: ai_comparison.read().as_ref().map_or_else(||video_adjustment_draft().unwrap_or(active.project.video_adjustments),|c|c.project.video_adjustments),
                                error,
                                session: preview_session,
                                project: ai_comparison.read().as_ref().map_or_else(||active.project.clone(),|c|c.project.clone()),
                                selected_clip: if ai_comparison.read().is_some() {String::new()}else{selected_clip()},
                                asset_paths: ai_comparison.read().as_ref().map_or_else(||active.asset_paths.clone(),|c|c.asset_paths.clone()),
                                playing: if ai_comparison.read().is_some(){ai_comparison_playing}else{preview_playing},
                                playhead_seconds: if ai_comparison.read().is_some(){ai_comparison_time}else{preview_time},
                                read_only: ai_comparison.read().is_some(),
                                on_clear_selection: move |_| {if ai_comparison.read().is_none(){selected_clip.set(String::new());}},
                                on_select_clip: move |clip_id| selected_clip.set(clip_id),
                                on_edit_element: move |clip_id: String| {
                                    selected_clip.set(clip_id);
                                    element_settings_open.set(true);
                                },
                                on_edit: move |operation| submit_editor_edit(
                                    operation,
                                    session,
                                    edit_busy,
                                    error,
                                    can_undo,
                                    can_redo,
                                ),
                            }
                            div {
                                class: if ai_panel_open() { "editor-panel-slot editor-panel-slot-right" } else { "editor-panel-slot editor-panel-slot-right collapsed" },
                                inert: editor_panel_inert(ai_panel_open()),
                                aria_hidden: !ai_panel_open(),
                                EditorAiPanel {
                                    key: format!("assistant-{}",active.native_session_id().unwrap_or_default()),
                                    active: ai_panel_open(),
                                    session,comparison:ai_comparison,comparison_time:ai_comparison_time,
                                    playing:preview_playing,playhead:preview_time,can_undo,can_redo,selected_clip,
                                    on_collapse: move |_| ai_panel_open.set(false),
                                }
                            }
                            button {
                                class: if tools_panel_open() { "editor-panel-float editor-panel-float-left" } else { "editor-panel-float editor-panel-float-left visible" },
                                title: "Open editor tools",
                                aria_label: "Open editor tools panel",
                                aria_hidden: tools_panel_open(),
                                tabindex: if tools_panel_open() { "-1" } else { "0" },
                                onclick: move |_| tools_panel_open.set(true),
                                PanelLeftOpen { size: 19, stroke_width: 2 }
                                span { "Tools" }
                            }
                            button {
                                class: if ai_panel_open() { "editor-panel-float editor-panel-float-right" } else { "editor-panel-float editor-panel-float-right visible" },
                                title: "Open AI assistant",
                                aria_label: "Open AI assistant panel",
                                aria_hidden: ai_panel_open(),
                                tabindex: if ai_panel_open() { "-1" } else { "0" },
                                onclick: move |_| ai_panel_open.set(true),
                                PanelRightOpen { size: 19, stroke_width: 2 }
                                span { "AI" }
                            }
                        }
                        if ai_comparison.read().is_none() {
                            element_editor::SelectedElementEditor {
                                key: "{active_output_path}",
                                session, selected_clip, open: element_settings_open,
                                text_busy: element_text_busy,
                                busy: edit_busy, error, can_undo, can_redo,
                            }
                        }
                        narration_creator::NarrationCreator {key:format!("voiceover-{}",active.native_session_id().unwrap_or_default()),
                            session,can_undo,can_redo,playhead_seconds:preview_time,playing:preview_playing}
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
                            on_select: move |clip_id| {
                                selected_clip.set(clip_id);
                            }
                        }
                    }
                } else {
                    section { class: "editor-no-project",
                        Clapperboard { size: 34, stroke_width: 2 }
                        h2 { "Choose a project" }
                        p { "Open a Kelios recording to start editing." }
                        button {
                            onclick: move |_| open_projects_from_empty.call(()),
                            "Browse projects"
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
                if !error.read().is_empty() {
                    ErrorToast { message: error(), on_close: move |_| error.set(String::new()) }
                } else if !(narration_feedback.notice)().is_empty() {
                    AppToast {title:"Voiceover added",on_close:move |_|narration_feedback.notice.set(String::new()),
                        p {class:"editor-error-toast-message","{narration_feedback.notice}"}
                    }
                }
            }
        }
    }
}
