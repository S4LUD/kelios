use super::*;

#[derive(Clone,Debug,Default,PartialEq,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Workflow {
    pub action:String,pub clip:Option<String>,pub script:Option<String>,pub guidance:Option<String>,
    pub engine:Option<String>,pub voice_mode:Option<String>,pub at:Option<String>,
    pub voice_id:Option<String>,pub story:Option<bool>,pub create_captions:Option<bool>,
    pub quality:Option<String>,pub enhancement_mode:Option<String>,pub noise_backend:Option<String>,
}
impl Workflow {
    pub fn title(&self)->&'static str {match self.action.as_str(){
        "voiceover"=>"Review voiceover", "generate_captions"=>"Generate captions", "sync_caption_words"=>"Sync words to audio",
        "enhance_voice"=>"Enhance voice", "import_media"=>"Import media", "import_audio"=>"Import audio",
        "import_subtitles"=>"Import captions", "import_recording"=>"Import recording", "import_canvas_pattern"=>"Import background image",
        "export_video"=>"Export video", "export_audio"=>"Export audio", "batch_export"=>"Export versions",
        "history"=>"Open history", "undo"=>"Undo", "redo"=>"Redo", "rename_project"=>"Rename project", _=>"Unavailable action",
    }}
}
#[derive(Clone,Copy)]
pub(super) struct WorkflowActions {pub open:EventHandler<Workflow>}
#[derive(Clone,Copy)]
pub(super) struct WorkflowDrafts {
    pub voice:Signal<Option<Workflow>>,pub generate_captions:Signal<bool>,
    pub enhance_track:Signal<Option<String>>,pub rename:Signal<bool>,
    pub caption_track:Signal<Option<String>>,
    pub export_quality:Signal<Option<String>>,pub batch_quality:Signal<Option<String>>,
    pub enhance_options:Signal<Option<(Option<String>,Option<String>)>>,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn use_editor_workflows(
    session:Signal<Option<EditorSessionInfo>>,mut error:Signal<String>,busy:Signal<bool>,
    can_undo:Signal<bool>,can_redo:Signal<bool>,mut selected:Signal<String>,
    tool:Signal<String>,panel_open:Signal<bool>,ai_open:Signal<bool>,
    mut export:Signal<bool>,mut voice:Signal<Option<Option<String>>>,mut word_sync:Signal<bool>,
    playing:Signal<bool>,mut playhead:Signal<f64>,
) -> Signal<bool> {
    let rename=use_context::<project_name_editor::ProjectNameBridge>().edit;
    let mut drafts=use_context_provider(move ||WorkflowDrafts {voice:Signal::new(None),generate_captions:Signal::new(false),enhance_track:Signal::new(None),rename,caption_track:Signal::new(None),export_quality:Signal::new(None),batch_quality:Signal::new(None),enhance_options:Signal::new(None)});
    let mut batch=use_signal(||false);
    let open=use_callback(move |request:Workflow|{
        if busy()||editor_commands::editor_edits_pending(){error.set("Wait for the current edit to save.".into());return;}
        let Some(active)=session.peek().clone() else{return;};
        if playing(){toggle_editor_preview(playing,playhead);}
        if let Some(id)=&request.clip {
            let exists=active.project.tracks.iter().flat_map(|t|&t.clips).any(|c|c.id==*id)
                ||active.project.transcripts.iter().flat_map(|t|&t.segments).any(|s|format!("caption-segment:{}",s.id)==*id);
            if !exists{error.set("The requested item changed. Ask for an updated action.".into());return;}
            selected.set(id.clone());
        }
        let show_panel=|name:&str,mut tool:Signal<String>,mut panel:Signal<bool>,mut ai:Signal<bool>|{tool.set(name.into());panel.set(true);ai.set(false);};
        match request.action.as_str() {
            "voiceover"=>{
                if let Some(at)=request.at.as_ref().and_then(|v|v.parse::<u64>().ok()) {playhead.set(at as f64/f64::from(active.project.timebase.ticks_per_second));}
                let caption=request.clip.as_ref().filter(|id|id.starts_with("caption-segment:")).cloned();
                drafts.voice.set(Some(request));voice.set(Some(caption));
            },
            "generate_captions"|"sync_caption_words"=>{
                drafts.caption_track.set(request.clip.as_ref().and_then(|id|active.project.tracks.iter().find(|t|t.clips.iter().any(|c|&c.id==id))).map(|t|t.id.clone()));
                if request.action=="generate_captions" {show_panel("captions",tool,panel_open,ai_open);drafts.generate_captions.set(true);}else{word_sync.set(true);}
            },
            "enhance_voice"=>{
                let track=request.clip.as_ref().and_then(|id|active.project.tracks.iter().find(|t|t.clips.iter().any(|c|&c.id==id))).map(|t|t.id.clone()).unwrap_or_default();
                drafts.enhance_options.set(Some((request.enhancement_mode,request.noise_backend)));
                drafts.enhance_track.set(Some(track));show_panel("audio",tool,panel_open,ai_open);
            },
            "import_media"|"import_audio"|"import_recording"|"import_canvas_pattern"=>{
                let kind=match request.action.as_str(){"import_audio"=>"audio","import_recording"=>"recording_track","import_canvas_pattern"=>"canvas_pattern",_=>"media"};
                submit_editor_asset_import(kind,session,busy,error,can_undo,can_redo);
            },
            "import_subtitles"=>submit_editor_transcript_import(session,busy,error,can_undo,can_redo),
            "export_video"=>{drafts.export_quality.set(request.quality);export.set(true);},
            "export_audio"=>if let Some(id)=request.clip {narration_creator::export_voice_clip(id,session,error);},
            "batch_export"=>{drafts.batch_quality.set(request.quality);batch.set(true);},
            "history"=>show_panel("history",tool,panel_open,ai_open),
            "undo"|"redo"=>{
                let command=if request.action=="undo"{"undo_editor_edit"}else{"redo_editor_edit"};
                editor_commands::submit_editor_history_action(command,session,busy,error,can_undo,can_redo,selected);
            },
            "rename_project"=>drafts.rename.set(true),
            _=>error.set("This editor action is unavailable.".into()),
        }
    });
    use_context_provider(||WorkflowActions {open});
    batch
}

#[component]
pub(super) fn WorkflowButtons(
    workflows:Vec<Workflow>,revision:Option<EditorRevisionInfo>,current:Option<EditorRevisionInfo>,
    disabled:bool,
) -> Element {
    let actions=try_consume_context::<WorkflowActions>();
    let stale=revision.is_none()||revision!=current;
    rsx!{if !workflows.is_empty(){div {class:"editor-ai-review",aria_label:"Suggested editor actions",
        for (index,workflow) in workflows.into_iter().enumerate() {
            button {key:"{index}",class:"editor-ai-secondary",disabled:disabled||stale||actions.is_none(),
                title:if stale{"Project changed; request an updated action."}else{"Open the existing controls to review and continue."},
                onclick:{let request=workflow.clone();move |_|{if let Some(actions)=actions {actions.open.call(request.clone());}}},"{workflow.title()}"}
        }
        if stale {small {"Project changed. Ask for updated actions."}}
    }}}
}
