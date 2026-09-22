use super::*;

#[component]
pub(super) fn WindowChrome(maximizable: bool) -> Element {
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
