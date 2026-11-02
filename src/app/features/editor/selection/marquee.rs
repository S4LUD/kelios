use super::*;

const MARQUEE_DRAG_THRESHOLD_PX: f64 = 4.0;
const MARQUEE_AUTO_SCROLL_EDGE_PX: f64 = 28.0;
const MARQUEE_AUTO_SCROLL_MAX_STEP_X: f64 = 24.0;
const MARQUEE_AUTO_SCROLL_MAX_STEP_Y: f64 = 18.0;
const MAX_TIMELINE_SELECTION: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct MarqueeBox {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

impl MarqueeBox {
    pub(super) fn from_points(x0: f64, y0: f64, x1: f64, y1: f64) -> Option<Self> {
        if !x0.is_finite() || !y0.is_finite() || !x1.is_finite() || !y1.is_finite() {
            return None;
        }
        Some(Self {
            left: x0.min(x1),
            top: y0.min(y1),
            width: (x1 - x0).abs(),
            height: (y1 - y0).abs(),
        })
    }

    pub(super) fn right(&self) -> f64 {
        self.left + self.width
    }

    pub(super) fn bottom(&self) -> f64 {
        self.top + self.height
    }

    pub(super) fn translated(&self, dx: f64, dy: f64) -> Self {
        Self {
            left: self.left + dx,
            top: self.top + dy,
            width: self.width,
            height: self.height,
        }
    }

    pub(super) fn intersects(&self, left: f64, top: f64, right: f64, bottom: f64) -> bool {
        if !left.is_finite()
            || !top.is_finite()
            || !right.is_finite()
            || !bottom.is_finite()
            || right <= left
            || bottom <= top
        {
            return false;
        }
        self.left <= right
            && self.right() >= left
            && self.top <= bottom
            && self.bottom() >= top
    }
}

#[derive(Clone, PartialEq)]
pub(super) struct MarqueeDrag {
    pub pointer: i32,
    pub start_client_x: f64,
    pub start_client_y: f64,
    pub last_client_x: f64,
    pub last_client_y: f64,
    pub start_content_x: f64,
    pub start_content_y: f64,
    pub current_content_x: f64,
    pub current_content_y: f64,
    pub additive: bool,
    pub initial_ids: Vec<String>,
    pub initial_primary: String,
    pub active: bool,
    pub owner: String,
    pub native: Option<String>,
}

impl MarqueeDrag {
    pub(super) fn content_box(&self) -> Option<MarqueeBox> {
        MarqueeBox::from_points(
            self.start_content_x,
            self.start_content_y,
            self.current_content_x,
            self.current_content_y,
        )
    }
}

pub(super) fn marquee_exceeds_threshold(start_x: f64, start_y: f64, x: f64, y: f64) -> bool {
    let dx = x - start_x;
    let dy = y - start_y;
    dx.is_finite() && dy.is_finite() && dx.hypot(dy) >= MARQUEE_DRAG_THRESHOLD_PX
}

pub(super) fn resolve_marquee_selection(
    project: &ProjectManifest,
    hit_ids: &[String],
    initial_ids: &[String],
    initial_primary: &str,
    additive: bool,
) -> (Vec<String>, String) {
    let selectable = project
        .selectable_timeline_ids()
        .into_iter()
        .collect::< std::collections::HashSet<_>>();
    let mut selected = if additive {
        let mut base = project.expand_linked_ids(initial_ids);
        base.retain(|id| selectable.contains(id));
        if base.len() > MAX_TIMELINE_SELECTION {
            base.truncate(MAX_TIMELINE_SELECTION);
        }
        base
    } else {
        Vec::new()
    };

    for hit in hit_ids {
        if !selectable.contains(hit) {
            continue;
        }
        let mut group = project.expand_linked_ids(std::slice::from_ref(hit));
        group.retain(|id| selectable.contains(id) && !selected.contains(id));
        if group.is_empty() {
            continue;
        }
        if selected.len() + group.len() <= MAX_TIMELINE_SELECTION {
            selected.extend(group);
        }
    }
    selected.sort();
    selected.dedup();

    let primary = if selected.is_empty() {
        String::new()
    } else if additive {
        hit_ids
            .iter()
            .rev()
            .find(|id| selected.contains(*id))
            .cloned()
            .or_else(|| {
                (!initial_primary.is_empty()
                    && selected.iter().any(|item| item == initial_primary))
                .then(|| initial_primary.to_owned())
            })
            .or_else(|| selected.last().cloned())
            .unwrap_or_default()
    } else if !initial_primary.is_empty() && selected.iter().any(|item| item == initial_primary) {
        initial_primary.to_owned()
    } else {
        hit_ids
            .iter()
            .rev()
            .find(|id| selected.contains(*id))
            .cloned()
            .or_else(|| selected.last().cloned())
            .unwrap_or_default()
    };

    (selected, primary)
}

fn ruler_bottom_in_scroll(scroll: &web_sys::HtmlElement) -> f64 {
    let scroll_top_edge = scroll.get_bounding_client_rect().top();
    editor_timeline_support::editor_timeline_ruler()
        .map(|ruler| (ruler.get_bounding_client_rect().bottom() - scroll_top_edge).max(0.0))
        .unwrap_or(0.0)
}

fn should_start_marquee_at(scroll: &web_sys::HtmlElement, x: f64, y: f64) -> bool {
    if !x.is_finite() || !y.is_finite() {
        return false;
    }
    let rect = scroll.get_bounding_client_rect();
    let client_w = f64::from(scroll.client_width());
    let client_h = f64::from(scroll.client_height());
    if client_w <= 0.0
        || client_h <= 0.0
        || x < rect.left()
        || x >= rect.left() + client_w
        || y < rect.top()
        || y >= rect.top() + client_h
    {
        return false;
    }
    if let Some(ruler) = editor_timeline_support::editor_timeline_ruler() {
        if y < ruler.get_bounding_client_rect().bottom() {
            return false;
        }
    }
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return false;
    };
    let Some(target) = document.element_from_point(x as f32, y as f32) else {
        return false;
    };
    if target
        .closest("#editor-timeline-scroll")
        .ok()
        .flatten()
        .is_none()
    {
        return false;
    }
    target
        .closest(
            "button, input, textarea, select, a, dialog, [role='button'], [role='menuitem'], [role='dialog'], .timeline-clip, .timeline-clip-resize-handle, #editor-timeline-ruler, .timeline-ruler-label, .timeline-ruler-add-spacer, .clip-speed-menu",
        )
        .ok()
        .flatten()
        .is_none()
}

fn pointer_to_scroll_content(
    scroll: &web_sys::HtmlElement,
    client_x: f64,
    client_y: f64,
) -> (f64, f64) {
    let rect = scroll.get_bounding_client_rect();
    let min_y = ruler_bottom_in_scroll(scroll);
    let max_x = f64::from(scroll.scroll_width()).max(f64::from(scroll.client_width())).max(1.0);
    let max_y = f64::from(scroll.scroll_height()).max(f64::from(scroll.client_height())).max(min_y);
    let content_x = (client_x - rect.left() + f64::from(scroll.scroll_left())).clamp(0.0, max_x);
    let content_y = (client_y - rect.top() + f64::from(scroll.scroll_top())).clamp(min_y, max_y);
    (content_x, content_y)
}

fn auto_scroll_timeline(scroll: &web_sys::HtmlElement, client_x: f64, client_y: f64) {
    let rect = scroll.get_bounding_client_rect();
    let client_w = f64::from(scroll.client_width());
    let client_h = f64::from(scroll.client_height());
    let min_top = rect.top() + ruler_bottom_in_scroll(scroll);

    let dx = if client_x < rect.left() + MARQUEE_AUTO_SCROLL_EDGE_PX {
        -((rect.left() + MARQUEE_AUTO_SCROLL_EDGE_PX - client_x)
            .clamp(0.0, MARQUEE_AUTO_SCROLL_MAX_STEP_X))
    } else if client_x > rect.left() + client_w - MARQUEE_AUTO_SCROLL_EDGE_PX {
        (client_x - (rect.left() + client_w - MARQUEE_AUTO_SCROLL_EDGE_PX))
            .clamp(0.0, MARQUEE_AUTO_SCROLL_MAX_STEP_X)
    } else {
        0.0
    };

    let dy = if client_y < min_top + MARQUEE_AUTO_SCROLL_EDGE_PX {
        -((min_top + MARQUEE_AUTO_SCROLL_EDGE_PX - client_y)
            .clamp(0.0, MARQUEE_AUTO_SCROLL_MAX_STEP_Y))
    } else if client_y > rect.top() + client_h - MARQUEE_AUTO_SCROLL_EDGE_PX {
        (client_y - (rect.top() + client_h - MARQUEE_AUTO_SCROLL_EDGE_PX))
            .clamp(0.0, MARQUEE_AUTO_SCROLL_MAX_STEP_Y)
    } else {
        0.0
    };

    if dx != 0.0 {
        let max_scroll_left = (scroll.scroll_width() - scroll.client_width()).max(0);
        let next = (f64::from(scroll.scroll_left()) + dx)
            .round()
            .clamp(0.0, f64::from(max_scroll_left)) as i32;
        scroll.set_scroll_left(next);
    }
    if dy != 0.0 {
        let max_scroll_top = (scroll.scroll_height() - scroll.client_height()).max(0);
        let next = (f64::from(scroll.scroll_top()) + dy)
            .round()
            .clamp(0.0, f64::from(max_scroll_top)) as i32;
        scroll.set_scroll_top(next);
    }
}

fn selectable_element(document: &web_sys::Document, id: &str) -> Option<web_sys::Element> {
    if id.starts_with("caption-segment:") {
        document.get_element_by_id(id)
    } else {
        document
            .get_element_by_id(&editor_timeline_support::timeline_clip_element_id(id))
            .or_else(|| document.get_element_by_id(id))
    }
}

fn collect_intersecting_selectable_ids(
    scroll: &web_sys::HtmlElement,
    project: &ProjectManifest,
    content_box: MarqueeBox,
) -> Vec<String> {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return Vec::new();
    };
    let scroll_rect = scroll.get_bounding_client_rect();
    let client_box = content_box.translated(
        scroll_rect.left() - f64::from(scroll.scroll_left()),
        scroll_rect.top() - f64::from(scroll.scroll_top()),
    );
    let mut hits = Vec::new();
    for id in project.selectable_timeline_ids() {
        let Some(element) = selectable_element(&document, &id) else {
            continue;
        };
        let rect = element.get_bounding_client_rect();
        if client_box.intersects(rect.left(), rect.top(), rect.right(), rect.bottom()) {
            hits.push(id);
        }
    }
    hits
}

fn apply_marquee_selection(context: &mut TimelineSelection, drag: &MarqueeDrag) {
    let Some(scroll) = editor_timeline_support::editor_timeline_scroll() else {
        return;
    };
    let Some(active) = context.session.peek().clone() else {
        return;
    };
    if active.output_path != drag.owner || active.native_session_id() != drag.native {
        return;
    }
    let Some(content_box) = drag.content_box() else {
        return;
    };
    let hits = collect_intersecting_selectable_ids(&scroll, &active.project, content_box);
    let (next, primary) = resolve_marquee_selection(
        &active.project,
        &hits,
        &drag.initial_ids,
        &drag.initial_primary,
        drag.additive,
    );
    if *context.ids.peek() != next {
        context.ids.set(next);
    }
    if *context.primary.peek() != primary {
        context.on_select.call(primary);
    }
}

pub(crate) fn release_marquee_capture(drag: &MarqueeDrag) {
    if let Some(scroll) = editor_timeline_support::editor_timeline_scroll() {
        let _ = scroll.release_pointer_capture(drag.pointer);
    }
}

pub(crate) fn begin_marquee(event: &PointerEvent) -> bool {
    let Some(mut context) = try_consume_context::<TimelineSelection>() else {
        return false;
    };
    if (context.busy)()
        || editor_commands::editor_edits_pending()
        || context.drag.peek().is_some()
        || try_consume_context::<RipplePreview>().is_some_and(|ripple| ripple.0.peek().is_some())
    {
        return false;
    }
    if event.data().trigger_button() != Some(dioxus::html::input_data::MouseButton::Primary) {
        return false;
    }
    let Some(active) = context.session.read().clone() else {
        return false;
    };
    let Some(scroll) = editor_timeline_support::editor_timeline_scroll() else {
        return false;
    };
    let coords = event.data().client_coordinates();
    if !should_start_marquee_at(&scroll, coords.x, coords.y) {
        return false;
    }
    if let Some(previous) = context.marquee.peek().as_ref() {
        release_marquee_capture(previous);
    }
    let (start_content_x, start_content_y) = pointer_to_scroll_content(&scroll, coords.x, coords.y);
    let additive = event.modifiers().ctrl() || event.modifiers().shift();
    let initial_ids = context.ids.peek().clone();
    let initial_primary = context.primary.peek().clone();
    let pointer = event.data().pointer_id();
    let _ = scroll.set_pointer_capture(pointer);
    let native = active.native_session_id();
    context.suppress_click.set(false);
    context.marquee.set(Some(MarqueeDrag {
        pointer,
        start_client_x: coords.x,
        start_client_y: coords.y,
        last_client_x: coords.x,
        last_client_y: coords.y,
        start_content_x,
        start_content_y,
        current_content_x: start_content_x,
        current_content_y: start_content_y,
        additive,
        initial_ids,
        initial_primary,
        active: false,
        owner: active.output_path,
        native,
    }));
    true
}

pub(crate) fn move_marquee(event: &PointerEvent) -> bool {
    let Some(mut context) = try_consume_context::<TimelineSelection>() else {
        return false;
    };
    let Some(mut drag) = context
        .marquee
        .peek()
        .clone()
        .filter(|drag| drag.pointer == event.data().pointer_id())
    else {
        return false;
    };
    if (context.busy)()
        || editor_commands::editor_edits_pending()
        || !context.session.peek().as_ref().is_some_and(|active| {
            active.output_path == drag.owner && active.native_session_id() == drag.native
        })
    {
        finish_marquee(event, false);
        return true;
    }
    if !event
        .data()
        .held_buttons()
        .contains(dioxus::html::input_data::MouseButton::Primary)
    {
        finish_marquee(event, true);
        return true;
    }
    let coords = event.data().client_coordinates();
    if !coords.x.is_finite() || !coords.y.is_finite() {
        return true;
    }
    if !drag.active
        && !marquee_exceeds_threshold(drag.start_client_x, drag.start_client_y, coords.x, coords.y)
    {
        return true;
    }
    event.prevent_default();
    event.stop_propagation();
    if !drag.active {
        drag.active = true;
        context.playing.set(false);
        if let Some(media) = editor_preview_media() {
            let _ = media.pause();
        }
        sync_editor_preview_audio((context.playhead)(), false, false);
    }
    drag.last_client_x = coords.x;
    drag.last_client_y = coords.y;
    if let Some(scroll) = editor_timeline_support::editor_timeline_scroll() {
        auto_scroll_timeline(&scroll, coords.x, coords.y);
        let (content_x, content_y) = pointer_to_scroll_content(&scroll, coords.x, coords.y);
        drag.current_content_x = content_x;
        drag.current_content_y = content_y;
    }
    apply_marquee_selection(&mut context, &drag);
    context.marquee.set(Some(drag));
    true
}

pub(crate) fn refresh_marquee_on_scroll() {
    let Some(mut context) = try_consume_context::<TimelineSelection>() else {
        return;
    };
    let Some(mut drag) = context.marquee.peek().clone().filter(|drag| drag.active) else {
        return;
    };
    let Some(scroll) = editor_timeline_support::editor_timeline_scroll() else {
        return;
    };
    let (content_x, content_y) =
        pointer_to_scroll_content(&scroll, drag.last_client_x, drag.last_client_y);
    drag.current_content_x = content_x;
    drag.current_content_y = content_y;
    apply_marquee_selection(&mut context, &drag);
    context.marquee.set(Some(drag));
}

pub(crate) fn finish_marquee(event: &PointerEvent, commit: bool) -> bool {
    let Some(mut context) = try_consume_context::<TimelineSelection>() else {
        return false;
    };
    let Some(drag) = context
        .marquee
        .peek()
        .clone()
        .filter(|drag| drag.pointer == event.data().pointer_id())
    else {
        return false;
    };
    context.marquee.set(None);
    release_marquee_capture(&drag);
    if !commit {
        if drag.active {
            context.ids.set(drag.initial_ids);
            context.on_select.call(drag.initial_primary);
        }
        context.suppress_click.set(false);
        return true;
    }
    if drag.active {
        context.suppress_click.set(true);
        event.stop_propagation();
    } else if drag.additive {
        context.suppress_click.set(true);
    } else {
        context.suppress_click.set(false);
    }
    true
}

pub(crate) fn marquee_rect() -> Option<(f64, f64, f64, f64)> {
    let context = try_consume_context::<TimelineSelection>()?;
    let drag = context.marquee.read();
    let drag = drag.as_ref().filter(|drag| drag.active)?;
    let rect = drag.content_box()?;
    Some((rect.left, rect.top, rect.width, rect.height))
}

pub(crate) fn marquee_active() -> bool {
    try_consume_context::<TimelineSelection>()
        .is_some_and(|context| context.marquee.read().as_ref().is_some_and(|drag| drag.active))
}
