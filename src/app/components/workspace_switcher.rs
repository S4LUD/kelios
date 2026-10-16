use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum WorkspaceTransition {
    Idle,
    Leaving,
    Entering,
    OpeningEditor,
    PreparingEditor,
    RevealingEditor,
}

impl WorkspaceTransition {
    // HTML treats inert="false" as enabled. Remove the attribute when idle.
    pub(super) fn inert_attribute(self) -> Option<&'static str> {
        matches!(self, Self::OpeningEditor | Self::PreparingEditor | Self::RevealingEditor).then_some("")
    }

    pub(super) fn class_name(self) -> &'static str {
        match self {
            Self::Idle => "",
            Self::Leaving => "is-leaving",
            Self::Entering => "is-entering",
            Self::OpeningEditor => "is-opening-editor",
            Self::PreparingEditor => "is-preparing-editor",
            Self::RevealingEditor => "is-revealing-editor",
        }
    }
}

// This shell uses the editor's actual layout classes, so its rail, preview
// region and timeline reserve the same space as the components replacing it.
#[component]
pub(super) fn EditorOpeningShell(revealing: bool) -> Element {
    rsx! {
        div { class: if revealing {"editor-opening-shell is-revealing"} else {"editor-opening-shell"},
            role: "status", aria_live: "polite", aria_busy: true,
            span { class: "editor-opening-announcement", "Opening project…" }
            div { class: "editor-window", aria_hidden: true,
                div { class: "editor-main",
                    div { class: "editor-workspace",
                        editor_tools_panel::EditorToolRailSkeleton {}
                        div { class: "editor-upper-workspace",
                            div { class: "editor-opening-preview", KeliosLogo {} span { "Opening project…" } }
                        }
                        div { class: "editor-timeline editor-opening-timeline",
                            div { class: "editor-opening-toolbar", span {} span {} span {} }
                            div { class: "editor-opening-tracks", for _ in 0..3 { span {} } }
                        }
                    }
                }
            }
        }
    }
}

// Poll both jobs together: media preparation must not wait for native sizing,
// nor may a fast decoder mount the editor into the compact Projects rectangle.
async fn prepare_editor_in_parallel<A: std::future::Future, B: std::future::Future>(a: A, b: B) -> (A::Output, B::Output) {
    let mut a = std::pin::pin!(a);
    let mut b = std::pin::pin!(b);
    let (mut left, mut right) = (None, None);
    std::future::poll_fn(move |cx| {
        if left.is_none() { if let std::task::Poll::Ready(value) = a.as_mut().poll(cx) { left = Some(value); } }
        if right.is_none() { if let std::task::Poll::Ready(value) = b.as_mut().poll(cx) { right = Some(value); } }
        if left.is_some() && right.is_some() {
            std::task::Poll::Ready((left.take().unwrap(), right.take().unwrap()))
        } else { std::task::Poll::Pending }
    }).await
}

pub(super) fn open_project_in_editor(
    path: String,
    mut workspace: Signal<String>,
    mut error: Signal<String>,
    mut transition: Signal<WorkspaceTransition>,
    mut initial_session: Signal<Option<EditorSessionInfo>>,
) {
    if transition() != WorkspaceTransition::Idle { return; }
    transition.set(WorkspaceTransition::OpeningEditor);
    // Unmount Projects immediately; the visible shell does not depend on data.
    workspace.set("editor-opening".into());
    error.set(String::new());
    spawn_workspace_transition(workspace, async move {
        // Paint the shell before requesting a native bounds change.
        next_animation_frame().await;
        next_animation_frame().await;
        let reduced_motion = prefers_reduced_motion();
        let (loaded, sized) = prepare_editor_in_parallel(
            load_editor_recording(path),
            configure_workspace(true, "editor-direct", reduced_motion),
        ).await;
        let result = sized.and(loaded);
        match result {
            Ok(session) => {
                wait_for_editor_window().await;
                initial_session.set(Some(session));
                transition.set(WorkspaceTransition::PreparingEditor);
                workspace.set("editor-direct".into());
                wait_for_editor_presentation().await;
                if !reduced_motion {
                    transition.set(WorkspaceTransition::RevealingEditor);
                    next_animation_frame().await;
                    sleep_ms(220).await;
                }
            }
            Err(message) => {
                // Reconcile native bounds even when loading or maximizing failed.
                let restore = configure_workspace(false, "projects", reduced_motion).await;
                workspace.set("projects".into());
                error.set(match restore {
                    Ok(()) => message,
                    Err(restore) => format!("{message} Could not restore the Projects window: {restore}"),
                });
            }
        }
        transition.set(WorkspaceTransition::Idle);
    });
}

async fn configure_workspace(editor: bool, destination: &str, reduced_motion: bool) -> Result<(), String> {
    let args = serde_wasm_bindgen::to_value(&workspace_window_args(editor, destination, reduced_motion)).unwrap();
    match serde_wasm_bindgen::from_value::<Ack>(invoke("set_main_workspace", args).await) {
        Ok(response) if response.ok => Ok(()),
        Ok(response) => Err(response.error.unwrap_or_else(|| "Could not switch workspace.".into())),
        Err(_) => Err("Unexpected workspace response.".into()),
    }
}

async fn wait_for_editor_window() {
    let started = js_sys::Date::now();
    let mut gate = EditorOpeningGate::default();
    loop {
        next_animation_frame().await;
        let snapshot = web_sys::window().and_then(|w| w.document()).and_then(|d| d.document_element()).map(|root| {
            let bounds = root.get_bounding_client_rect();
            let maximized = root.get_attribute("data-window-maximized");
            (bounds.width() > 0.0 && bounds.height() > 0.0 && maximized.as_deref() == Some("true"),
                format!("{}:{}:{maximized:?}", bounds.width(), bounds.height()))
        }).unwrap_or_default();
        if gate.observe(js_sys::Date::now() - started, snapshot.0, snapshot.1) { break; }
    }
}

#[component]
pub(super) fn WorkspaceSwitcher(
    workspace: Signal<String>,
    error: Signal<String>,
    transition: Signal<WorkspaceTransition>,
    disabled: bool,
) -> Element {
    let current = workspace.read().clone();
    if current != "recorder" && current != "projects" {
        return rsx! {};
    }
    rsx! {
        nav { class: format!("workspace-switcher app-segmented-switch {}", transition().class_name()), aria_label: "Main workspace",
            WorkspaceButton {
                label: "Recorder",
                active: current == "recorder",
                disabled: disabled || transition() != WorkspaceTransition::Idle,
                onclick: move |_| transition_main_workspace(false, "recorder", workspace, error, transition)
            }
            WorkspaceButton {
                label: "Projects",
                active: current == "projects",
                disabled: disabled || transition() != WorkspaceTransition::Idle,
                onclick: move |_| transition_main_workspace(false, "projects", workspace, error, transition)
            }
        }
    }
}

#[component]
fn WorkspaceButton(
    label: &'static str,
    active: bool,
    disabled: bool,
    onclick: EventHandler<MouseEvent>,
) -> Element {
    rsx! {
        button {
            class: if active { "active" } else { "" },
            aria_current: active.then_some("page"),
            disabled,
            onclick: move |event| {
                if !active {
                    onclick.call(event);
                }
            },
            "{label}"
        }
    }
}

pub(super) fn transition_main_workspace(
    editor_sized: bool,
    destination: &'static str,
    workspace: Signal<String>,
    error: Signal<String>,
    transition: Signal<WorkspaceTransition>,
) {
    transition_main_workspace_after(
        editor_sized,
        destination,
        workspace,
        error,
        transition,
        || {},
    );
}

pub(super) fn transition_main_workspace_after(
    editor_sized: bool,
    destination: &'static str,
    mut workspace: Signal<String>,
    mut error: Signal<String>,
    mut transition: Signal<WorkspaceTransition>,
    on_entered: impl FnOnce() + 'static,
) {
    if transition() != WorkspaceTransition::Idle {
        return;
    }
    // Reserve synchronously so two clicks before the task is polled cannot
    // start overlapping native resize/navigation operations.
    transition.set(WorkspaceTransition::Leaving);
    spawn_workspace_transition(workspace, async move {
        let reduced_motion = prefers_reduced_motion();
        if !reduced_motion {
            next_animation_frame().await;
            sleep_ms(120).await;
        }
        let args = serde_wasm_bindgen::to_value(&workspace_window_args(
            editor_sized,
            destination,
            reduced_motion,
        ))
        .unwrap();
        match serde_wasm_bindgen::from_value::<Ack>(invoke("set_main_workspace", args).await) {
            Ok(response) if response.ok => {
                error.set(String::new());
                if editor_sized&&destination.starts_with("editor") {
                    // Native maximize acknowledges before WebView layout and
                    // decoder presentation have settled. Mount behind a cover,
                    // then reveal once instead of exposing intermediate sizes.
                    transition.set(WorkspaceTransition::PreparingEditor);
                    workspace.set(String::from(destination));
                    wait_for_editor_presentation().await;
                    if !reduced_motion {
                        transition.set(WorkspaceTransition::RevealingEditor);
                        next_animation_frame().await;
                        sleep_ms(220).await;
                    }
                } else {
                    workspace.set(String::from(destination));
                if !reduced_motion {
                    transition.set(WorkspaceTransition::Entering);
                    next_animation_frame().await;
                    next_animation_frame().await;
                }
                }
                transition.set(WorkspaceTransition::Idle);
                on_entered();
            }
            Ok(response) => {
                transition.set(WorkspaceTransition::Idle);
                error.set(
                    response
                        .error
                        .unwrap_or_else(|| String::from("Could not switch workspace.")),
                );
            }
            Err(_) => {
                transition.set(WorkspaceTransition::Idle);
                error.set(String::from("Unexpected workspace response."));
            }
        }
    });
}

#[derive(Default)]
struct EditorOpeningGate {signature:Option<String>,stable_since:f64}
impl EditorOpeningGate {
    fn observe(&mut self,elapsed:f64,ready:bool,signature:String)->bool {
        if !ready||self.signature.as_ref()!=Some(&signature){self.stable_since=elapsed;self.signature=Some(signature);}
        // A bounded fallback must expose errors/slow media, never strand the UI.
        elapsed>=2_000.0 || (ready&&elapsed>=120.0&&elapsed-self.stable_since>=80.0)
    }
}

async fn wait_for_editor_presentation(){
    let started=js_sys::Date::now();let mut gate=EditorOpeningGate::default();
    loop {
        next_animation_frame().await;
        super::editor_playback::position_editor_camera_overlay();
        let (ready,signature)=editor_opening_snapshot();
        if gate.observe(js_sys::Date::now()-started,ready,signature){return;}
    }
}

fn editor_opening_snapshot()->(bool,String){
    let Some(document)=web_sys::window().and_then(|window|window.document())else{return(false,String::new());};
    let Some(root)=document.get_element_by_id("editor-video-preview")else{return(false,String::new());};
    let Some(content)=document.get_element_by_id("editor-preview-content")else{return(false,String::new());};
    let bounds=content.get_bounding_client_rect();let root_bounds=root.get_bounding_client_rect();
    let maximized=document.document_element().and_then(|html|html.get_attribute("data-window-maximized"));
    let mut ready=bounds.width()>0.0&&bounds.height()>0.0&&maximized.as_deref()!=Some("false");
    let mut decoded_size=(0,0);
    if let Some(video)=super::editor_playback::editor_preview_media(){
        ready&=video.ready_state()>=2&&!video.seeking();
        if let Some(video)=video.dyn_ref::<web_sys::HtmlVideoElement>(){decoded_size=(video.video_width(),video.video_height());ready&=decoded_size.0>0&&decoded_size.1>0;}
    }else if let Ok(Some(image))=content.query_selector("img.editor-preview-media"){
        if let Some(image)=image.dyn_ref::<web_sys::HtmlImageElement>(){decoded_size=(image.natural_width(),image.natural_height());ready&=image.complete()&&decoded_size.0>0;}
    }
    if content.get_attribute("class").is_some_and(|classes|classes.split_whitespace().any(|class|class=="editor-filter-preview-requested")){
        ready&=document.get_element_by_id("editor-preview-adjusted-frame").and_then(|canvas|canvas.dyn_into::<web_sys::HtmlCanvasElement>().ok()).is_some_and(|canvas|canvas.width()>0&&canvas.style().get_property_value("display").ok().as_deref()==Some("block"));
    }
    (ready,format!("{:.2}:{:.2}:{:.2}:{:.2}:{:.2}:{:.2}:{decoded_size:?}:{maximized:?}",root_bounds.width(),root_bounds.height(),bounds.x(),bounds.y(),bounds.width(),bounds.height()))
}

fn spawn_workspace_transition(
    workspace: Signal<String>,
    task: impl std::future::Future<Output = ()> + 'static,
) {
    // A child (such as ProjectsScreen) disappears during navigation. Its task
    // must survive that change, but must NOT outlive the App-owned signals.
    // spawn_forever uses ScopeId::ROOT, which is above App's actual scope.
    dioxus::dioxus_core::Runtime::current().in_scope(workspace.origin_scope(), || {
        // Use the scope-aware wrapper: it also registers cancellation on
        // unmount, unlike the lower-level Runtime::spawn API.
        spawn(task);
    });
}

fn workspace_window_args(
    editor_sized: bool,
    destination: &str,
    reduced_motion: bool,
) -> WorkspaceArgs {
    WorkspaceArgs {
        editor: editor_sized && destination.starts_with("editor"),
        reduced_motion,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dioxus::dioxus_core::{AttributeValue, Mutation, Mutations, VirtualDom};

    #[test]
    fn opening_shell_mounts_without_editor_context_or_interactive_controls() {
        fn shell() -> Element { rsx! { EditorOpeningShell { revealing: false } } }
        let mut dom = VirtualDom::new(shell);
        let mut mutations = Mutations::default();
        dom.rebuild(&mut mutations);
        assert!(!mutations.edits.iter().any(|edit| matches!(edit, Mutation::NewEventListener { .. })),
            "Placeholders must not expose actions before the editor is ready");
        assert!(mutations.edits.iter().any(|edit| matches!(edit,
            Mutation::SetAttribute { name: "class", value: AttributeValue::Text(value), .. }
                if value == "editor-opening-shell")));
    }

    #[test]
    fn project_and_window_prepare_concurrently_without_repolling_completed_work() {
        use std::future::Future;
        let left_polls = Cell::new(0);
        let right_polls = Cell::new(0);
        let finish = Cell::new(false);
        let left = std::future::poll_fn(|_| {
            left_polls.set(left_polls.get() + 1);
            Poll::Ready(Ok::<_, String>("session"))
        });
        let right = std::future::poll_fn(|_| {
            right_polls.set(right_polls.get() + 1);
            if finish.get() { Poll::Ready(Err::<(), _>("window error")) } else { Poll::Pending }
        });
        let mut joined = std::pin::pin!(prepare_editor_in_parallel(left, right));
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(joined.as_mut().poll(&mut cx).is_pending());
        assert_eq!((left_polls.get(), right_polls.get()), (1, 1));
        finish.set(true);
        assert_eq!(joined.as_mut().poll(&mut cx), Poll::Ready((Ok("session"), Err("window error"))));
        assert_eq!((left_polls.get(), right_polls.get()), (1, 2));
    }

    fn interaction_fixture() -> Element {
        let state = consume_context::<Rc<RefCell<Option<Signal<WorkspaceTransition>>>>>();
        let transition = use_signal(|| WorkspaceTransition::Idle);
        *state.borrow_mut() = Some(transition);
        rsx! { div { inert: transition().inert_attribute(), button { "Open project" } } }
    }

    #[test]
    fn workspace_interaction_lock_is_removed_when_idle() {
        let state = Rc::new(RefCell::new(None::<Signal<WorkspaceTransition>>));
        let mut dom = VirtualDom::new(interaction_fixture);
        dom.provide_root_context(state.clone());
        let mut mutations = Mutations::default();
        dom.rebuild(&mut mutations);
        let assert_inert = |mutations: &Mutations, locked: bool| {
            let value = mutations.edits.iter().find_map(|edit| match edit {
                Mutation::SetAttribute { name: "inert", value, .. } => Some(value),
                _ => None,
            }).expect("Workspace must explicitly update inert");
            if locked {
                assert!(matches!(value, AttributeValue::Text(value) if value.is_empty()));
            } else {
                assert!(matches!(value, AttributeValue::None), "Idle must remove inert, not serialize false: {value:?}");
            }
        };
        assert_inert(&mutations, false);
        let mut transition = state.borrow().unwrap();
        for next in [WorkspaceTransition::OpeningEditor, WorkspaceTransition::PreparingEditor, WorkspaceTransition::RevealingEditor, WorkspaceTransition::Idle] {
            dom.in_runtime(|| transition.set(next));
            dom.process_events();
            mutations = Mutations::default();
            dom.render_immediate(&mut mutations);
            // Preparing and revealing intentionally share the same attribute value.
            if matches!(next, WorkspaceTransition::OpeningEditor | WorkspaceTransition::Idle) {
                assert_inert(&mutations, next != WorkspaceTransition::Idle);
            }
        }
    }

    #[test]
    fn editor_opening_requires_a_ready_and_settled_layout() {
        let mut gate=EditorOpeningGate::default();
        assert!(!gate.observe(0.0,true,"compact".into()));
        assert!(!gate.observe(80.0,true,"maximized".into()));
        assert!(!gate.observe(120.0,true,"maximized".into()));
        assert!(gate.observe(160.0,true,"maximized".into()));
    }

    #[test]
    fn decoder_wait_resets_stability_but_cannot_hide_the_editor_forever() {
        let mut gate=EditorOpeningGate::default();
        assert!(!gate.observe(0.0,false,"layout".into()));
        assert!(!gate.observe(100.0,false,"layout".into()));
        assert!(!gate.observe(120.0,true,"layout".into()));
        assert!(gate.observe(180.0,true,"layout".into()));
        let mut stalled=EditorOpeningGate::default();
        assert!(!stalled.observe(1_999.0,false,String::new()));
        assert!(stalled.observe(2_000.0,false,String::new()));
    }

    #[test]
    fn editor_preparation_and_reveal_have_distinct_states() {
        assert_eq!(WorkspaceTransition::PreparingEditor.class_name(),"is-preparing-editor");
        assert_eq!(WorkspaceTransition::RevealingEditor.class_name(),"is-revealing-editor");
    }

    #[test]
    fn editor_maximizes_but_projects_and_recorder_do_not() {
        for (destination, expanded, maximized) in [
            ("editor-direct", true, true),
            ("editor", true, true),
            ("projects", false, false),
            ("recorder", false, false),
        ] {
            let args = workspace_window_args(expanded, destination, true);
            let encoded = serde_json::to_value(args).unwrap();
            assert_eq!(encoded["editor"], maximized);
            assert_eq!(encoded["reduced_motion"], true);
        }
    }
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
        task::Poll,
    };

    #[derive(Default)]
    struct Lifecycle {
        owner_visible: RefCell<Option<Signal<bool>>>,
        owner_scope: Cell<Option<dioxus::dioxus_core::ScopeId>>,
        task_scope: Cell<Option<dioxus::dioxus_core::ScopeId>>,
        finish: Cell<bool>,
        completed: Cell<bool>,
        dropped: Cell<bool>,
        child_removed: Cell<bool>,
        task_waker: RefCell<Option<std::task::Waker>>,
        final_transition: Cell<Option<WorkspaceTransition>>,
    }

    struct DropProbe(Rc<Lifecycle>);
    impl Drop for DropProbe {
        fn drop(&mut self) {
            self.0.dropped.set(true);
        }
    }

    fn harness() -> Element {
        let lifecycle = consume_context::<Rc<Lifecycle>>();
        let visible = use_signal(|| true);
        *lifecycle.owner_visible.borrow_mut() = Some(visible);
        rsx! { if visible() { Owner {} } }
    }

    #[component]
    fn Owner() -> Element {
        let workspace = use_signal(|| String::from("projects"));
        let child_visible = use_signal(|| true);
        let transition = use_signal(|| WorkspaceTransition::Leaving);
        let lifecycle = consume_context::<Rc<Lifecycle>>();
        lifecycle.owner_scope.set(Some(workspace.origin_scope()));
        rsx! { if child_visible() { OutgoingScreen { workspace, child_visible, transition } } }
    }

    #[component]
    fn OutgoingScreen(
        mut workspace: Signal<String>,
        mut child_visible: Signal<bool>,
        mut transition: Signal<WorkspaceTransition>,
    ) -> Element {
        let lifecycle = consume_context::<Rc<Lifecycle>>();
        let on_drop = lifecycle.clone();
        use_drop(move || on_drop.child_removed.set(true));
        use_hook(move || {
            spawn_workspace_transition(workspace, async move {
                let _probe = DropProbe(lifecycle.clone());
                child_visible.set(false);
                transition.set(WorkspaceTransition::Entering);
                std::future::poll_fn(move |cx| {
                    lifecycle
                        .task_scope
                        .set(Some(dioxus::dioxus_core::current_scope_id()));
                    if lifecycle.finish.get() {
                        workspace.set(String::from("editor-direct"));
                        transition.set(WorkspaceTransition::Idle);
                        lifecycle.final_transition.set(Some(transition()));
                        lifecycle.completed.set(true);
                        Poll::Ready(())
                    } else {
                        *lifecycle.task_waker.borrow_mut() = Some(cx.waker().clone());
                        Poll::Pending
                    }
                })
                .await;
            });
        });
        rsx! { div { "Outgoing screen" } }
    }

    #[test]
    fn transition_task_uses_state_owner_and_survives_outgoing_screen_removal() {
        let lifecycle = Rc::new(Lifecycle::default());
        let mut dom = dioxus::dioxus_core::VirtualDom::new(harness);
        dom.provide_root_context(lifecycle.clone());
        dom.rebuild_in_place();
        dom.process_events();
        dom.render_immediate(&mut dioxus::dioxus_core::NoOpMutations);
        assert_eq!(lifecycle.task_scope.get(), lifecycle.owner_scope.get());
        assert!(lifecycle.child_removed.get());
        assert!(
            !lifecycle.dropped.get(),
            "Removing the child must not cancel navigation"
        );
        lifecycle.finish.set(true);
        lifecycle
            .task_waker
            .borrow()
            .as_ref()
            .unwrap()
            .wake_by_ref();
        dom.process_events();
        dom.render_immediate(&mut dioxus::dioxus_core::NoOpMutations);
        assert!(lifecycle.completed.get());
        assert!(
            lifecycle.final_transition.get() == Some(WorkspaceTransition::Idle),
            "Removing the toast/outgoing screen must not leave content hidden"
        );
        assert!(lifecycle.dropped.get());
    }

    #[test]
    fn removing_state_owner_cancels_transition_task() {
        let lifecycle = Rc::new(Lifecycle::default());
        let mut dom = dioxus::dioxus_core::VirtualDom::new(harness);
        dom.provide_root_context(lifecycle.clone());
        dom.rebuild_in_place();
        dom.process_events();
        let mut visible = lifecycle.owner_visible.borrow().unwrap();
        dom.runtime()
            .in_scope(visible.origin_scope(), || visible.set(false));
        dom.process_events();
        dom.render_immediate(&mut dioxus::dioxus_core::NoOpMutations);
        assert!(
            lifecycle.dropped.get(),
            "Task must not outlive its state owner"
        );
        assert!(!lifecycle.completed.get());
    }
}
