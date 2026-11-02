const CHAT_BYTES:u64=32*1024*1024;
static CHAT_FILES:Mutex<()>=Mutex::new(());

#[derive(Clone,Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
struct SavedChatThoughts {
    mentions:Vec<editor_ai_timeline_mentions::TimelineMention>,
    history_id:String,text:String,tools:Vec<AiToolActivity>,rounds:Vec<AiResponseRound>,
    open_rounds:Vec<u32>,failure:Option<String>,
}
type SavedChatMessage=(String,String,SavedChatThoughts);
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct ChatDocument {format:String,version:u32,messages:Vec<SavedChatMessage>}
impl Default for ChatDocument {
    fn default()->Self {Self {format:"kelios-chat-history".into(),version:1,messages:Vec::new()}}
}
impl ChatDocument {
    fn validate(&self)->Result<(),String> {
        if self.format!="kelios-chat-history"||self.version!=1{return Err("This is not a supported Kelios chat history file.".into());}
        if self.messages.len()>10000{return Err("Chat history is too large. Existing saved history was kept.".into());}
        let mut ids=std::collections::HashSet::new();
        let valid_tools=|tools:&[AiToolActivity]|tools.len()<=32&&tools.iter().all(|t|!t.name.is_empty()&&t.name.len()<=80&&t.thinking_offset<=16384&&t.name.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||b==b'_'));
        for (role,text,t) in &self.messages {
            if !matches!(role.as_str(),"user"|"assistant")||text.len()>if role=="user"{32768}else{16384}||t.text.len()>16384
                ||t.history_id.is_empty()||t.history_id.len()>128||!t.history_id.bytes().all(|b|b.is_ascii_alphanumeric()||b"-_.".contains(&b))||!ids.insert(&t.history_id)
                ||!valid_tools(&t.tools)||t.rounds.len()>8||t.open_rounds.len()>8||t.open_rounds.iter().any(|id|*id>7)
                ||t.failure.as_ref().is_some_and(|e|e.len()>4096)
                ||!editor_ai_timeline_mentions::valid(&t.mentions)
                ||t.rounds.iter().enumerate().any(|(i,r)|r.id as usize!=i||r.text.len()>16384||r.thinking.len()>16384||!valid_tools(&r.tool_activity))
                ||t.rounds.iter().map(|r|r.tool_activity.len()).sum::<usize>()>32 {
                return Err("Chat history contains invalid or oversized messages. Existing history was kept.".into());
            }
        }
        Ok(())
    }
    fn merge(&mut self,messages:Vec<SavedChatMessage>,import:bool) {
        let mut positions=self.messages.iter().enumerate().map(|(i,(_,_,t))|(t.history_id.clone(),i)).collect::<BTreeMap<_,_>>();
        for mut message in messages {
            if let Some(&i)=positions.get(&message.2.history_id) {
                if !import {self.messages[i]=message;continue;}
                let mut old=self.messages[i].clone();let mut incoming=message.clone();
                old.2.open_rounds.clear();incoming.2.open_rounds.clear();
                if serde_json::to_vec(&old).ok()==serde_json::to_vec(&incoming).ok(){continue;}
                message.2.history_id=uuid::Uuid::new_v4().to_string();
            }
            positions.insert(message.2.history_id.clone(),self.messages.len());self.messages.push(message);
        }
    }
}
#[derive(Serialize)]
struct ChatHistoryPage {messages:Vec<SavedChatMessage>,has_earlier:bool}
fn chat_page(doc:ChatDocument,before:Option<&str>)->Result<ChatHistoryPage,String> {
    let end=match before {Some(id)=>doc.messages.iter().position(|(_,_,t)|t.history_id==id).ok_or("Earlier chat messages are unavailable.")?,None=>doc.messages.len()};
    let start=end.saturating_sub(128);
    Ok(ChatHistoryPage {messages:doc.messages.into_iter().skip(start).take(end-start).collect(),has_earlier:start>0})
}
fn chat_document(path:&Path)->Result<ChatDocument,String> {
    match path.symlink_metadata() {Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(ChatDocument::default()),Err(_)=>return Err("Local chat history could not be read. The file was kept unchanged.".into()),Ok(_)=>{}}
    let bytes=editor_read_bounded(path,CHAT_BYTES)?;
    let doc:ChatDocument=serde_json::from_slice(&bytes).map_err(|_|"Saved chat history could not be read. The file was kept unchanged.")?;
    doc.validate()?;Ok(doc)
}
fn chat_write(path:&Path,doc:&ChatDocument)->Result<(),String> {
    doc.validate()?;
    let bytes=serde_json::to_vec(doc).map_err(|_|"Could not encode chat history.")?;
    if bytes.len() as u64>CHAT_BYTES{return Err("Chat history is too large to save. Existing history was kept.".into());}
    std::fs::create_dir_all(path.parent().ok_or("Chat storage is unavailable.")?).map_err(|_|"Could not create local chat storage.")?;
    editor_atomic_write(path,&bytes).map_err(|_|"Could not save chat history on this device. Existing saved history was kept.".into())
}
fn chat_location(app:&tauri::AppHandle,window:&tauri::WebviewWindow,session_id:&str)->Result<(PathBuf,PathBuf),String> {
    if !editor_proposal_caller_allowed(window){return Err("Trusted editor required.".into());}
    let state:State<AppState>=app.state();let _coordinator=state.20.lock().unwrap();
    let session=state.10.lock().unwrap();let session=session.as_ref().ok_or("Open a project first.")?;
    if session.edit_revision.session_id!=session_id{return Err("The opened project changed. Chat history was not modified.".into());}
    let project=std::fs::canonicalize(&session.output_path).map_err(|_|"The opened project is unavailable.")?;
    let key=editor_digest(project.to_string_lossy().as_bytes());
    let root=app.path().app_local_data_dir().map_err(|_|"Local chat storage is unavailable.")?.join("assistant-history");
    if root.symlink_metadata().is_ok_and(|m|editor_is_link(&m)){return Err("Linked chat storage is not supported.".into());}
    Ok((root.join(format!("{key}.json")),project))
}

#[tauri::command]
async fn get_editor_ai_chat_history(session_id:String,before:Option<String>,app:tauri::AppHandle,window:tauri::WebviewWindow)->OpResult<ChatHistoryPage> {
    let result=tauri::async_runtime::spawn_blocking(move||{
        let _files=CHAT_FILES.lock().unwrap();let (path,_)=chat_location(&app,&window,&session_id)?;
        chat_page(chat_document(&path)?,before.as_deref())
    }).await;
    match result {Ok(Ok(page))=>OpResult::ok(page),Ok(Err(e))=>OpResult::err(e),Err(_)=>OpResult::err("Could not load local chat history.")}
}
#[tauri::command]
async fn save_editor_ai_chat_history(session_id:String,messages:Vec<SavedChatMessage>,app:tauri::AppHandle,window:tauri::WebviewWindow)->OpResult<()> {
    let result=tauri::async_runtime::spawn_blocking(move||{
        let _files=CHAT_FILES.lock().unwrap();let (path,_)=chat_location(&app,&window,&session_id)?;
        let update=ChatDocument {messages,..Default::default()};update.validate()?;
        let mut doc=chat_document(&path)?;doc.merge(update.messages,false);chat_write(&path,&doc)
    }).await;
    match result {Ok(Ok(()))=>OpResult::ok(()),Ok(Err(e))=>OpResult::err(e),Err(_)=>OpResult::err("Could not save local chat history.")}
}
#[tauri::command]
async fn export_editor_ai_chat_history(session_id:String,app:tauri::AppHandle,window:tauri::WebviewWindow)->OpResult<bool> {
    let result=tauri::async_runtime::spawn_blocking(move||->Result<bool,String>{
        chat_location(&app,&window,&session_id)?;
        let Some(destination)=rfd::FileDialog::new().set_title("Export chat history").add_filter("Kelios chat history",&["json"]).set_file_name("Kelios Chat.kelios-chat.json").save_file() else{return Ok(false);};
        let _files=CHAT_FILES.lock().unwrap();let (path,project)=chat_location(&app,&window,&session_id)?;
        let folder=if project.is_dir(){project.clone()}else{project.parent().ok_or("Project folder unavailable.")?.to_path_buf()};
        let resolved=destination.canonicalize().unwrap_or_else(|_|destination.clone());
        if resolved==project||destination.exists()&&resolved.starts_with(&folder){return Err("Choose a new chat-history file without replacing project media or metadata.".into());}
        chat_write(&destination,&chat_document(&path)?)?;Ok(true)
    }).await;
    match result {Ok(Ok(done))=>OpResult::ok(done),Ok(Err(e))=>OpResult::err(e),Err(_)=>OpResult::err("Could not export chat history.")}
}
#[tauri::command]
async fn import_editor_ai_chat_history(session_id:String,app:tauri::AppHandle,window:tauri::WebviewWindow)->OpResult<Option<ChatHistoryPage>> {
    let result=tauri::async_runtime::spawn_blocking(move||->Result<Option<ChatHistoryPage>,String>{
        chat_location(&app,&window,&session_id)?;
        let Some(source)=rfd::FileDialog::new().set_title("Import chat history into this project").add_filter("Kelios chat history",&["json"]).pick_file() else{return Ok(None);};
        let imported=chat_document(&source)?;
        let _files=CHAT_FILES.lock().unwrap();let (path,_)=chat_location(&app,&window,&session_id)?;
        let mut doc=chat_document(&path)?;doc.merge(imported.messages,true);chat_write(&path,&doc)?;
        Ok(Some(chat_page(doc,None)?))
    }).await;
    match result {Ok(Ok(page))=>OpResult::ok(page),Ok(Err(e))=>OpResult::err(e),Err(_)=>OpResult::err("Could not import chat history.")}
}

#[cfg(test)]
mod chat_history_tests {
    use super::*;
    #[test]
    fn timeline_mentions_round_trip_as_history_without_granting_authority() {
        let root=tempfile::tempdir().unwrap();let path=root.path().join("chat.json");
        let mention=editor_ai_timeline_mentions::TimelineMention{id:"caption-segment:old-id".into(),label:"Caption 1".into()};
        let mut doc=ChatDocument::default();
        doc.messages.push(("user".into(),"Edit @Caption 1".into(),SavedChatThoughts{history_id:"user-mention".into(),mentions:vec![mention],..Default::default()}));
        chat_write(&path,&doc).unwrap();
        let restored=chat_document(&path).unwrap();assert_eq!(restored.messages[0].2.mentions[0].id,"caption-segment:old-id");
        let mut wire=serde_json::to_value(&restored).unwrap();
        wire["messages"][0][2]["mentions"][0]["approved"]=serde_json::json!(true);
        assert!(serde_json::from_value::<ChatDocument>(wire).is_err());
        doc.messages[0].2.mentions[0].label="C:\\private\\recording.mp4".into();assert!(doc.validate().is_err());
    }
    fn message(id:&str,text:&str)->SavedChatMessage {
        ("assistant".into(),text.into(),SavedChatThoughts {history_id:id.into(),text:"Checking the timeline".into(),
            tools:vec![AiToolActivity {name:"get_clips".into(),thinking_offset:0,finished:true}],..Default::default()})
    }
    #[test]
    fn local_chat_history_restores_activity_and_merges_updates_without_losing_old_pages() {
        let root=tempfile::tempdir().unwrap();let path=root.path().join("local-device/history.json");
        let mut doc=ChatDocument::default();doc.merge((0..140).map(|i|message(&format!("turn-{i}"),&format!("Reply {i}"))).collect(),false);
        chat_write(&path,&doc).unwrap();
        let page=chat_page(chat_document(&path).unwrap(),None).unwrap();
        assert_eq!(page.messages.len(),128);assert!(page.has_earlier);assert_eq!(page.messages[0].2.history_id,"turn-12");
        assert_eq!(page.messages[0].2.tools[0].name,"get_clips");
        let older=chat_page(chat_document(&path).unwrap(),Some(&page.messages[0].2.history_id)).unwrap();
        assert_eq!(older.messages.len(),12);assert!(!older.has_earlier);
        doc.merge(vec![message("turn-139","Finished reply")],false);chat_write(&path,&doc).unwrap();
        let restored=chat_document(&path).unwrap();assert_eq!(restored.messages.len(),140);assert_eq!(restored.messages[139].1,"Finished reply");
        assert!(!root.path().join("another-device/history.json").exists());
    }
    #[test]
    fn local_chat_history_portable_import_deduplicates_and_cannot_restore_permissions_or_handles() {
        let exported=ChatDocument {messages:vec![message("one","Hello")],..Default::default()};
        let bytes=serde_json::to_vec(&exported).unwrap();
        let mut imported:ChatDocument=serde_json::from_slice(&bytes).unwrap();imported.validate().unwrap();
        let again:ChatDocument=serde_json::from_slice(&bytes).unwrap();imported.merge(again.messages,true);
        assert_eq!(imported.messages.len(),1);
        let mut expanded=message("one","Hello");expanded.2.open_rounds.push(0);imported.merge(vec![expanded],true);
        assert_eq!(imported.messages.len(),1,"Expanding thoughts is not a new conversation");
        imported.merge(vec![message("one","Different imported conversation")],true);
        assert_eq!(imported.messages.len(),2);assert_ne!(imported.messages[0].2.history_id,imported.messages[1].2.history_id);
        for field in ["response_id","approval_token","api_key","proposal","workflows"] {
            let mut hostile=serde_json::to_value(&exported).unwrap();hostile["messages"][0][2][field]=serde_json::json!("never execute");
            assert!(serde_json::from_value::<ChatDocument>(hostile).is_err(),"{field}");
        }
        let mut hostile=serde_json::to_value(&exported).unwrap();hostile["messages"][0][0]=serde_json::json!("system");
        assert!(serde_json::from_value::<ChatDocument>(hostile).unwrap().validate().is_err());
    }
    #[test]
    fn local_chat_history_rejects_invalid_updates_without_overwriting_saved_data() {
        let root=tempfile::tempdir().unwrap();let path=root.path().join("history.json");
        let mut doc=ChatDocument {messages:vec![message("one","Keep this")],..Default::default()};chat_write(&path,&doc).unwrap();
        let before=std::fs::read(&path).unwrap();
        doc.messages[0].1="x".repeat(16385);assert!(chat_write(&path,&doc).is_err());
        assert_eq!(std::fs::read(&path).unwrap(),before);
        doc.messages[0].1="keep".into();doc.messages[0].2.failure=Some("Response interrupted before completion.".into());
        chat_write(&path,&doc).unwrap();assert!(chat_document(&path).unwrap().messages[0].2.failure.is_some());
    }
}
