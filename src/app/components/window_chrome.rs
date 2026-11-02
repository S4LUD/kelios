use super::*;

pub(super) fn shows_project_name(workspace:&str)->bool {
    workspace.starts_with("editor")&&workspace!="editor-opening"
}

#[component]
pub(super) fn WindowChrome(maximizable: bool,#[props(default)] project:Option<project_name_editor::ProjectNameState>) -> Element {
    rsx! {
        header {
            class: "app-titlebar",
            "data-tauri-drag-region": true,
            ondoubleclick: move |_| {
                if maximizable {
                    invoke_window_action("toggle_main_window_maximized");
                }
            },
            div { class: "app-titlebar-brand", "data-tauri-drag-region": true,
                KeliosLogo {}
                span { "Kelios" }
            }
            if let Some(state)=project {
                project_name_editor::ProjectNameEditor {key:"{state.owner}",state}
            }
            div {
                class: "app-window-actions",
                onmousedown: move |event| event.stop_propagation(),
                ondoubleclick: move |event| event.stop_propagation(),
                button { aria_label: "Minimize", title: "Minimize", onclick: move |_| invoke_window_action("minimize_main_window"), Minus { size: 17, stroke_width: 2 } }
                if maximizable {
                    button {
                        class: "app-window-maximize",
                        aria_label: "Maximize or restore",
                        title: "Maximize or restore",
                        onclick: move |_| invoke_window_action("toggle_main_window_maximized"),
                        span { class: "app-window-maximize-icon", aria_hidden: "true",
                            Square { size: 14, stroke_width: 2 }
                        }
                        span { class: "app-window-restore-icon", aria_hidden: "true",
                            CopyIcon { size: 15, stroke_width: 2 }
                        }
                    }
                }
                button { class: "close", aria_label: "Close", title: "Close", onclick: move |_| invoke_window_action("close_main_window"), X { size: 17, stroke_width: 2 } }
            }
        }
    }
}

fn invoke_window_action(command: &'static str) {
    spawn(async move {
        let _ = invoke(command, JsValue::UNDEFINED).await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use dioxus::dioxus_core::{VirtualDom,Mutation,AttributeValue};
    fn fixture()->Element {
        let route=consume_context::<String>();
        let rename=use_callback(|_:project_name_editor::RenameRequest|{});
        let project=shows_project_name(&route).then(||project_name_editor::ProjectNameState {
            owner:"fixture".into(),name:"My recording".into(),busy:false,rename,edit_request:None,
        });
        rsx!{WindowChrome {maximizable:route.starts_with("editor"),project}}
    }
    #[test]
    fn filename_control_mounts_in_the_real_editor_direct_route() {
        for (route,visible) in [("editor",true),("editor-direct",true),("editor-opening",false),("projects",false),("recorder",false),("settings",false)] {
            let mut dom=VirtualDom::new(fixture);dom.provide_root_context(route.to_owned());
            let mutations=dom.rebuild_to_vec();
            let input=mutations.edits.iter().any(|edit|matches!(edit,
                Mutation::SetAttribute {name:"aria-label",value:AttributeValue::Text(value),..} if value=="Rename My recording"));
            assert_eq!(input,visible,"Project name visibility in {route}");
        }
    }
}
