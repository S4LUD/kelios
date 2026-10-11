use super::annotation_overlay::{COLORS, css_color, publish_scene, push_history, restore_history};
use super::*;

#[component]
pub(super) fn AnnotationToolbar(
    tool: Signal<AnnotationTool>,
    drawing_enabled: Signal<bool>,
    erasing: Signal<bool>,
    color: Signal<[u8; 4]>,
    width: Signal<u16>,
    scene: Signal<AnnotationScene>,
    undo: Signal<Vec<Vec<AnnotationStroke>>>,
    redo: Signal<Vec<Vec<AnnotationStroke>>>,
    on_close: EventHandler<()>,
    on_select_tool: EventHandler<(AnnotationTool, bool)>,
) -> Element {
    let mut color = color;
    let mut width = width;
    let mut scene = scene;
    let undo = undo;
    let mut redo = redo;
    let mut thickness_open = use_signal(|| false);
    let selected_width = width().max(3);
    let selected_label = thickness_label(selected_width);

    rsx! {
        nav {
            class: "annotation-toolbar",
            aria_label: "Screen drawing tools",
            ToolButton { label: "Pen", active: drawing_enabled() && !erasing() && tool() == AnnotationTool::Pen, onclick: move |_| on_select_tool.call((AnnotationTool::Pen, false)), Pencil { size: 18, stroke_width: 2 } }
            ToolButton { label: "Highlighter", active: drawing_enabled() && tool() == AnnotationTool::Highlighter, onclick: move |_| on_select_tool.call((AnnotationTool::Highlighter, false)), Highlighter { size: 18, stroke_width: 2 } }
            ToolButton { label: "Line", active: drawing_enabled() && tool() == AnnotationTool::Line, onclick: move |_| on_select_tool.call((AnnotationTool::Line, false)), Minus { size: 18, stroke_width: 2 } }
            ToolButton { label: "Arrow", active: drawing_enabled() && tool() == AnnotationTool::Arrow, onclick: move |_| on_select_tool.call((AnnotationTool::Arrow, false)), ArrowUpRight { size: 18, stroke_width: 2 } }
            ToolButton { label: "Rectangle", active: drawing_enabled() && tool() == AnnotationTool::Rectangle, onclick: move |_| on_select_tool.call((AnnotationTool::Rectangle, false)), RectangleHorizontal { size: 18, stroke_width: 2 } }
            ToolButton { label: "Ellipse", active: drawing_enabled() && tool() == AnnotationTool::Ellipse, onclick: move |_| on_select_tool.call((AnnotationTool::Ellipse, false)), Circle { size: 18, stroke_width: 2 } }
            ToolButton { label: "Eraser", active: drawing_enabled() && erasing(), onclick: move |_| on_select_tool.call((AnnotationTool::Pen, true)), BrushCleaning { size: 18, stroke_width: 2 } }
            span { class: "annotation-divider" }
            div { class: "annotation-thickness",
                onkeydown:move |event|{if thickness_open()&&event.key()==Key::Escape {thickness_open.set(false);}},
                button {
                    class: if thickness_open() { "annotation-thickness-trigger open" } else { "annotation-thickness-trigger" },
                    aria_label: "Choose stroke thickness. Current: {selected_label}",
                    aria_expanded: thickness_open(),
                    onclick: move |_| thickness_open.toggle(),
                    span { class: "annotation-line-sample", style: "--sample-width: {selected_width}px" }
                    ChevronDown { class: "annotation-thickness-chevron", size: 14, stroke_width: 2 }
                }
                if thickness_open() {
                    div { class: "annotation-thickness-menu dropdown-menu", role: "listbox", aria_label: "Stroke thickness",
                        span {class:"dropdown-title","Stroke thickness"}
                        for (value, label) in [(3u16, "Thin"), (6u16, "Medium"), (10u16, "Thick")] {
                            button {
                                class: "annotation-thickness-option dropdown-option",
                                role: "option",
                                aria_selected: selected_width == value,
                                onclick: move |_| { width.set(value); thickness_open.set(false); },
                                span { class: "annotation-line-sample", style: "--sample-width: {value}px" }
                                span { "{label}" }
                                DropdownCheck {selected:selected_width==value}
                            }
                        }
                    }
                }
            }
            for swatch in COLORS {
                button { class: if color() == swatch { "annotation-swatch selected" } else { "annotation-swatch" }, style: "--swatch: {css_color(swatch)}", title: "Choose color", aria_label: "Choose drawing color", aria_pressed: color() == swatch, onclick: move |_| color.set(swatch) }
            }
            span { class: "annotation-divider" }
            ToolButton { label: "Undo", active: false, disabled: undo.read().is_empty(), onclick: move |_| restore_history(scene, undo, redo), Undo2 { size: 18, stroke_width: 2 } }
            ToolButton { label: "Redo", active: false, disabled: redo.read().is_empty(), onclick: move |_| restore_history(scene, redo, undo), Redo2 { size: 18, stroke_width: 2 } }
            ToolButton { label: "Clear all", active: false, disabled: scene.read().strokes.is_empty(), onclick: move |_| {
                push_history(undo, scene.read().strokes.clone());
                redo.set(Vec::new());
                let mut next = scene.read().clone();
                next.revision = next.revision.wrapping_add(1).max(1);
                next.strokes.clear();
                scene.set(next.clone());
                publish_scene(next, true);
            }, Trash { size: 18, stroke_width: 2 } }
            ToolButton { label: "Close drawing controls", active: false, onclick: move |_| on_close.call(()), X { size: 18, stroke_width: 2 } }
        }
    }
}

fn thickness_label(width: u16) -> &'static str {
    match width {
        0..=3 => "Thin",
        4..=6 => "Medium",
        _ => "Thick",
    }
}

#[component]
fn ToolButton(
    label: String,
    active: bool,
    #[props(default = false)] disabled: bool,
    onclick: EventHandler<MouseEvent>,
    children: Element,
) -> Element {
    rsx! { button { class: if active { "annotation-tool active" } else { "annotation-tool" }, title: "{label}", aria_label: "{label}", aria_pressed: active, disabled, onclick: move |event| onclick.call(event), {children} } }
}
