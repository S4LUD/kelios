use super::*;
use std::collections::BTreeSet;

pub(super) fn toggle_project_selection(mut selected: Signal<BTreeSet<String>>, path: String) {
    let mut next = selected.peek().clone();
    if !next.remove(&path) { next.insert(path); }
    selected.set(next);
}

fn deletion_candidates(entries: &[EditorRecordingEntry], selected: &BTreeSet<String>) -> Vec<PendingRecordingDeletion> {
    let mut seen = BTreeSet::new();
    entries.iter().filter(|entry| selected.contains(&entry.path) && seen.insert(entry.path.clone()))
        .map(|entry| PendingRecordingDeletion { path: entry.path.clone(), name: entry.name.clone() }).collect()
}

fn remaining_selection(selected: &BTreeSet<String>, deleted: &BTreeSet<String>) -> BTreeSet<String> {
    selected.difference(deleted).cloned().collect()
}

fn focus_confirmation_button(backwards: bool) {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else { return; };
    let Ok(nodes) = document.query_selector_all("#project-bulk-delete-dialog button:not(:disabled)") else { return; };
    let buttons: Vec<_> = (0..nodes.length()).filter_map(|index| nodes.item(index))
        .filter_map(|node| node.dyn_into::<web_sys::HtmlElement>().ok()).collect();
    if buttons.is_empty() { return; }
    let active = document.active_element();
    let current = buttons.iter().position(|button| active.as_ref().is_some_and(|active| button.is_same_node(Some(active))));
    let next = if backwards { current.map_or(buttons.len() - 1, |index| (index + buttons.len() - 1) % buttons.len()) }
        else { current.map_or(0, |index| (index + 1) % buttons.len()) };
    let _ = buttons[next].focus();
}

#[component]
pub(super) fn ProjectSelectionCheckbox(selected: Signal<BTreeSet<String>>, path: String, name: String, disabled: bool,
    #[props(default = true)] visible: bool,
) -> Element {
    rsx! {
        input { class: "project-selection-checkbox", r#type: "checkbox", aria_label: format!("Select {name}"),
            checked: selected.read().contains(&path), disabled: disabled || !visible,
            "data-visible": visible.to_string(), aria_hidden: !visible,
            inert: (!visible).then_some(""),
            onchange: move |_| toggle_project_selection(selected, path.clone())
        }
    }
}

#[component]
pub(super) fn ProjectSelectionControls(
    recordings: Signal<Vec<EditorRecordingEntry>>, selected: Signal<BTreeSet<String>>,
    selecting: Signal<bool>, busy: Signal<bool>, loading: Signal<bool>, error: Signal<String>,
    #[props(default = false)] disabled: bool,
    #[props(default = false)] toolbar_only: bool,
) -> Element {
    let mut selected = selected;
    let mut selecting = selecting;
    let mut pending = use_signal(|| None::<Vec<PendingRecordingDeletion>>);
    let progress = use_signal(|| 0usize);
    let blocked = disabled || busy() || loading() || (toolbar_only && !selecting());
    let candidates = deletion_candidates(&recordings.read(), &selected.read());
    let count = candidates.len();
    let total = recordings.read().iter().map(|entry| &entry.path).collect::<BTreeSet<_>>().len();
    let all_selected = total > 0 && count == total;
    use_effect(move || {
        if loading() { return; }
        let available: BTreeSet<_> = recordings.read().iter().map(|entry| entry.path.clone()).collect();
        let next: BTreeSet<_> = selected.peek().intersection(&available).cloned().collect();
        if *selected.peek() != next { selected.set(next); }
    });
    let controls = rsx! {
        div { class: "project-selection-controls", aria_label: "Project selection",
            if selecting() || toolbar_only {
                span { role: "status", aria_live: "polite", "{count} selected" }
                button { r#type: "button", disabled: blocked || all_selected,
                    aria_label: "Select all projects",
                    onclick: move |_| selected.set(recordings.peek().iter().map(|entry| entry.path.clone()).collect()), "All" }
                if count > 0 || toolbar_only {
                    button { r#type: "button", disabled: blocked || count == 0, aria_label: "Clear project selection",
                        onclick: move |_| selected.set(BTreeSet::new()), "Clear" }
                }
                button { r#type: "button", class: "project-selection-delete", disabled: blocked || count == 0,
                    title: format!("Delete {count} selected projects"), aria_label: format!("Delete {count} selected projects"),
                    onclick: move |_| {
                        let candidates = deletion_candidates(&recordings.peek(), &selected.peek());
                        if !candidates.is_empty() { pending.set(Some(candidates)); }
                    }, Trash { size: 16, stroke_width: 2 } }
                if !toolbar_only { button { r#type: "button", disabled: blocked,
                    onclick: move |_| { selected.set(BTreeSet::new()); selecting.set(false); }, "Done" }
                }
            } else if !recordings.read().is_empty() {
                button { r#type: "button", class: "project-selection-trigger", disabled: blocked,
                    aria_label: "Select projects", title: "Select projects", onclick: move |_| selecting.set(true),
                    Check { size: 15, stroke_width: 2 } "Select"
                }
            }
        }
    };
    rsx! {
        if toolbar_only {
            div { class: "projects-selection-reveal", "data-open": selecting().to_string(),
                div { class: "projects-selection-clip", inert: (!selecting()).then_some(""), aria_hidden: !selecting(),
                    div { class: "projects-selection-row", {controls} }
                }
            }
        } else { {controls} }
        // Keep confirmation outside the animated/clipped toolbar so it can
        // cover the workspace and retain its existing focus-trap behavior.
        if let Some(items) = pending.read().as_ref() {
            div { class: "project-picker-modal-layer", onkeydown: move |event| {
                event.stop_propagation();
                if event.key() == Key::Escape && !busy() { event.prevent_default(); pending.set(None); }
                if event.key() == Key::Tab { event.prevent_default(); focus_confirmation_button(event.modifiers().contains(Modifiers::SHIFT)); }
            },
                button { r#type: "button", class: "project-picker-modal-backdrop", aria_label: "Cancel deletion", disabled: busy(), onclick: move |_| pending.set(None) }
                section { id: "project-bulk-delete-dialog", class: "project-picker-modal", role: "alertdialog", aria_modal: "true",
                    aria_label: format!("Delete {} selected projects?", items.len()),
                    h2 { "Delete {items.len()} selected projects?" }
                    p { "This permanently deletes these projects and their media. It cannot be undone." }
                    ul { class: "project-selection-delete-list", for item in items { li { "{item.name}" } } }
                    if busy() { p { role: "status", aria_live: "polite", "Deleting… {progress} of {items.len()}" } }
                    div { class: "project-picker-modal-actions",
                        button { r#type: "button", class: "secondary", autofocus: true, disabled: busy(), onclick: move |_| pending.set(None), "Cancel" }
                        button { r#type: "button", class: "danger", disabled: busy(),
                            onclick: {
                                let targets = items.clone();
                                move |_| delete_selected_projects(targets.clone(), recordings, selected, selecting, pending, progress, busy, error)
                            }, "Delete selected" }
                    }
                }
            }
        }
    }
}

fn delete_selected_projects(targets: Vec<PendingRecordingDeletion>, mut recordings: Signal<Vec<EditorRecordingEntry>>,
    mut selected: Signal<BTreeSet<String>>, mut selecting: Signal<bool>, mut pending: Signal<Option<Vec<PendingRecordingDeletion>>>,
    mut progress: Signal<usize>, mut busy: Signal<bool>, mut error: Signal<String>) {
    if busy() || targets.is_empty() { return; }
    busy.set(true); progress.set(0); error.set(String::new());
    spawn(async move {
        let mut deleted = BTreeSet::new();
        let mut failures = Vec::new();
        // Reuse the serialized native deletion path. It rechecks recording,
        // export, canonical-root and symlink protection for every item.
        for (index, target) in targets.iter().enumerate() {
            match delete_editor_recording_path(target.path.clone()).await {
                Ok(()) => { deleted.insert(target.path.clone()); }
                Err(message) => failures.push(format!("{}: {message}", target.name)),
            }
            progress.set(index + 1);
        }
        recordings.write().retain(|entry| !deleted.contains(&entry.path));
        let remaining = remaining_selection(&selected.peek(), &deleted);
        selected.set(remaining);
        // Refresh once, not once per deletion. Preserve partial-failure errors
        // and retain failed items for review instead of retrying automatically.
        let raw = invoke("list_editor_recordings", JsValue::UNDEFINED).await;
        match serde_wasm_bindgen::from_value::<EditorRecordingListResp>(raw) {
            Ok(EditorRecordingListResp { ok: true, data: Some(entries), .. }) => recordings.set(entries),
            _ => failures.push("Could not refresh projects. Use Refresh to check the library.".into()),
        }
        if !failures.is_empty() { error.set(format!("Deleted {} of {} projects. {}", deleted.len(), targets.len(), failures.join("; "))); }
        if selected.peek().is_empty() { selecting.set(false); }
        pending.set(None); busy.set(false);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell,rc::Rc};
    use dioxus::dioxus_core::{AttributeValue,Mutation,Mutations,VirtualDom};

    fn sliding_toolbar_fixture() -> Element {
        let state=consume_context::<Rc<RefCell<Option<Signal<bool>>>>>();
        let selecting=use_signal(||false);
        *state.borrow_mut()=Some(selecting);
        let recordings=use_signal(||vec![entry("a")]);
        let selected=use_signal(BTreeSet::new);
        let busy=use_signal(||false);
        let loading=use_signal(||false);
        let error=use_signal(String::new);
        rsx! {
            ProjectSelectionControls {recordings,selected,selecting,busy,loading,error,toolbar_only:true}
            ProjectSelectionCheckbox {selected,path:"a",name:"A",disabled:false,visible:selecting()}
        }
    }

    #[test]
    fn selection_toolbar_and_checkboxes_stay_mounted_for_bidirectional_animation() {
        let state=Rc::new(RefCell::new(None::<Signal<bool>>));
        let mut dom=VirtualDom::new(sliding_toolbar_fixture);
        dom.provide_root_context(state.clone());
        let initial=dom.rebuild_to_vec();
        assert!(initial.edits.iter().any(|edit|matches!(edit,
            Mutation::SetAttribute {name:"data-open",value:AttributeValue::Text(value),..} if value=="false")));
        let mut selecting=state.borrow().unwrap();
        for next in [true,false,true,false] {
            dom.runtime().in_scope(selecting.origin_scope(),||selecting.set(next));
            dom.process_events();
            let mut mutations=Mutations::default();
            dom.render_immediate(&mut mutations);
            assert!(mutations.edits.iter().any(|edit|matches!(edit,
                Mutation::SetAttribute {name:"data-open",value:AttributeValue::Text(value),..} if value==&next.to_string())));
            assert!(mutations.edits.iter().any(|edit|matches!(edit,
                Mutation::SetAttribute {name:"inert",value,..}
                if matches!(value,AttributeValue::None)==next)),"Hidden controls must leave keyboard navigation");
            assert!(!mutations.edits.iter().any(|edit|matches!(edit,
                Mutation::Remove {..}|Mutation::ReplaceWith {..})),"Do not remount controls mid-animation");
        }
    }
    fn entry(path: &str) -> EditorRecordingEntry {
        EditorRecordingEntry { path: path.into(), name: path.into(), thumbnail_path: None, duration_s: None, track_count: 1, size_bytes: 1, load_error: None }
    }
    #[test]
    fn deletion_snapshot_contains_only_selected_existing_paths_once() {
        let selected = BTreeSet::from(["a".into(), "c".into(), "gone".into()]);
        let result = deletion_candidates(&[entry("a"), entry("b"), entry("a"), entry("c")], &selected);
        assert_eq!(result.iter().map(|item| item.path.as_str()).collect::<Vec<_>>(), vec!["a", "c"]);
        assert!(deletion_candidates(&[entry("b")], &selected).is_empty());
    }
    #[test]
    fn partial_failure_retains_failed_selection_without_reselecting_deleted_or_unselected_items() {
        let selected = BTreeSet::from(["a".into(), "c".into()]);
        assert_eq!(remaining_selection(&selected, &BTreeSet::from(["a".into()])), BTreeSet::from(["c".into()]));
        assert_eq!(remaining_selection(&selected, &BTreeSet::new()), selected);
        assert!(remaining_selection(&selected, &selected).is_empty());
    }
}
