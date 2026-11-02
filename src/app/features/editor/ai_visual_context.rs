use super::*;

/// Focus is an opaque project ID, not an attachment. Native code resolves and
/// bounds it again for each request; no pixels are read by this UI hook.
#[derive(Clone, Copy)]
pub(super) struct VisualFocus {
    pub asset: Signal<Option<String>>,
}

pub(super) fn use_visual_focus(
    session: Signal<Option<EditorSessionInfo>>,
    selected: Signal<String>,
) {
    let mut asset = use_signal(|| None::<String>);
    let mut owner = use_signal(String::new);
    use_context_provider(move || VisualFocus { asset });
    use_effect(move || {
        let current = session.read();
        let project = current
            .as_ref()
            .map(|s| s.output_path.clone())
            .unwrap_or_default();
        let stale = asset.peek().as_ref().is_some_and(|id| {
            current
                .as_ref()
                .is_none_or(|s| !s.project.assets.iter().any(|a| &a.id == id))
        });
        if *owner.peek() != project || stale {
            asset.set(None);
            owner.set(project);
        }
    });
    use_effect(move || {
        let _ = selected.read();
        if asset.peek().is_some() {
            asset.set(None);
        }
    });
}
