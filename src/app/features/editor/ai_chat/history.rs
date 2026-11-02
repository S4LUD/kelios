use super::*;
use std::{cell::{Cell,RefCell},rc::Rc};

#[derive(Clone,Copy)]
pub(in super::super) struct HistoryActions {
    pub(in super::super) action:Signal<Option<String>>,
    pub(in super::super) busy:Signal<bool>,
    pub(in super::super) has_messages:Signal<bool>,
}
#[derive(Deserialize)]
struct Page {messages:Vec<(String,String,Thoughts)>,has_earlier:bool}
type Entry=(String,Vec<(String,String,Thoughts)>,bool);
async fn pause(ms:i32) {
    let promise=js_sys::Promise::new(&mut|resolve,_|{
        if let Some(window)=web_sys::window() {
            if window.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve,ms).is_ok(){return;}
        }
        let _=resolve.call0(&wasm_bindgen::JsValue::NULL);
    });
    let _=wasm_bindgen_futures::JsFuture::from(promise).await;
}

fn snapshot(state:ChatSignals)->Vec<(String,String,Thoughts)> {
    let mut saved=state.messages.peek().clone();
    let pending=state.pending_message.peek().clone();
    if !pending.is_empty() {
        let reason=if state.error.peek().is_empty(){"Response interrupted before completion.".into()}else{state.error.peek().clone()};
        saved.push(("user".into(),pending,Thoughts {history_id:state.history_user_id.peek().clone(),mentions:state.pending_mentions.peek().clone(),failure:Some(reason.clone()),..Default::default()}));
        let (text,mut thoughts)=state.failed_response.peek().clone().unwrap_or_else(||(state.streaming_text.peek().clone(),Thoughts {
            text:state.streaming_thinking.peek().clone(),tools:state.streaming_tools.peek().clone(),rounds:state.streaming_rounds.peek().clone(),open_rounds:state.expanded_rounds.peek().clone(),..Default::default()}));
        thoughts.history_id=state.history_assistant_id.peek().clone();thoughts.failure=Some(reason);thoughts.response_id=None;
        saved.push(("assistant".into(),text,thoughts));
    }
    saved
}

pub(super) fn use_project_history(mut state:ChatSignals)->(Signal<String>,Signal<bool>,EventHandler<()>) {
    let mut controls=use_context::<HistoryActions>();
    let mut notice=use_signal(String::new);
    let mut earlier=use_signal(||false);
    let mut transfer=use_signal(||false);
    let disposed=use_hook(||Rc::new(Cell::new(false)));
    let queue=use_hook(||Rc::new(RefCell::new(None::<Entry>)));
    let writing=use_hook(||Rc::new(Cell::new(false)));
    let owner=use_hook(||Rc::new(RefCell::new(String::new())));
    let first_visible=use_hook(||Rc::new(RefCell::new(String::new())));
    let last_pending=use_hook(||Rc::new(RefCell::new(String::new())));
    let save_error=use_hook(||Rc::new(RefCell::new(String::new())));
    let drop_disposed=disposed.clone();use_drop(move||drop_disposed.set(true));
    let load_owner=owner.clone();let load_disposed=disposed.clone();
    use_effect(move||{
        let id=state.session.read().as_ref().and_then(|s|s.native_session_id()).unwrap_or_default();
        if *load_owner.borrow()==id {return;}
        *load_owner.borrow_mut()=id.clone();state.history_ready.set(false);earlier.set(false);notice.set(String::new());
        if id.is_empty(){return;}
        let current=load_owner.clone();let disposed=load_disposed.clone();
        spawn(async move {
            let result=call::<Page>("get_editor_ai_chat_history",serde_json::json!({"sessionId":id,"before":null})).await;
            if disposed.get()||*current.borrow()!=id{return;}
            match result {
                Ok(page)=>{earlier.set(page.has_earlier);state.messages.set(page.messages);state.history_start.set(0);}
                Err(e)=>notice.set(e),
            }
            state.history_ready.set(true);
        });
    });
    use_effect(move||{
        controls.busy.set(!(state.history_ready)()||(state.running)()||transfer());
        controls.has_messages.set(!state.messages.read().is_empty()||!state.pending_message.read().is_empty());
    });
    let save_queue=queue.clone();let save_writing=writing.clone();let save_disposed=disposed.clone();let save_owner=owner.clone();
    use_effect(move||{
        // Track visible updates; the writer coalesces streamed tokens instead
        // of writing once per token. Completion and a new turn save promptly.
        let _=(&*state.messages.read(),&*state.pending_message.read(),&*state.pending_mentions.read(),&*state.streaming_text.read(),&*state.streaming_thinking.read(),&*state.streaming_tools.read(),&*state.streaming_rounds.read(),&*state.failed_response.read(),&*state.expanded_rounds.read(),&*state.error.read());
        if !(state.history_ready)()||transfer(){return;}
        let entries=snapshot(state);if entries.is_empty(){return;}
        let first=entries[0].2.history_id.clone();
        if state.messages.peek().len()==128&&!first_visible.borrow().is_empty()&&*first_visible.borrow()!=first{earlier.set(true);}
        *first_visible.borrow_mut()=first;
        let pending=state.history_user_id.peek().clone();
        let urgent=!*state.running.peek()||*last_pending.borrow()!=pending;
        *last_pending.borrow_mut()=pending;
        *save_queue.borrow_mut()=Some((save_owner.borrow().clone(),entries,urgent));
        if save_writing.replace(true){return;}
        let queue=save_queue.clone();let writing=save_writing.clone();let disposed=save_disposed.clone();let owner=save_owner.clone();
        let save_error=save_error.clone();
        wasm_bindgen_futures::spawn_local(async move {
            loop {
                let next=queue.borrow_mut().take();let Some(mut entry)=next else{break;};
                if !entry.2 {
                    pause(1000).await;
                    if let Some(latest)=queue.borrow_mut().take(){entry=latest;}
                }
                if disposed.get(){break;}
                let response=call::<()>("save_editor_ai_chat_history",serde_json::json!({"sessionId":entry.0,"messages":entry.1})).await;
                if !disposed.get()&&*owner.borrow()==entry.0 {
                    match response {
                        Err(e)=>{*save_error.borrow_mut()=e.clone();notice.set(e);}
                        Ok(())=>{if !save_error.borrow().is_empty()&&*notice.peek()==*save_error.borrow(){notice.set(String::new());}save_error.borrow_mut().clear();}
                    }
                }
            }
            writing.set(false);
        });
    });
    let action_writing=writing.clone();let action_owner=owner.clone();let action_disposed=disposed.clone();
    use_effect(move||{
        let Some(action)=(controls.action)() else{return;};controls.action.set(None);
        if (controls.busy)(){return;}
        transfer.set(true);notice.set(String::new());
        let writing=action_writing.clone();let owner=action_owner.clone();let id=owner.borrow().clone();let disposed=action_disposed.clone();
        spawn(async move {
            while writing.get(){pause(10).await;if disposed.get(){return;}}
            let response=async {
                call::<()>("save_editor_ai_chat_history",serde_json::json!({"sessionId":id,"messages":snapshot(state)})).await?;
                if action=="export" {
                    let _:bool=call("export_editor_ai_chat_history",serde_json::json!({"sessionId":id})).await?;
                }else if action=="import" {
                    let page=call::<Option<Page>>("import_editor_ai_chat_history",serde_json::json!({"sessionId":id})).await?;
                    if let Some(mut page)=page {
                        if disposed.get()||*owner.borrow()!=id{return Ok::<(),String>(());}
                        let existing=state.messages.peek().clone();
                        for (_,_,thoughts) in &mut page.messages {
                            thoughts.response_id=existing.iter().find(|(_,_,old)|old.history_id==thoughts.history_id).and_then(|(_,_,old)|old.response_id.clone());
                        }
                        earlier.set(page.has_earlier);state.messages.set(page.messages);state.history_start.set(0);
                        state.pending_message.set(String::new());state.failed_response.set(None);state.error.set(String::new());
                    }
                }
                Ok(())
            }.await;
            if disposed.get()||*owner.borrow()!=id{return;}
            if let Err(e)=response {notice.set(e);}
            transfer.set(false);
        });
    });
    let load_earlier=use_callback(move|()|{
        if (controls.busy)()||!earlier(){return;}
        transfer.set(true);
        let id=owner.borrow().clone();let before=state.messages.peek().first().map(|(_,_,t)|t.history_id.clone());
        spawn(async move {
            let response=call::<Page>("get_editor_ai_chat_history",serde_json::json!({"sessionId":id,"before":before})).await;
            if state.session.peek().as_ref().and_then(|s|s.native_session_id()).as_deref()!=Some(id.as_str()){return;}
            match response {
                Ok(mut page)=>{earlier.set(page.has_earlier);let start=state.history_start.peek().saturating_add(page.messages.len());state.history_start.set(start);page.messages.extend(state.messages.peek().clone());state.messages.set(page.messages);}
                Err(e)=>notice.set(e),
            }
            transfer.set(false);
        });
    });
    (notice,earlier,load_earlier)
}
