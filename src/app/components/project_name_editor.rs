use super::*;

/// Root-owned messages shared by the editor and its sibling window header.
/// No editor-owned signal or callback may escape through ProjectNameState.
#[derive(Clone,PartialEq)]
pub(super) struct RenameRequest {pub owner:String,pub name:String}

#[derive(Clone,Copy)]
pub(super) struct ProjectNameBridge {
    pub edit:Signal<bool>,
    pub pending:Signal<Option<RenameRequest>>,
    pub submit:EventHandler<RenameRequest>,
}

pub(super) fn use_project_name_bridge()->ProjectNameBridge {
    let edit=use_signal(||false);
    let mut pending=use_signal(||None::<RenameRequest>);
    let submit=use_callback(move |request:RenameRequest|pending.set(Some(request)));
    use_context_provider(move ||ProjectNameBridge {edit,pending,submit})
}

#[derive(Clone,PartialEq)]
pub(super) struct ProjectNameState {
    pub owner:String,
    pub name:String,
    pub busy:bool,
    pub rename:EventHandler<RenameRequest>,
    pub edit_request:Option<Signal<bool>>,
}

#[component]
pub(super) fn ProjectNameEditor(state:ProjectNameState)->Element {
    let mut draft=use_signal(||state.name.clone());
    let mut editing=use_signal(||false);
    let mut restore_focus=use_signal(||false);
    let requested=state.edit_request;
    use_effect(move ||{if let Some(mut requested)=requested {if requested(){requested.set(false);editing.set(true);}}});
    let identity=(state.owner.clone(),state.name.clone());
    use_effect(use_reactive!(|(identity,)|{
        draft.set(identity.1.clone());editing.set(false);
    }));
    let changed=draft.read().trim()!=state.name;
    let save=use_callback({let state=state.clone();move |():()|{
        if state.busy{return;}
        if !changed {editing.set(false);restore_focus.set(true);return;}
        if !draft.read().trim().is_empty(){state.rename.call(RenameRequest {owner:state.owner.clone(),name:draft.read().trim().to_owned()});}
    }});
    let begin=use_callback({let state=state.clone();move |():()|{
        if !state.busy {draft.set(state.name.clone());editing.set(true);}
    }});
    let cancel=use_callback({let state=state.clone();move |():()|{
        if !state.busy {draft.set(state.name.clone());editing.set(false);restore_focus.set(true);}
    }});
    let dismiss=use_callback({let state=state.clone();move |():()|{
        if !state.busy {draft.set(state.name.clone());editing.set(false);restore_focus.set(false);}
    }});
    #[cfg(test)]
    if let Some(probe)=try_consume_context::<std::rc::Rc<std::cell::RefCell<Option<DraftProbe>>>>(){
        *probe.borrow_mut()=Some(DraftProbe {draft,editing,save,begin,cancel,dismiss,restore_focus});
    }
    rsx! {div {class:if editing(){"app-project-name editing"}else{"app-project-name"},aria_busy:state.busy,
        onmousedown:move |event|event.stop_propagation(),
        onpointerdown:move |event|event.stop_propagation(),
        ondoubleclick:move |event|event.stop_propagation(),
        if editing() {
        NameOutsideDismiss {busy:state.busy,on_dismiss:dismiss}
        input {id:"app-project-name-input",aria_label:"Project file or folder name",
            title:"Rename project · Enter to save · Escape to cancel",r#type:"text",maxlength:"128",
            value:"{draft}",readonly:state.busy,spellcheck:false,
            onmounted:move |_|{let _=document::eval("const input=document.getElementById('app-project-name-input');if(input){input.focus({preventScroll:true});input.select();}");},
            oninput:move |event|{draft.set(event.value());editing.set(true);},
            onkeydown:move |event|{
                event.stop_propagation();
                if event.is_composing(){return;}
                if event.key()==Key::Enter {event.prevent_default();save.call(());}
                else if event.key()==Key::Escape {event.prevent_default();cancel.call(());}
            },
        }
            button {r#type:"button",class:"app-project-name-save",aria_label:"Save project name",title:"Save name (Enter)",
                disabled:state.busy||draft.read().trim().is_empty(),onclick:move |_|save.call(()),Check {size:16}}
            button {r#type:"button",class:"app-project-name-cancel",aria_label:"Cancel renaming",title:"Cancel (Escape)",
                disabled:state.busy,onclick:move |_|cancel.call(()),X {size:16}}
        }else{
            button {id:"app-project-name-button",r#type:"button",class:"app-project-name-display",aria_label:format!("Rename {}",state.name),
                title:"Rename project",disabled:state.busy,onclick:move |_|begin.call(()),
                onmounted:move |_|{if restore_focus(){restore_focus.set(false);let _=document::eval("document.getElementById('app-project-name-button')?.focus({preventScroll:true});");}},
                span {class:"app-project-name-label","{state.name}"}
                span {class:"app-project-name-icon",aria_hidden:true,if state.busy {"…"}else{lucide_dioxus::Pencil {size:14}}}
            }
        }
    }}
}

#[component]
fn NameOutsideDismiss(busy:bool,on_dismiss:EventHandler<()>)->Element {
    // Native unit tests have no DOM. The script is separately executed in an
    // offline synthetic DOM; desktop builds use the same lifecycle below.
    #[cfg(target_arch="wasm32")]
    {
        let mut evaluator=use_signal(||None::<document::Eval>);
        use_effect(use_reactive!(|(busy,)|{
            let previous=*evaluator.peek();
            let current=previous.unwrap_or_else(||{
                let mut current=document::eval(include_str!("../../../assets/project-name-dismiss.js"));
                spawn(async move {while let Ok(true)=current.recv::<bool>().await {on_dismiss.call(());}});
                evaluator.set(Some(current));current
            });
            let _=current.send(serde_json::json!({"busy":busy}));
        }));
        use_drop(move ||{if let Some(current)=*evaluator.peek(){let _=current.send(serde_json::json!({"stop":true}));}});
    }
    rsx!{}
}

#[cfg(test)]
#[derive(Clone,Copy)]
struct DraftProbe {draft:Signal<String>,editing:Signal<bool>,save:EventHandler<()>,begin:EventHandler<()>,cancel:EventHandler<()>,dismiss:EventHandler<()>,restore_focus:Signal<bool>}

#[cfg(test)]
mod tests {
    use super::*;
    use dioxus::dioxus_core::{VirtualDom,Mutations};
    use std::{rc::Rc,cell::RefCell};
    #[derive(Default)]
    struct Fixture {probe:Rc<RefCell<Option<DraftProbe>>>,state:RefCell<Option<Signal<ProjectNameState>>>,saved:RefCell<Vec<String>>}
    fn fixture()->Element {
        let data=consume_context::<Rc<Fixture>>();let output=data.clone();
        let rename=use_callback(move |request:RenameRequest|output.saved.borrow_mut().push(request.name));
        let state=use_signal(||ProjectNameState {owner:"owner".into(),name:"original".into(),busy:false,rename,edit_request:None});
        *data.state.borrow_mut()=Some(state);use_context_provider(||data.probe.clone());
        rsx!{ProjectNameEditor {state:state()}}
    }
    fn render(dom:&mut VirtualDom){dom.process_events();dom.render_immediate(&mut Mutations::default());}
    #[derive(Default)]
    struct LifetimeFixture {
        bridge:std::cell::Cell<Option<ProjectNameBridge>>,
        visible:std::cell::Cell<Option<Signal<bool>>>,
        second:std::cell::Cell<Option<Signal<bool>>>,
        header:std::cell::Cell<Option<Signal<Option<ProjectNameState>>>>,
        probe:Rc<RefCell<Option<DraftProbe>>>,
    }
    fn sibling_header_fixture()->Element {
        let data=consume_context::<Rc<LifetimeFixture>>();
        let bridge=use_project_name_bridge();
        let header=use_signal(||None::<ProjectNameState>);
        let visible=use_signal(||true);let second=use_signal(||false);
        data.bridge.set(Some(bridge));data.header.set(Some(header));data.visible.set(Some(visible));data.second.set(Some(second));
        use_context_provider(||data.probe.clone());
        rsx! {
            if let Some(state)=header() {ProjectNameEditor {key:"{state.owner}",state}}
            if visible() {SiblingEditorPublisher {key:"{second}",header,name:(if second(){"second"}else{"first"}).to_owned()}}
        }
    }
    #[component]
    fn SiblingEditorPublisher(header:Signal<Option<ProjectNameState>>,name:String)->Element {
        let session=use_signal(move ||Some(EditorSessionInfo {output_path:name.clone(),project:ProjectManifest::new(&name,1.0,30),
            asset_paths:vec![],source_aspect_ratio:None,recovery_notice:None,
            edit_revision:Some(EditorRevisionInfo {session_id:name,revision:"0".into()})}));
        let busy=use_signal(||false);let error=use_signal(String::new);
        let can_undo=use_signal(||false);let can_redo=use_signal(||false);let playing=use_signal(||false);let time=use_signal(||0.0);
        project_name::use_project_name_header(header,session,busy,error,can_undo,can_redo,playing,time);
        rsx!{}
    }
    #[test]
    fn sibling_header_rename_handles_survive_editor_unmount_and_reject_old_project_requests() {
        let data=Rc::new(LifetimeFixture::default());let mut dom=VirtualDom::new(sibling_header_fixture);
        dom.provide_root_context(data.clone());dom.rebuild_in_place();for _ in 0..4 {render(&mut dom);}
        let mut bridge=data.bridge.get().unwrap();let header=data.header.get().unwrap();
        let old=dom.in_runtime(||header.peek().as_ref().unwrap().clone());
        dom.in_runtime(||bridge.edit.set(true));for _ in 0..3 {render(&mut dom);}
        let probe=data.probe.borrow().unwrap();dom.in_runtime(||{assert!((probe.editing)());assert!(!(bridge.edit)());});
        let mut visible=data.visible.get().unwrap();
        dom.in_runtime(||visible.set(false));for _ in 0..3 {render(&mut dom);}
        dom.in_runtime(||{
            assert!(header.peek().is_none());assert!(!(bridge.edit)());
            // Header props retained by a pending event cannot reference the
            // destroyed editor's callback or signal.
            old.rename.call(RenameRequest {owner:old.owner.clone(),name:"Stale rename".into()});
            assert!(bridge.pending.peek().is_some());
        });
        let mut second=data.second.get().unwrap();dom.in_runtime(||{second.set(true);visible.set(true);});
        for _ in 0..5 {render(&mut dom);}
        dom.in_runtime(||{let state=header.peek();let state=state.as_ref().unwrap();
            assert_ne!(state.owner,old.owner);assert_eq!(state.name,"second");assert!(!state.busy);assert!(bridge.pending.peek().is_none());
        });
        let probe=data.probe.borrow().unwrap();dom.in_runtime(||assert!(!(probe.editing)()));
        dom.in_runtime(||bridge.edit.set(true));for _ in 0..3 {render(&mut dom);}
        let probe=data.probe.borrow().unwrap();dom.in_runtime(||assert!((probe.editing)()));
    }
    #[test]
    fn compact_name_button_opens_an_editor_and_cancel_restores_the_saved_name() {
        let data=Rc::new(Fixture::default());let mut dom=VirtualDom::new(fixture);
        dom.provide_root_context(data.clone());let initial=dom.rebuild_to_vec();render(&mut dom);
        assert!(!initial.edits.iter().any(|edit|matches!(edit,
            dioxus::dioxus_core::Mutation::SetAttribute {name:"value",..})),"No idle text field");
        let probe=data.probe.borrow().unwrap();dom.in_runtime(||probe.begin.call(()));render(&mut dom);
        let mut probe=data.probe.borrow().unwrap();dom.in_runtime(||{assert!((probe.editing)());probe.draft.set("unsaved".into());});render(&mut dom);
        let probe=data.probe.borrow().unwrap();dom.in_runtime(||probe.cancel.call(()));render(&mut dom);
        let probe=data.probe.borrow().unwrap();dom.in_runtime(||{assert!(!(probe.editing)());assert_eq!((probe.draft)(),"original");});
        assert!(data.saved.borrow().is_empty());
    }
    #[test]
    fn outside_dismiss_discards_the_draft_without_renaming_or_stealing_focus() {
        let data=Rc::new(Fixture::default());let mut dom=VirtualDom::new(fixture);
        dom.provide_root_context(data.clone());dom.rebuild_in_place();render(&mut dom);
        let probe=data.probe.borrow().unwrap();dom.in_runtime(||probe.begin.call(()));render(&mut dom);
        let mut probe=data.probe.borrow().unwrap();dom.in_runtime(||probe.draft.set("unsaved".into()));render(&mut dom);
        let probe=data.probe.borrow().unwrap();dom.in_runtime(||probe.dismiss.call(()));render(&mut dom);
        let probe=data.probe.borrow().unwrap();dom.in_runtime(||{
            assert!(!(probe.editing)());assert_eq!((probe.draft)(),"original");assert!(!(probe.restore_focus)());
        });assert!(data.saved.borrow().is_empty());
    }
    #[test]
    fn drafts_survive_background_updates_and_only_changed_nonempty_names_can_save() {
        let data=Rc::new(Fixture::default());let mut dom=VirtualDom::new(fixture);
        dom.provide_root_context(data.clone());dom.rebuild_in_place();render(&mut dom);
        let mut probe=data.probe.borrow().unwrap();
        dom.in_runtime(||{probe.draft.set("  My recording  ".into());probe.editing.set(true);});render(&mut dom);
        let mut state=data.state.borrow().unwrap();
        dom.in_runtime(||state.write().busy=true);render(&mut dom);
        let probe=data.probe.borrow().unwrap();dom.in_runtime(||{assert_eq!((probe.draft)(),"  My recording  ");probe.save.call(());});
        assert!(data.saved.borrow().is_empty());
        dom.in_runtime(||state.write().busy=false);render(&mut dom);
        let probe=data.probe.borrow().unwrap();dom.in_runtime(||probe.save.call(()));
        assert_eq!(&*data.saved.borrow(),&["My recording"]);
        for name in ["", "  ", "original"] {
            let mut probe=data.probe.borrow().unwrap();dom.in_runtime(||probe.draft.set(name.into()));render(&mut dom);
            let probe=data.probe.borrow().unwrap();dom.in_runtime(||probe.save.call(()));
        }
        assert_eq!(data.saved.borrow().len(),1);
        dom.in_runtime(||{let mut next=state.write();next.owner="new-owner".into();next.name="Other recording".into();});render(&mut dom);render(&mut dom);
        let probe=data.probe.borrow().unwrap();dom.in_runtime(||{assert_eq!((probe.draft)(),"Other recording");assert!(!(probe.editing)());});
    }
}
