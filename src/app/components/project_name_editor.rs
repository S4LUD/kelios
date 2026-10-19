use super::*;

#[derive(Clone,PartialEq)]
pub(super) struct ProjectNameState {
    pub owner:String,
    pub name:String,
    pub busy:bool,
    pub rename:EventHandler<String>,
}

#[component]
pub(super) fn ProjectNameEditor(state:ProjectNameState)->Element {
    let mut draft=use_signal(||state.name.clone());
    let mut editing=use_signal(||false);
    let mut restore_focus=use_signal(||false);
    let identity=(state.owner.clone(),state.name.clone());
    use_effect(use_reactive!(|(identity,)|{
        draft.set(identity.1.clone());editing.set(false);
    }));
    let changed=draft.read().trim()!=state.name;
    let save=use_callback({let state=state.clone();move |():()|{
        if state.busy{return;}
        if !changed {editing.set(false);restore_focus.set(true);return;}
        if !draft.read().trim().is_empty(){state.rename.call(draft.read().trim().to_owned());}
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
        let rename=use_callback(move |name:String|output.saved.borrow_mut().push(name));
        let state=use_signal(||ProjectNameState {owner:"owner".into(),name:"original".into(),busy:false,rename});
        *data.state.borrow_mut()=Some(state);use_context_provider(||data.probe.clone());
        rsx!{ProjectNameEditor {state:state()}}
    }
    fn render(dom:&mut VirtualDom){dom.process_events();dom.render_immediate(&mut Mutations::default());}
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
