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
        nav { class: "workspace-switcher app-segmented-switch", aria_label: "Main workspace",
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
                onclick: move |_| transition_main_workspace(true, "projects", workspace, error, transition)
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
    mut workspace: Signal<String>,
    mut error: Signal<String>,
    mut transition: Signal<WorkspaceTransition>,
) {
    if transition() != WorkspaceTransition::Idle {
        return;
    }
    dioxus::dioxus_core::spawn_forever(async move {
        let reduced_motion = prefers_reduced_motion();
        if !reduced_motion {
            transition.set(WorkspaceTransition::Leaving);
            next_animation_frame().await;
        }
        let args = serde_wasm_bindgen::to_value(&WorkspaceArgs {
            editor: editor_sized,
            reduced_motion,
        })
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

pub(super) fn transition_workspace_content(
    destination: &'static str,
    mut workspace: Signal<String>,
    mut transition: Signal<WorkspaceTransition>,
) {
    if transition() != WorkspaceTransition::Idle {
        return;
    }
    dioxus::dioxus_core::spawn_forever(async move {
        if prefers_reduced_motion() {
            workspace.set(String::from(destination));
            return;
        }
        transition.set(WorkspaceTransition::Leaving);
        next_animation_frame().await;
        sleep_ms(90).await;
        workspace.set(String::from(destination));
        transition.set(WorkspaceTransition::Entering);
        next_animation_frame().await;
        next_animation_frame().await;
        transition.set(WorkspaceTransition::Idle);
    });
}
