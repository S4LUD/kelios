use super::*;
use project_name_editor::ProjectNameState;

#[derive(Deserialize)]
struct RenameResponse {ok:bool,data:Option<EditorSessionInfo>,error:Option<String>}

fn same_project(current:Option<&EditorSessionInfo>,expected:&EditorSessionInfo)->bool {
    current.is_some_and(|current|current.output_path==expected.output_path&&current.native_session_id()==expected.native_session_id())
}

pub(super) fn use_project_name_header(
    mut header:Signal<Option<ProjectNameState>>,mut session:Signal<Option<EditorSessionInfo>>,
    busy:Signal<bool>,mut error:Signal<String>,can_undo:Signal<bool>,can_redo:Signal<bool>,
    playing:Signal<bool>,playhead:Signal<f64>,
) {
    let mut renaming=use_signal(||false);
    let mut bridge=use_context::<project_name_editor::ProjectNameBridge>();
    let mut published_owner=use_signal(String::new);
    let rename=use_callback(move |name:String|{
        if busy()||renaming(){return;}
        let Some(expected)=session.peek().clone() else{return;};
        if name.trim().is_empty()||name.trim()==expected.project.project_id{return;}
        if playing(){toggle_editor_preview(playing,playhead);}
        renaming.set(true);error.set(String::new());
        spawn(async move {
            let _transaction=editor_commands::wait_for_editor_edits().await;
            if !same_project(session.peek().as_ref(),&expected){renaming.set(false);return;}
            let revision=session.peek().as_ref().and_then(|current|current.edit_revision.clone());
            let Some(revision)=revision else{error.set("Reopen this project before renaming it.".into());renaming.set(false);return;};
            let args=serde_wasm_bindgen::to_value(&serde_json::json!({"name":name.trim(),"expectedRevision":revision})).unwrap();
            let result=serde_wasm_bindgen::from_value::<RenameResponse>(invoke("rename_editor_project",args).await);
            if !same_project(session.peek().as_ref(),&expected){renaming.set(false);return;}
            match result {
                Ok(RenameResponse {ok:true,data:Some(next),..})=>{
                    editor_commands::rebind_renamed_project(&expected.output_path,&next.output_path,expected.native_session_id());
                    session.set(Some(next));
                    editor_commands::refresh_editor_history_state(can_undo,can_redo).await;
                }
                Ok(reply)=>error.set(reply.error.unwrap_or_else(||"Could not rename this project.".into())),
                Err(_)=>error.set("Unexpected project rename response. Reopen the project to check its current name.".into()),
            }
            renaming.set(false);
        });
    });
    use_effect(move ||{
        let request=bridge.pending.read().clone();
        if let Some(request)=request {
            bridge.pending.set(None);
            if session.peek().as_ref().is_some_and(|active|request.owner==format!("{}:{:?}",active.output_path,active.native_session_id())) {
                rename.call(request.name);
            }
        }
    });
    use_effect(move ||{
        let next=session.read().as_ref().map(|active|ProjectNameState {
            owner:format!("{}:{:?}",active.output_path,active.native_session_id()),name:active.project.project_id.clone(),
            busy:busy()||renaming()||active.edit_revision.is_none(),rename:bridge.submit,edit_request:Some(bridge.edit),
        });
        published_owner.set(next.as_ref().map(|state|state.owner.clone()).unwrap_or_default());
        if *header.peek()!=next {header.set(next);}
    });
    use_drop(move ||{
        let owner=published_owner.peek().clone();
        if header.peek().as_ref().is_some_and(|current|current.owner==owner) {
            header.set(None);bridge.edit.set(false);
        }
        if bridge.pending.peek().as_ref().is_some_and(|request|request.owner==owner) {bridge.pending.set(None);}
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn background_edits_keep_owner_but_switching_or_reopening_does_not() {
        let project=EditorSessionInfo {output_path:"demo".into(),project:ProjectManifest::new("demo",1.0,30),
            asset_paths:vec![],source_aspect_ratio:None,recovery_notice:None,
            edit_revision:Some(EditorRevisionInfo {session_id:"session".into(),revision:"0".into()})};
        let mut next=project.clone();next.edit_revision.as_mut().unwrap().revision="1".into();
        assert!(same_project(Some(&next),&project));
        next.output_path="other".into();assert!(!same_project(Some(&next),&project));
        next=project.clone();next.edit_revision.as_mut().unwrap().session_id="reopened".into();
        assert!(!same_project(Some(&next),&project));assert!(!same_project(None,&project));
    }
}
