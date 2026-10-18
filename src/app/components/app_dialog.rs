use super::*;

/// Dialog chrome shared by modal workflows and non-blocking floating inspectors.
/// Feature owners retain their
/// open/cancel lifecycle and work state; this component owns presentation only.
#[component]
pub(super) fn AppDialog(
    id: String,
    title: String,
    close_disabled: bool,
    #[props(default)] floating: bool,
    on_close: EventHandler<()>,
    children: Element,
) -> Element {
    let heading_id = format!("{id}-heading");
    let mut position = use_signal(|| None::<(f64, f64)>);
    let mut drag = use_signal(|| None::<(i32, f64, f64, f64, f64)>);
    let mut closing=use_signal(||false);
    let request_close=use_callback(move |():()| {
        if close_disabled || closing() {return;}
        if !floating || prefers_reduced_motion() {on_close.call(());return;}
        closing.set(true);
        spawn(async move {
            sleep_ms(bubble_presence::BUBBLE_EXIT_MS).await;
            on_close.call(());
        });
    });
    let drag_id = id.clone();
    let move_id = id.clone();
    let release_id = id.clone();
    rsx! {
        dialog { id, class: if floating { if closing() {"app-dialog app-floating-dialog bubble-closing"} else {"app-dialog app-floating-dialog"} } else { "app-dialog" },
            inert:closing().then_some(""),
            open: floating,
            tabindex: "-1",
            style: position().map(|(x,y)| format!("left:clamp(12px,{x}px,calc(100vw - min(420px,100vw - 24px) - 12px));top:clamp(12px,{y}px,calc(100dvh - 64px));max-height:calc(100dvh - clamp(12px,{y}px,calc(100dvh - 64px)) - 12px);right:auto;")),
            aria_labelledby: heading_id.clone(),
            // Inspectors can be nested in selectable editor surfaces. Their
            // controls must not deselect clips or start gestures underneath.
            onclick: move |event| event.stop_propagation(),
            ondoubleclick: move |event| event.stop_propagation(),
            oncontextmenu: move |event| event.stop_propagation(),
            onpointerdown: move |event| event.stop_propagation(),
            onpointermove: move |event| event.stop_propagation(),
            onpointerup: move |event| event.stop_propagation(),
            onpointercancel: move |event| event.stop_propagation(),
            onkeydown: move |event| {
                event.stop_propagation();
                if floating && event.key() == Key::Escape && !close_disabled { event.prevent_default(); request_close.call(()); }
            },
            oncancel: move |event| { event.prevent_default(); request_close.call(()); },
            header { class: "app-dialog-heading",
                onpointerdown: move |event| {
                    if !floating || event.data().trigger_button() != Some(dioxus::html::input_data::MouseButton::Primary) { return; }
                    let Some(dialog) = web_sys::window().and_then(|w|w.document()).and_then(|d|d.get_element_by_id(&drag_id)) else {return;};
                    let rect = dialog.get_bounding_client_rect();
                    let (left,top)=dialog.dyn_ref::<web_sys::HtmlElement>()
                        .map(|element|(f64::from(element.offset_left()),f64::from(element.offset_top())))
                        .unwrap_or((rect.left(),rect.top()));
                    let point = event.data().client_coordinates();
                    if let Some(header) = dialog.first_element_child().and_then(|e|e.dyn_into::<web_sys::HtmlElement>().ok()) {
                        let _ = header.set_pointer_capture(event.data().pointer_id());
                    }
                    event.prevent_default();
                    drag.set(Some((event.data().pointer_id(),point.x,point.y,left,top)));
                },
                onpointermove: move |event| {
                    let Some((pointer,x,y,left,top)) = drag() else {return;};
                    if event.data().pointer_id() != pointer {return;}
                    let Some(window) = web_sys::window() else {return;};
                    let Some(dialog) = window.document().and_then(|d|d.get_element_by_id(&move_id)) else {return;};
                    let rect = dialog.get_bounding_client_rect();
                    let width = window.inner_width().ok().and_then(|v|v.as_f64()).unwrap_or(800.0);
                    let height = window.inner_height().ok().and_then(|v|v.as_f64()).unwrap_or(600.0);
                    let point = event.data().client_coordinates();
                    position.set(Some(((left+point.x-x).clamp(12.0,(width-rect.width()-12.0).max(12.0)),(top+point.y-y).clamp(12.0,(height-rect.height()-12.0).max(12.0)))));
                },
                onpointerup: move |event| {
                    if drag().is_some_and(|(pointer,..)|pointer==event.data().pointer_id()) {
                        drag.set(None);
                        if let Some(header) = web_sys::window().and_then(|w|w.document()).and_then(|d|d.get_element_by_id(&release_id)).and_then(|d|d.first_element_child()).and_then(|e|e.dyn_into::<web_sys::HtmlElement>().ok()) { let _=header.release_pointer_capture(event.data().pointer_id()); }
                    }
                },
                onpointercancel: move |_| drag.set(None),
                onlostpointercapture: move |_| drag.set(None),
                h2 { id: heading_id, "{title}" }
                button { class: "license-dialog-close", r#type: "button", aria_label: "Close dialog",
                    disabled: close_disabled || closing(), onclick: move |_| request_close.call(()),
                    onpointerdown: move |event| event.stop_propagation(),
                    X { size: 18, stroke_width: 2 }
                }
            }
            {children}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dioxus::dioxus_core::{AttributeValue, Mutation, VirtualDom};

    fn floating_fixture() -> Element {
        rsx! { AppDialog { id:"test-inspector", title:"Text settings", floating:true, close_disabled:false, on_close:move |_|{}, p {"Controls"} } }
    }
    fn modal_fixture() -> Element {
        rsx! { AppDialog { id:"test-modal", title:"Export", close_disabled:false, on_close:move |_|{}, p {"Controls"} } }
    }
    #[test]
    fn floating_dialog_opens_without_changing_modal_default() {
        let mut floating = VirtualDom::new(floating_fixture);
        let floating = floating.rebuild_to_vec();
        assert!(floating.edits.iter().any(|edit| matches!(edit, Mutation::SetAttribute {name:"open",value:AttributeValue::Bool(true),..})));
        assert!(floating.edits.iter().any(|edit| matches!(edit, Mutation::SetAttribute {name:"class",value:AttributeValue::Text(class),..} if class.contains("app-floating-dialog"))));
        let mut modal = VirtualDom::new(modal_fixture);
        let modal = modal.rebuild_to_vec();
        assert!(modal.edits.iter().any(|edit| matches!(edit, Mutation::SetAttribute {name:"open",value:AttributeValue::Bool(false),..})));
        assert!(!modal.edits.iter().any(|edit| matches!(edit, Mutation::SetAttribute {name:"class",value:AttributeValue::Text(class),..} if class.contains("app-floating-dialog"))));
    }
}
