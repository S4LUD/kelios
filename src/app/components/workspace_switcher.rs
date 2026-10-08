use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum WorkspaceTransition {
    Idle,
    Leaving,
    Entering,
}

impl WorkspaceTransition {
    pub(super) fn class_name(self) -> &'static str {
        match self {
            Self::Idle => "",
            Self::Leaving => "is-leaving",
            Self::Entering => "is-entering",
        }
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
                workspace.set(String::from(destination));
                if !reduced_motion {
                    transition.set(WorkspaceTransition::Entering);
                    next_animation_frame().await;
                    next_animation_frame().await;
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
