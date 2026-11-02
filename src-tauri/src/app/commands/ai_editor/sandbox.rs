use super::*;

pub(super) struct AiPlanEngine {
    pub(super) timeline_memory: Arc<Mutex<editor_ai_timeline_memory::TimelineMemory>>,
    pub(super) creator:Arc<Mutex<editor_ai_creator::CreatorContext>>,
    pub(super) base: ProjectManifest,
    pub(super) candidate: ProjectManifest,
    pub(super) permission: kelios_ai_contract::ReadPermission,
    pub(super) approved_words: std::collections::HashSet<String>,
    pub(super) calls: Vec<EditorAiToolCall>,
    pub(super) workflows: Vec<kelios_ai_contract::EditorWorkflow>,
    pub(super) visuals:editor_ai_visual::VisualReader,
    pub(super) store: EditorTransactionStore,
    pub(super) folder: String,
    pub(super) id: String,
    pub(super) fingerprint: String,
    pub(super) _source_leases: Vec<std::fs::File>,
    pub(super) render_cache: std::cell::RefCell<BTreeMap<String, Vec<u8>>>,
}
impl AiPlanEngine {
    pub(super) fn dispatch(
        &mut self,
        call: ai_connection::planner::ToolCall,
        cancel: &AtomicBool,
    ) -> Result<serde_json::Value, String> {
        let validated = kelios_ai_contract::validate_call(&call.name, call.arguments.clone())?;
        match &validated {
            kelios_ai_contract::ValidatedCall::CleanupScan(args) => {
                let result=self.creator.lock().unwrap().scan(&self.base,&self.store.assets,args,cancel);
                return Ok(result.unwrap_or_else(|error|serde_json::json!({"tool_error":error,"executed":false})));
            }
            kelios_ai_contract::ValidatedCall::StylePresets(args) => {
                let result=self.creator.lock().unwrap().list(args,cancel);
                return Ok(result.unwrap_or_else(|error|serde_json::json!({"tool_error":error,"executed":false})));
            }
            kelios_ai_contract::ValidatedCall::StyleApply(args)=>{
                let mut creator=self.creator.lock().unwrap();
                let Some(preset)=creator.presets.get(&args.id.0).cloned()else{
                    return Ok(serde_json::json!({"tool_error":"Read get_style_presets and use a returned ID before applying a style.","executed":false}));
                };
                creator.applied_presets.insert(args.id.0.clone(),preset);
            }
            kelios_ai_contract::ValidatedCall::CleanupRemove(args) if args.candidates.iter().any(|id|!self.creator.lock().unwrap().candidates.contains_key(&id.0))=>
                return Ok(serde_json::json!({"tool_error":"Run get_cleanup_candidates and use only its returned IDs.","executed":false})),
            _=>{}
        }
        if let kelios_ai_contract::ValidatedCall::InspectVisuals(args)=validated {
            return Ok(match self.visuals.inspect(args,&self.base,&self.store.assets,cancel){
                Ok(result)=>result,
                Err(reason)=>serde_json::json!({"visual_error":reason,"new_images":0,"saved_project_changed":false}),
            });
        }
        if let kelios_ai_contract::ValidatedCall::OpenWorkflow(args)=&validated {
            if args.action=="sync_caption_words" {
                if self.calls.iter().any(|old|old.name==call.name&&old.arguments==call.arguments) {
                    return Ok(serde_json::json!({"word_sync_ready":true,"already_synced":true,"saved_project_changed":false,"next_tool":"get_caption_segments"}));
                }
            }else {
            kelios_ai_contract::validate_workflow(&self.candidate,&args)?;
            if self.workflows.len()>=8{return Err("too many workflow requests; choose at most eight".into());}
            let serialized=serde_json::to_value(&args).map_err(|_|"invalid workflow")?;
            if !self.workflows.iter().any(|old|serde_json::to_value(old).ok().as_ref()==Some(&serialized)) {self.workflows.push(args.clone());}
            return Ok(serde_json::json!({"workflow_prepared":true,"requires_user_click":true,"started":false,"saved_project_changed":false}));
            }
        }
        let read = kelios_ai_contract::capabilities()
            .iter()
            .find(|c| c.name == call.name)
            .is_some_and(|c| c.access == kelios_ai_contract::Access::Read);
        if read {
            if self.calls.is_empty() {
                if let Some(result) = self.timeline_memory.lock().unwrap().get(&call, &self.permission) {
                    return Ok(result);
                }
            }
            if let kelios_ai_contract::ValidatedCall::Fonts(a)=&validated {
                let fonts=kelios_encode::system_font_families();
                return Ok(serde_json::json!({"total":fonts.len(),"offset":a.offset,"items":fonts.into_iter().skip(a.offset).take(a.limit).collect::<Vec<_>>()}));
            }
            let mut project = self.candidate.clone();
            let mut permission = kelios_ai_contract::ReadPermission {project_transcripts:self.permission.project_transcripts,..Default::default()};
            if let Some((id, _, _)) = &self.permission.transcript {
                for t in &mut project.transcripts {
                    t.segments
                        .iter_mut()
                        .for_each(|s| s.words.retain(|w| self.approved_words.contains(&w.id)));
                    if !matches!(&validated,kelios_ai_contract::ValidatedCall::CaptionSegments(_)) {
                        t.segments.retain(|s| !s.words.is_empty());
                    }
                }
                if let Some(t) = project.transcripts.iter().find(|t| &t.id == id) {
                    let start = t
                        .segments
                        .iter()
                        .flat_map(|s| &s.words)
                        .map(|w| w.start_ticks)
                        .min();
                    let end = t
                        .segments
                        .iter()
                        .flat_map(|s| &s.words)
                        .map(|w| w.end_ticks)
                        .max();
                    if let (Some(start), Some(end)) = (start, end) {
                        permission.transcript = Some((id.clone(), start, end));
                    }
                }
            }
            if let kelios_ai_contract::ValidatedCall::Drawings(args) = &validated {
                if project.drawing_document(&args.asset.0).is_none() {
                    let asset = project
                        .assets
                        .iter()
                        .find(|a| a.id == args.asset.0 && a.kind == AssetKind::Annotations)
                        .ok_or("annotation asset unavailable")?;
                    let bytes = editor_read_bounded(
                        &editor_scoped_path(&self.store.assets, &asset.relative_path, false)?,
                        4 * 1024 * 1024,
                    )?;
                    let document =
                        serde_json::from_slice(&bytes).map_err(|_| "invalid drawing sidecar")?;
                    project
                        .apply_edit(EditOperation::SetDrawingDocument {
                            asset_id: args.asset.0.clone(),
                            document,
                        })
                        .map_err(|_| "unsupported drawing document")?;
                }
            }
            let result = kelios_ai_contract::read(&project, validated, &permission)?;
            // Never remember a pending sandbox edit as saved project state.
            if self.calls.is_empty() {
                self.timeline_memory.lock().unwrap().remember(&call, &self.permission, &result);
            }
            return Ok(result);
        }
        let mut calls = self.calls.clone();
        let recover_fit=call.name=="fit_media_to_captions";
        calls.push(EditorAiToolCall {
            name: call.name,
            arguments: call.arguments,
        });
        let steps = editor_ai_steps_with_context(calls.clone(), &self.base, &self.permission, &self.creator.lock().unwrap())?;
        let compiled = compile_editor_steps(
            &self.base,
            &steps,
            &self.id,
            &self.folder,
            |svg| {
                let hash = editor_digest(svg.as_bytes());
                if let Some(bytes) = self.render_cache.borrow().get(&hash) {
                    return Ok(bytes.clone());
                }
                let path = self
                    .store
                    .records
                    .join(format!("render-{}.png", uuid::Uuid::new_v4()));
                let result = kelios_encode::render_svg_asset(svg.as_bytes(), &path)
                    .map_err(|_| "Could not render proposed element".to_owned())
                    .and_then(|_| editor_read_bounded(&path, MAX_TRANSACTION_PAYLOAD as u64));
                let _ = std::fs::remove_file(path);
                let bytes = result?;
                if self
                    .render_cache
                    .borrow()
                    .values()
                    .map(Vec::len)
                    .sum::<usize>()
                    + bytes.len()
                    > MAX_TRANSACTION_PAYLOAD
                {
                    return Err("generated preview exceeds limits".into());
                }
                self.render_cache.borrow_mut().insert(hash, bytes.clone());
                Ok(bytes)
            },
            cancel,
        );
        let (candidate, _) = match compiled {
            Ok(candidate)=>candidate,
            Err(reason) if recover_fit=>return Ok(serde_json::json!({"tool_error":reason,"executed":false,"saved_project_changed":false,"pending_operations":self.calls.len()})),
            Err(reason)=>return Err(reason),
        };
        let old_timing:BTreeMap<_,_>=self.candidate.tracks.iter().flat_map(|track|track.clips.iter()
            .map(move|clip|((track.id.as_str(),clip.id.as_str()),(clip.timeline_start_ticks,clip.duration_ticks)))).collect();
        let mut changed_count=0usize;let mut changed_clip_timing=Vec::new();
        for track in &candidate.tracks {for clip in &track.clips {
            if old_timing.get(&(track.id.as_str(),clip.id.as_str()))==Some(&(clip.timeline_start_ticks,clip.duration_ticks)){continue;}
            changed_count+=1;
            if changed_clip_timing.len()<5 {changed_clip_timing.push(serde_json::json!({"clip":clip.id,"track":track.id,"start_ticks":clip.timeline_start_ticks.to_string(),
                "end_ticks":clip.timeline_start_ticks.saturating_add(clip.duration_ticks).to_string(),"duration_ticks":clip.duration_ticks.to_string()}));}
        }}
        self.calls = calls;
        self.candidate = candidate;
        Ok(
            serde_json::json!({"validated_in_sandbox":true,"saved_project_changed":false,"pending_operations":self.calls.len(),"candidate_duration_ticks":self.candidate.duration_ticks.to_string(),
                "changed_clip_timing":{"total":changed_count,"items":changed_clip_timing,"truncated":changed_count>5}}),
        )
    }
}
