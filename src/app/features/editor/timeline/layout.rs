use super::*;

#[derive(Clone, Copy, Default)]
pub(super) struct TrackDensityPreference {
    restored: Option<bool>,
    maximized: Option<bool>,
}
impl TrackDensityPreference {
    pub(super) fn compact(self, maximized: bool) -> bool {
        if maximized {
            self.maximized.unwrap_or(false)
        } else {
            self.restored.unwrap_or(true)
        }
    }
    pub(super) fn toggle(&mut self, maximized: bool) {
        let next = !self.compact(maximized);
        if maximized {
            self.maximized = Some(next);
        } else {
            self.restored = Some(next);
        }
    }
}

// Keep keyboard navigation inside the focused workspace, not the hidden drawers.
pub(super) fn trap_expanded_timeline_focus(backwards: bool) -> bool {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return false;
    };
    let Some(root) = document.get_element_by_id("editor-timeline") else {
        return false;
    };
    let Ok(nodes) = root.query_selector_all("button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), a[href], [tabindex]:not([tabindex='-1'])") else { return false; };
    let controls: Vec<web_sys::HtmlElement> = (0..nodes.length())
        .filter_map(|index| {
            let element = nodes.item(index)?.dyn_into::<web_sys::HtmlElement>().ok()?;
            let rect = element.get_bounding_client_rect();
            if element.tab_index() < 0
                || rect.width() <= 0.0
                || rect.height() <= 0.0
                || element
                    .closest("[inert], [hidden]")
                    .ok()
                    .flatten()
                    .is_some()
            {
                return None;
            }
            Some(element)
        })
        .collect();
    let active = document.active_element();
    let index = controls.iter().position(|element| {
        active
            .as_ref()
            .is_some_and(|active| element.is_same_node(Some(active)))
    });
    let target = match index {
        None => {
            if backwards {
                controls.last()
            } else {
                controls.first()
            }
        }
        Some(0) if backwards => controls.last(),
        Some(index) if !backwards && index + 1 == controls.len() => controls.first(),
        _ => return false,
    };
    if let Some(target) = target {
        let _ = target.focus();
    } else if let Ok(root) = root.dyn_into::<web_sys::HtmlElement>() {
        let _ = root.focus();
    }
    true
}
