use super::*;

#[derive(Clone, PartialEq)]
pub(in crate::app) struct ClipEnhanceTarget {
    path: String,
    session: Option<String>,
    clip: String,
    filters: bool,
}

#[derive(Clone, Copy)]
pub(in crate::app) struct ClipEnhanceActions {
    pub open: EventHandler<String>,
    pub open_filters: EventHandler<String>,
}

fn valid_target(target: &ClipEnhanceTarget, session: &EditorSessionInfo) -> bool {
    target.path == session.output_path
        && target.session == session.native_session_id()
        && enhance_scope(&session.project, Some(&target.clip)).is_some()
}

pub(in crate::app) fn use_clip_enhance(
    session: Signal<Option<EditorSessionInfo>>,
) -> Signal<Option<ClipEnhanceTarget>> {
    let mut target = use_signal(|| None::<ClipEnhanceTarget>);
    let open_target = use_callback(move |(clip,filters): (String,bool)| {
        let next = {
            let active = session.peek();
            let Some(active) = active.as_ref() else {
                return;
            };
            if enhance_scope(&active.project, Some(&clip)).is_none() {
                return;
            }
            ClipEnhanceTarget {
                path: active.output_path.clone(),
                session: active.native_session_id(),
                clip,
                filters,
            }
        };
        target.set(Some(next.clone()));
        spawn(async move {
            next_animation_frame().await;
            if target.peek().as_ref() == Some(&next) {
                focus_without_scroll(if next.filters {"editor-clip-filters-dialog"}else{"editor-clip-enhance-dialog"});
            }
        });
    });
    let open=use_callback(move |clip:String|open_target.call((clip,false)));
    let open_filters=use_callback(move |clip:String|open_target.call((clip,true)));
    use_context_provider(|| ClipEnhanceActions { open,open_filters });
    use_effect(move || {
        let active = session.read();
        let current = target.read().clone();
        if current.as_ref().is_some_and(|target| {
            active
                .as_ref()
                .is_none_or(|active| !valid_target(target, active))
        }) {
            target.set(None);
        }
    });
    target
}

fn focus_without_scroll(id: &str) {
    let _ = document::eval(&format!(
        "document.getElementById({})?.focus({{preventScroll:true}});",
        serde_json::to_string(id).unwrap()
    ));
}

#[component]
pub(in crate::app) fn ClipEnhanceHost(
    mut target: Signal<Option<ClipEnhanceTarget>>,
    session: Signal<Option<EditorSessionInfo>>,
    busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
) -> Element {
    let draft = use_signal(|| None::<VideoAdjustments>);
    let current = target.read().clone().filter(|target| {
        session
            .read()
            .as_ref()
            .is_some_and(|active| valid_target(target, active))
    });
    rsx! { if let Some(current)=current {
        AppDialog {
            key:"{current.path}:{current.session:?}:{current.clip}:{current.filters}",
            id:if current.filters {"editor-clip-filters-dialog"}else{"editor-clip-enhance-dialog"},title:if current.filters {"Clip filters"}else{"Enhance clip"},floating:true,close_disabled:false,
            on_close:{let expected=current.clone();move |_| {
                let expected=expected.clone();
                spawn(async move {
                    // Finish an already-committed slider edit before clearing
                    // its live preview. A delayed close cannot close a new clip.
                    editor_commands::flush_editor_edits().await;
                    if target.peek().as_ref()!=Some(&expected){return;}
                    let id=editor_timeline_support::timeline_clip_element_id(&expected.clip);
                    target.set(None);
                    next_animation_frame().await;
                    if target.peek().is_none(){focus_without_scroll(&id);}
                });
            }},
            div {class:"element-settings-body clip-enhance-body",
                if current.filters {
                    FilterPanel {session,busy,error,can_undo,can_redo,clip_id:Some(current.clip.clone())}
                } else {
                    VideoAdjustmentPanel {session,draft,busy,error,can_undo,can_redo,clip_id:Some(current.clip.clone())}
                }
            }
        }
    }}
}

#[cfg(test)]
mod tests {
    use super::*;
    fn floating_fixture() -> Element {
        fixture(false)
    }
    fn filters_fixture()->Element {fixture(true)}
    fn fixture(filters:bool)->Element {
        let mut project = ProjectManifest::new("enhance", 4.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        let session = use_signal(|| {
            Some(EditorSessionInfo {
                output_path: "project".into(),
                edit_revision: None,
                project,
                asset_paths: vec![],
                source_aspect_ratio: None,
                recovery_notice: None,
            })
        });
        let target = use_signal(|| {
            Some(ClipEnhanceTarget {
                path: "project".into(),
                session: None,
                clip: "clip-screen".into(),
                filters,
            })
        });
        let busy = use_signal(|| false);
        let error = use_signal(String::new);
        let can_undo = use_signal(|| false);
        let can_redo = use_signal(|| false);
        rsx! {ClipEnhanceHost {target,session,busy,error,can_undo,can_redo}}
    }

    #[test]
    fn clip_filters_share_the_non_modal_owner_bound_host() {
        use dioxus::dioxus_core::{AttributeValue,Mutation,VirtualDom};
        let mut dom=VirtualDom::new(filters_fixture);
        let mutations=dom.rebuild_to_vec();
        assert!(mutations.edits.iter().any(|edit|matches!(edit,
            Mutation::SetAttribute {name:"id",value:AttributeValue::Text(id),..} if *id=="editor-clip-filters-dialog")));
        assert!(mutations.edits.iter().any(|edit|matches!(edit,
            Mutation::SetAttribute {name:"open",value:AttributeValue::Bool(true),..})));
        assert_eq!(mutations.edits.iter().filter(|edit|matches!(edit,
            Mutation::SetAttribute {name:"id",value:AttributeValue::Text(id),..} if id.starts_with("editor-filter-sample-clip-"))).count(),70);
    }
    #[test]
    fn clip_enhance_is_non_modal_and_renders_all_adjustments() {
        use dioxus::dioxus_core::{AttributeValue, Mutation, VirtualDom};
        let mut dom = VirtualDom::new(floating_fixture);
        let mutations = dom.rebuild_to_vec();
        assert!(mutations.edits.iter().any(|edit| matches!(
            edit,
            Mutation::SetAttribute {
                name: "open",
                value: AttributeValue::Bool(true),
                ..
            }
        )));
        assert_eq!(
            mutations
                .edits
                .iter()
                .filter(|edit| matches!(edit,
            Mutation::NewEventListener {name,..} if name=="input"))
                .count(),
            VideoAdjustmentProperty::ALL.len()
        );
    }
    #[test]
    fn floating_inspector_is_bound_to_its_original_project_and_clip() {
        let mut project = ProjectManifest::new("enhance", 4.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        let mut session = EditorSessionInfo {
            output_path: "project".into(),
            edit_revision: None,
            project,
            asset_paths: vec![],
            source_aspect_ratio: None,
            recovery_notice: None,
        };
        let target = ClipEnhanceTarget {
            path: session.output_path.clone(),
            session: session.native_session_id(),
            clip: "clip-screen".into(),
            filters: false,
        };
        assert!(valid_target(&target, &session));
        session.output_path = "other-project".into();
        assert!(!valid_target(&target, &session));
        session.output_path = target.path.clone();
        session
            .project
            .apply_edit(EditOperation::DeleteClip {
                clip_id: target.clip.clone(),
            })
            .unwrap();
        assert!(!valid_target(&target, &session));
    }
}
