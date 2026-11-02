use super::*;

// `inert` is presence-based in HTML. Dioxus 0.7's renderer does not
// recognize it as a boolean attribute: `false` leaves inert="false" on
// the node, which still disables every descendant. Omit it when open.
fn editor_panel_inert(open: bool) -> Option<&'static str> {
    (!open).then_some("")
}

fn voiceover_notice_title(message:&str)->&'static str {
    if message.starts_with("Audio exported:") {"Audio exported"}
    else if message=="Preparing audio export…" {"Exporting audio"}
    else if message.starts_with("Voiceover exported:") {"Voiceover exported"}
    else if message=="Preparing voiceover export…" {"Exporting voiceover"}
    else {"Voiceover added"}
}
fn voiceover_notice_expires(message:&str,error:&str)->bool {
    !message.is_empty() && !matches!(message,"Preparing voiceover export…"|"Preparing audio export…") && error.is_empty()
}

#[cfg(test)]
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
    fn voiceover_success_expires_but_pending_work_and_errors_do_not() {
        assert_eq!(voiceover_notice_title("Audio exported: C:/Music/audio.wav"),"Audio exported");
        assert_eq!(voiceover_notice_title("Preparing audio export…"),"Exporting audio");
        assert!(voiceover_notice_expires("Audio exported: audio.wav",""));
        assert!(!voiceover_notice_expires("Preparing audio export…",""));
        assert_eq!(voiceover_notice_title("Voiceover exported: C:/Music/voice.wav"),"Voiceover exported");
        assert_eq!(voiceover_notice_title("Preparing voiceover export…"),"Exporting voiceover");
        assert_eq!(voiceover_notice_title("Your audio clip is ready on the timeline."),"Voiceover added");
        assert!(voiceover_notice_expires("Voiceover exported: voice.wav",""));
        assert!(voiceover_notice_expires("Your audio clip is ready on the timeline.",""));
        assert!(!voiceover_notice_expires("Preparing voiceover export…",""));
        assert!(!voiceover_notice_expires("",""));
        assert!(!voiceover_notice_expires("Voiceover exported: voice.wav","Unresolved error"));
    }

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

    fn focused_workspace_fixture() -> Element {
        let state = consume_context::<Rc<RefCell<Option<Signal<bool>>>>>();
        let expanded = use_signal(|| false);
        let mut panel_open = use_signal(|| true);
        *state.borrow_mut() = Some(expanded);
        rsx! {
            div { class:"editor-background", inert:editor_panel_inert(!expanded()), aria_hidden:expanded(),
                button { onclick:move |_| panel_open.set(false), "Collapse" }
                if panel_open() { span { "Captions panel" } }
            }
        }
    }

    #[test]
    fn expanded_workspace_blocks_background_without_unmounting_panel() {
        let state = Rc::new(RefCell::new(None::<Signal<bool>>));
        let mut dom = VirtualDom::new(focused_workspace_fixture);
        dom.provide_root_context(state.clone());
        let initial = dom.rebuild_to_vec();
        assert!(matches!(inert_value(&initial), AttributeValue::None));
        let mut expanded = state.borrow().unwrap();
        for next in [true, false, true, false] {
            dom.runtime().in_scope(expanded.origin_scope(), || expanded.set(next));
            dom.process_events();
            let mut mutations = Mutations::default();
            dom.render_immediate(&mut mutations);
            assert_eq!(matches!(inert_value(&mutations), AttributeValue::Text(value) if value.is_empty()), next);
            assert!(!mutations.edits.iter().any(|edit| matches!(edit,
                Mutation::Remove { .. } | Mutation::ReplaceWith { .. })),
                "Maximize/restore must preserve the existing panel and its local state");
        }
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
    project_header:Signal<Option<project_name_editor::ProjectNameState>>,
    on_projects: EventHandler<()>,
) -> Element {
    let mut session = use_signal(move || initial_session.read().clone());
    let mut error = use_signal(String::new);
    let mut selected_clip = use_signal(String::new);
    ai_visual_context::use_visual_focus(session,selected_clip);
    let notice=use_signal(String::new);
    let reveal=use_signal(||None::<(String,Vec<String>)>);
    let mut narration_feedback=use_context_provider(move ||narration_creator::NarrationFeedback {notice,reveal});
    let caption_sync_open=use_signal(||false);
    use_context_provider(move ||automatic_captions::CaptionSyncLaunch {open:caption_sync_open});
    let mut notice_epoch=use_signal(||0u64);
    let mut notice_closing=use_signal(||false);
    use_effect(move || {
        let message=(narration_feedback.notice)();let current_error=error();
        let token=notice_epoch.peek().wrapping_add(1);notice_epoch.set(token);notice_closing.set(false);
        if !voiceover_notice_expires(&message,&current_error){return;}
        spawn(async move {
            sleep_ms(5000).await;
            if !notice_epoch.try_read().ok().is_some_and(|epoch|*epoch==token){return;}
            notice_closing.set(true);
            sleep_ms(160).await;
            if notice_epoch.try_read().ok().is_some_and(|epoch|*epoch==token){narration_feedback.notice.set(String::new());}
        });
    });
    let voiceover_launch=use_signal(||None::<Option<String>>);
    use_context_provider(move ||narration_creator::NarrationLaunch {request:voiceover_launch});
    let mut feedback_owner=use_signal(String::new);
    // Owned here, not by TimelineView: the mutation queue resets it after an
    // edit is saved, which can happen after the timeline has unmounted.
    let mut dragging_clip=use_signal(||None::<TimelineClipDrag>);
    use_effect(move || {
        let owner=session.read().as_ref().map(|active|format!("{}:{:?}",active.output_path,active.native_session_id())).unwrap_or_default();
        if *feedback_owner.peek()!=owner {
            feedback_owner.set(owner);
            narration_feedback.notice.set(String::new());
            narration_feedback.reveal.set(None);
            dragging_clip.set(None);
        }
    });
    let mut element_settings_open = use_signal(|| false);
    let element_text_busy = use_signal(|| false);
    let element_menu = use_signal(|| None::<(String, f64, f64)>);
    let element_settings_clip=use_signal(String::new);
    use_context_provider(move || element_editor::ElementActionContext {
        menu:element_menu,
        settings_clip:element_settings_clip,
        settings_open:element_settings_open, text_busy:element_text_busy,
    });
    let mut export_launch = use_signal(|| false);
    let edit_busy = use_signal(|| false);
    let preview_playing = use_signal(|| false);
    let preview_time = use_signal(|| 0.0f64);
    let mut can_undo = use_signal(|| false);
    let mut can_redo = use_signal(|| false);
    let mut editor_notice = use_signal(|| None::<String>);
    let starts_empty=session.peek().as_ref().is_some_and(|active|!active.project.has_timeline_content());
    let mut tools_panel_open = use_signal(move || starts_empty);
    let active_tool = use_signal(move ||if starts_empty {String::from("media")}else{String::new()});
    let video_adjustment_draft = use_signal(|| None::<kelios_project::VideoAdjustments>);
    let mut scoped_adjustment_draft=use_signal(||None::<editor_video_adjustments::ScopedAdjustmentDraft>);
    use_context_provider(||editor_video_adjustments::ScopedAdjustmentPreview {draft:scoped_adjustment_draft});
    let clip_enhance_target=editor_video_adjustments::use_clip_enhance(session);
    use_context_provider(||editor_playback::EditorPlaybackFeedback {error});
    let mut ai_panel_open = use_signal(|| false);
    let mut timeline_expanded=use_signal(||false);
    let mut transition_target=use_signal(String::new);
    let open_transition=use_callback(move |clip_id:String| {
        let transition=if timeline_expanded(){editor_playback::capture_editor_layout_transition("#editor-timeline")}else{None};
        transition_target.set(clip_id);
        selected_clip.set(String::new());
        let mut tool=active_tool;if tool.peek().as_str()!="transitions" {tool.set("transitions".into());}
        tools_panel_open.set(true);ai_panel_open.set(false);timeline_expanded.set(false);
        editor_playback::animate_editor_layout_transition(transition);
        spawn(async move {next_animation_frame().await;next_animation_frame().await;
            let _=document::eval("document.getElementById('editor-transition-title')?.focus({preventScroll:true});");
        });
    });
    use_context_provider(||editor_transitions::TransitionActions {open:open_transition,target:transition_target});
    use_effect(move || {if timeline_expanded(){element_settings_open.set(false);}});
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
    let ai_batch_launch=ai_workflows::use_editor_workflows(session,error,edit_busy,can_undo,can_redo,selected_clip,
        active_tool,tools_panel_open,ai_panel_open,export_launch,voiceover_launch,caption_sync_open,preview_playing,preview_time);
    let magnetic_snapping=use_signal(||true);
    let select_timeline_clip=use_callback(move |id:String|selected_clip.set(id));
    timeline_selection::use_selection(selected_clip,session,edit_busy,error,can_undo,can_redo,
        preview_playing,magnetic_snapping,preview_time,select_timeline_clip);
    project_name::use_project_name_header(project_header,session,edit_busy,error,can_undo,can_redo,preview_playing,preview_time);
    let visual_draft=use_signal(||None::<element_editor::ElementVisualDraft>);
    let mut visual_owner=use_signal(String::new);
    use_context_provider(move ||element_editor::ElementVisualPreview{draft:visual_draft});
    use_effect(move || {
        let pending=editor_commands::editor_edits_pending() || edit_busy();
        let current=session.read();
        let draft=visual_draft.read().clone();
        let owner=current.as_ref().map(|s|format!("{}:{:?}",s.output_path,s.native_session_id())).unwrap_or_default();
        if *visual_owner.peek()!=owner {visual_owner.set(owner);if draft.is_some(){let mut state=visual_draft;state.set(None);}return;}
        if let Some(draft)=draft {
            let exists=current.as_ref().is_some_and(|s|s.project.tracks.iter().flat_map(|t|&t.clips).any(|c|c.id==draft.clip_id));
            if !exists || (draft.committing && !pending) {let mut state=visual_draft;state.set(None);}
        }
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
                        // Reset adjustment drafts only when the actual project
                        // identity changes, not on background timeline edits.
                        let name_changed = editor_name_identity_changed(session.read().as_ref(), &next);
                        if name_changed {
                            transition_target.set(String::new());
                            timeline_expanded.set(false);
                            let mut draft = video_adjustment_draft;
                            draft.set(None);
                            scoped_adjustment_draft.set(None);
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

    rsx! {
        main { class: if timeline_expanded(){"editor-window timeline-focused"}else{"editor-window"},
            div { class: "editor-main",
                if let Some(active) = session.read().as_ref() {
                    div { class: format!("editor-workspace{}{}",if tools_panel_open(){" tools-open"}else{""},if ai_panel_open(){" ai-open"}else{""}),
                        div {class:"editor-background",inert:editor_panel_inert(!timeline_expanded()),aria_hidden:timeline_expanded(),
                            editor_tools_panel::EditorToolRail {active_tool,open:tools_panel_open,ai_open:ai_panel_open,on_back:move |_|{spawn(async move {editor_commands::flush_editor_edits().await;open_projects_from_header.call(());});},
                                button {r#type:"button",class:if ai_panel_open() {"editor-rail-action active"}else{"editor-rail-action"},
                                    title:"AI assistant",aria_label:"AI assistant",aria_pressed:ai_panel_open(),
                                    onclick:move |_|{tools_panel_open.set(false);ai_panel_open.set(!ai_panel_open());},
                                    lucide_dioxus::Sparkles {size:19,stroke_width:2} span {"AI"}
                                }
                                button {r#type:"button",class:"editor-rail-action editor-rail-export",title:"Export video",aria_label:"Export video",
                                    disabled:!active.project.has_timeline_content(),onclick:move |_|export_launch.set(true),
                                    lucide_dioxus::Download {size:18,stroke_width:2} span {"Export"}
                                }
                            }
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
                            div {
                                class: if ai_panel_open() { "editor-panel-slot editor-panel-slot-assistant" } else { "editor-panel-slot editor-panel-slot-assistant collapsed" },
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
                            EditorPreview {
                                key: if ai_comparison.read().is_some() {"proposal-preview"}else{"committed-preview"},
                                video_adjustments: ai_comparison.read().as_ref().map_or_else(||video_adjustment_draft().unwrap_or(active.project.video_adjustments),|c|c.project.video_adjustments),
                                error,
                                session: preview_session,
                                project: ai_comparison.read().as_ref().map_or_else(||{
                                    let mut project=active.project.clone();if let Some(draft)=scoped_adjustment_draft(){let _=project.replace_scoped_video_adjustments(&draft.scope,draft.settings);}project
                                },|c|c.project.clone()),
                                selected_clip: if ai_comparison.read().is_some() {String::new()}else{selected_clip()},
                                asset_paths: ai_comparison.read().as_ref().map_or_else(||active.asset_paths.clone(),|c|c.asset_paths.clone()),
                                playing: if ai_comparison.read().is_some(){ai_comparison_playing}else{preview_playing},
                                playhead_seconds: if ai_comparison.read().is_some(){ai_comparison_time}else{preview_time},
                                read_only: ai_comparison.read().is_some(),
                                on_clear_selection: move |_| {if ai_comparison.read().is_none(){selected_clip.set(String::new());}},
                                on_select_clip: move |clip_id| selected_clip.set(clip_id),
                                on_edit_element: move |clip_id: String| {
                                    selected_clip.set(clip_id.clone());
                                    element_editor::request_element_settings(clip_id);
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
                        automatic_captions::AutomaticCaptions {key:format!("word-sync-{}",active.native_session_id().unwrap_or_default()),
                            session,can_undo,can_redo,sync_words:true,launch:caption_sync_open}
                        TimelineView {
                            timeline_expanded,
                            dragging_clip,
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
                        batch_export::BatchExport {paths:vec![active.output_path.clone()],disabled:edit_busy(),launch:ai_batch_launch,hide_trigger:true}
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
                editor_video_adjustments::ClipEnhanceHost {target:clip_enhance_target,session,busy:edit_busy,error,can_undo,can_redo}
                if session.read().is_some() {
                    EditorExportControl {key:"{active_output_path}",project_path:active_output_path.clone(),has_content:session.read().as_ref().is_some_and(|active|active.project.has_timeline_content()),launch:export_launch}
                }
                if let Some(message) = editor_notice() {
                    AlertModal {
                        title: String::from("Project recovered"),
                        message,
                        on_close: move |_| editor_notice.set(None)
                    }
                }
            }
            // Keep notifications outside workspace/timeline stacking contexts.
            narration_creator::VoicePackInstallationNotice {}
            if !error.read().is_empty() {
                ErrorToast { message: error(), on_close: move |_| error.set(String::new()) }
            } else if !(narration_feedback.notice)().is_empty() {
                AppToast {title:voiceover_notice_title(&(narration_feedback.notice)()),closing:notice_closing(),on_close:move |_|narration_feedback.notice.set(String::new()),
                    p {class:"editor-error-toast-message","{narration_feedback.notice}"}
                }
            }
        }
    }
}
