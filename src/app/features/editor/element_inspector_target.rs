use super::*;

/// Inspector ownership is independent of the transient timeline selection.
/// Switching projects or removing the actual target still invalidates it.
pub(super) fn use_target(
    session:Signal<Option<EditorSessionInfo>>,
    selection:Signal<String>,
    mut actions:ElementActionContext,
)->Signal<String> {
    let mut target=use_signal(||selection());
    let mut owner=use_signal(||session.peek().as_ref().map(|active|(active.output_path.clone(),active.native_session_id())));
    // The editor host is keyed by project path. Do not carry an open target
    // across a host remount into a project that happens to reuse the clip ID.
    use_drop(move || {
        if let Ok(mut value)=actions.settings_open.try_write() {*value=false;}
        if let Ok(mut value)=actions.menu.try_write() {*value=None;}
        if let Ok(mut value)=actions.settings_clip.try_write() {value.clear();}
    });
    use_effect(move || {
        let current_owner=session.read().as_ref().map(|active|(active.output_path.clone(),active.native_session_id()));
        let selected=selection();
        let open=(actions.settings_open)();
        let menu=(actions.menu)();
        let settings_clip=(actions.settings_clip)();
        if current_owner!=*owner.peek() {
            owner.set(current_owner);
            actions.settings_open.set(false);
            actions.menu.set(None);
            actions.settings_clip.set(String::new());
            target.set(selected);
            return;
        }
        let next=target_id(open,&settings_clip,menu.as_ref().map(|(id,..)|id.as_str()),&selected);
        if *target.peek()!=next {target.set(next);}
    });
    target
}

fn target_id(open:bool,settings:&str,menu:Option<&str>,selection:&str)->String {
    if open {settings} else {menu.unwrap_or(selection)}.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell,rc::Rc};
    #[derive(Clone,Copy)]
    struct Handles {selection:Signal<String>,actions:ElementActionContext,target:Signal<String>}
    #[derive(Clone,Default)]
    struct Harness(Rc<RefCell<Option<Handles>>>);
    fn fixture()->Element {
        let harness=consume_context::<Harness>();
        let session=use_signal(||None::<EditorSessionInfo>);
        let selection=use_signal(||"first".to_owned());
        let actions=ElementActionContext {menu:use_signal(||None),settings_open:use_signal(||false),
            settings_clip:use_signal(String::new),text_busy:use_signal(||false)};
        let target=use_target(session,selection,actions);
        *harness.0.borrow_mut()=Some(Handles {selection,actions,target});
        rsx! {p {"{target}"}}
    }
    fn settle(dom:&mut VirtualDom) {
        for _ in 0..3 {
            dom.process_events();
            let mut mutations=dioxus::dioxus_core::Mutations::default();
            dom.render_immediate(&mut mutations);
        }
    }
    #[test]
    fn live_selection_changes_leave_settings_and_menu_targets_pinned() {
        let harness=Harness::default();
        let mut dom=VirtualDom::new(fixture).with_root_context(harness.clone());
        dom.rebuild_to_vec();settle(&mut dom);
        let mut handles=harness.0.borrow().unwrap();
        dom.runtime().in_scope(handles.target.origin_scope(),|| {
            handles.actions.settings_clip.set("first".into());
            handles.actions.settings_open.set(true);
        });
        settle(&mut dom);
        for selection in ["","second"] {
            dom.runtime().in_scope(handles.target.origin_scope(),||handles.selection.set(selection.into()));
            settle(&mut dom);
            assert_eq!(*handles.target.peek(),"first");
        }
        dom.runtime().in_scope(handles.target.origin_scope(),||handles.actions.settings_clip.set("explicit".into()));
        settle(&mut dom);assert_eq!(*handles.target.peek(),"explicit");
        dom.runtime().in_scope(handles.target.origin_scope(),|| {
            handles.actions.settings_open.set(false);
            handles.actions.menu.set(Some(("menu-target".into(),10.0,20.0)));
            handles.selection.set(String::new());
        });
        settle(&mut dom);assert_eq!(*handles.target.peek(),"menu-target");
        dom.runtime().in_scope(handles.target.origin_scope(),|| {
            handles.actions.menu.set(None);handles.selection.set("next".into());
        });
        settle(&mut dom);assert_eq!(*handles.target.peek(),"next");
    }
    #[test]
    fn outside_selection_cannot_close_or_retarget_an_inspector_or_menu() {
        for selection in ["","another-clip"] {
            assert_eq!(target_id(true,"original",None,selection),"original");
            assert_eq!(target_id(false,"",Some("menu-clip"),selection),"menu-clip");
        }
        assert_eq!(target_id(false,"original",None,"next"),"next");
        assert_eq!(target_id(true,"explicit-new-target",None,"old"),"explicit-new-target");
    }
}
